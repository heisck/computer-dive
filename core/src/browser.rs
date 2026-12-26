//! The agent's own browser: tabs, page descriptions and page-level actions.
use crate::cdp::{Cdp, GONE, Launch};
use crate::matching;
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const AGENT: &str = concat!(include_str!("matching.js"), "\n", include_str!("agent.js"));

#[derive(Clone, Default, Debug)]
pub struct Tab {
    pub target: String,
    pub session: String,
    pub title: String,
    pub url: String,
    loading: bool,
    context: Option<i64>,
    navs: u64,
    opened: u64,
}

#[derive(Default)]
struct State {
    tabs: Vec<Tab>,
    active: Option<String>,
    seq: u64,
    gone: bool,
    /// Frames from other sites that run by themselves: (their session, frame, the session of the page they are in).
    kids: Vec<(String, String, String)>,
    /// Every such frame we have looked into; its place here is its number.
    seen: Vec<String>,
    worlds: HashMap<String, i64>,
    /// What pages said in message boxes, which are answered at once.
    said: Vec<String>,
    /// What pages have asked for and not got yet: (session, request), since when, and how often by then they had asked for just this.
    asked: HashMap<(String, String), (Instant, u32)>,
    /// How often they have asked for the same: (session, address, what was sent along).
    again: HashMap<(String, String, String), (Instant, u32)>,
    /// Told where on the screen a script of ours clicks or fills something in.
    saw: Option<mpsc::UnboundedSender<Value>>,
}

/// A frame from another site, which the page around it can't read, and where on the page it is.
pub struct Frame {
    /// Its controls are numbered from this many hundred thousand.
    pub n: usize,
    pub at: [f64; 4],
    id: String,
    session: String,
}

pub struct Browser {
    pub cdp: Arc<Cdp>,
    st: Arc<Mutex<State>>,
}

impl Browser {
    pub async fn launch(l: &Launch, saw: mpsc::UnboundedSender<Value>) -> Result<Arc<Browser>> {
        let cdp = Cdp::launch(l)?;
        let st = Arc::new(Mutex::new(State { saw: Some(saw), ..Default::default() }));
        let mut ev = cdp.events.subscribe();
        let (s2, c2) = (st.clone(), Arc::downgrade(&cdp));
        tokio::spawn(async move {
            loop {
                match ev.recv().await {
                    Ok(m) => {
                        let Some(cdp) = c2.upgrade() else { break };
                        on_event(&cdp, &s2, &m);
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
        });
        cdp.call(None, "Target.setDiscoverTargets", json!({"discover": true})).await?;
        cdp.call(None, "Target.setAutoAttach", json!({"autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true})).await?;
        let b = Arc::new(Browser { cdp, st });
        let t = Instant::now();
        while b.active().is_err() {
            if t.elapsed() > Duration::from_secs(15) {
                bail!("the browser opened no tab");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // Only this window: with the flag for it, the small ones that pages open would fill the screen too.
        let main = b.active()?.target;
        if !l.headless && let Ok(w) = b.cdp.call(None, "Browser.getWindowForTarget", json!({"targetId": main})).await {
            let _ = b.cdp.call(None, "Browser.setWindowBounds", json!({"windowId": w["windowId"], "bounds": {"windowState": "maximized"}})).await;
            // A click while it still grows would be lost.
            let (end, mut last, mut same) = (Instant::now() + Duration::from_millis(600), Value::Null, 0);
            while same < 3 && Instant::now() < end {
                tokio::time::sleep(Duration::from_millis(16)).await;
                let now = b.eval("innerWidth>=outerWidth-40&&document.visibilityState==='visible'?innerWidth+'x'+innerHeight:null").await.unwrap_or_default();
                same = if now == last && !now.is_null() { same + 1 } else { 0 };
                last = now;
            }
        }
        Ok(b)
    }

    /// Still running, with or without a tab.
    pub fn alive(&self) -> bool {
        !self.st.lock().unwrap().gone
    }

    pub async fn reload(&self) -> Result<()> {
        let t = self.active()?;
        self.edit(&t.target, |t| {
            t.loading = true;
            t.context = None;
        });
        self.cdp.call(Some(&t.session), "Page.reload", json!({})).await?;
        Ok(())
    }

    pub fn active(&self) -> Result<Tab> {
        let s = self.st.lock().unwrap();
        s.active
            .as_ref()
            .and_then(|a| s.tabs.iter().find(|t| &t.target == a))
            .or(s.tabs.last())
            .cloned()
            .ok_or_else(|| anyhow!("no browser tab is open"))
    }

    pub fn tabs(&self) -> Vec<Tab> {
        self.st.lock().unwrap().tabs.clone()
    }

    /// The tabs by the titles they have now: a page may name itself after it has loaded, which nothing tells us.
    pub async fn named(&self) -> Vec<Tab> {
        if let Ok(r) = self.cdp.call(None, "Target.getTargets", json!({})).await
        {
            for i in r["targetInfos"].as_array().into_iter().flatten() {
                self.edit(i["targetId"].as_str().unwrap_or_default(), |t| t.title = i["title"].as_str().unwrap_or_default().into());
            }
        }
        self.tabs()
    }

    fn edit(&self, target: &str, f: impl FnOnce(&mut Tab)) {
        if let Some(t) = self.st.lock().unwrap().tabs.iter_mut().find(|t| t.target == target) {
            f(t)
        }
    }

    fn tab(&self, target: &str) -> Option<Tab> {
        self.st.lock().unwrap().tabs.iter().find(|t| t.target == target).cloned()
    }

    /// Runs an expression in our isolated world, so page scripts can neither see nor change our helpers.
    /// A page that navigates away mid-call is retried in the new document until `deadline`.
    pub async fn eval_in(&self, target: &str, expr: &str, deadline: Instant) -> Result<Value> {
        loop {
            let tab = self.tab(target).ok_or_else(|| anyhow!(GONE))?;
            let r = self.try_eval(&tab, expr).await;
            match r {
                Ok(v) => return Ok(v),
                Err(e) => {
                    let m = e.to_string();
                    // What the page or a script itself threw is an answer, not a page that moved on.
                    let moved = !m.starts_with("page error:") && ["context", "navigat", "Inspected target", "Cannot find", "uniqueContextId", "No frame"]
                        .iter()
                        .any(|k| m.contains(k));
                    if !moved || Instant::now() >= deadline {
                        return Err(e);
                    }
                    self.edit(target, |t| t.context = None);
                    tokio::time::sleep(Duration::from_millis(8)).await;
                }
            }
        }
    }

    /// Runs a script of the model's: once, whatever happens, since a second run could send a form twice.
    pub async fn script(&self, target: &str, code: &str, deadline: Instant) -> Result<Value> {
        let code = format!("(async (setTimeout, setInterval, requestAnimationFrame, fetch) => {{ {code}\n }})(...__dive.waits())");
        let r = loop {
            self.eval_in(target, "1", deadline).await?;
            let tab = self.tab(target).ok_or_else(|| anyhow!(GONE))?;
            match self.try_eval(&tab, &code).await {
                // The page was replaced before it could begin, so it hasn't run at all.
                Err(e) if ["Cannot find context", "uniqueContextId"].iter().any(|k| e.to_string().starts_with(k)) && Instant::now() < deadline => self.edit(target, |t| t.context = None),
                r => break r,
            }
        };
        match r {
            Err(e) if e.to_string().ends_with("timed out") => bail!("the script is still running in the page; have a long one keep what it finds on `window` and look there later"),
            Err(e) if !e.to_string().starts_with("page error:") => bail!("the page went away while the script ran ({e}); look before running it again"),
            r => r,
        }
    }

    /// Stops a script that is still running, a busy loop too.
    pub async fn halt_script(&self) {
        let Ok(t) = self.active() else { return };
        let s = Some(t.session.as_str());
        if tokio::time::timeout(Duration::from_millis(150), self.eval("__dive.halt()")).await.is_err() {
            let _ = self.cdp.call(s, "Runtime.terminateExecution", json!({})).await;
            let _ = self.eval("__dive.halt()").await;
        }
    }

    pub fn pid(&self) -> u32 {
        self.cdp.pid
    }

    /// Whether this desktop window is ours.
    pub fn owns(&self, w: &Value) -> bool {
        w["pid"].as_u64() == Some(self.cdp.pid.into())
    }

    pub async fn eval(&self, expr: &str) -> Result<Value> {
        let t = self.active()?;
        let r = self.eval_in(&t.target, expr, Instant::now() + Duration::from_secs(5)).await;
        // A page that closed itself just now, as by a click on its button: the one behind it is meant.
        match self.active() {
            Ok(now) if now.target != t.target && r.as_ref().is_err_and(|e| e.to_string() == GONE) => self.eval_in(&now.target, expr, Instant::now() + Duration::from_secs(5)).await,
            _ => r,
        }
    }

    /// One of our helpers that changes something in the page in use: once, whatever becomes of the page.
    pub async fn once(&self, call: &str) -> Result<Value> {
        let t = self.active()?;
        self.script(&t.target, &format!("return {call}"), Instant::now() + Duration::from_secs(5)).await
    }

    /// Our own world in a frame, with the helpers in it.
    async fn world(&self, session: &str, frame: &str) -> Result<i64> {
        let r = self.cdp.call(Some(session), "Page.createIsolatedWorld", json!({"frameId": frame, "worldName": "dive"})).await?;
        let c = r["executionContextId"].as_i64().ok_or_else(|| anyhow!("no context"))?;
        drop(self.cdp.send(Some(session), "Runtime.addBinding", json!({"name": "diveSaw", "executionContextId": c})));
        self.cdp.call(Some(session), "Runtime.evaluate", json!({"expression": AGENT, "contextId": c})).await?;
        Ok(c)
    }

    /// The frames from other sites, a few at most: those in the part of the page (`w` by `h`) that shows, or `all`.
    pub async fn frames(&self, w: f64, h: f64, all: bool) -> Vec<Frame> {
        let Ok(tab) = self.active() else { return vec![] };
        let kids = self.st.lock().unwrap().kids.clone();
        let (mut todo, mut out) = (vec![(tab.session.clone(), 0.0, 0.0)], vec![]);
        while let Some((ses, ox, oy)) = todo.pop() {
            let mut found: Vec<(String, String)> = kids.iter().filter(|k| k.2 == ses).map(|k| (k.1.clone(), k.0.clone())).collect();
            if let Ok(t) = self.cdp.call(Some(&ses), "Page.getFrameTree", json!({})).await {
                foreign(&t["frameTree"], &ses, &mut found);
            }
            let boxes = futures_util::future::join_all(found.iter().map(|f| self.frame_box(&ses, &f.0))).await;
            for ((id, session), b) in found.into_iter().zip(boxes) {
                let Some([x, y, bw, bh]) = b else { continue };
                let (x, y) = (x + ox, y + oy);
                if bw < 40.0 || bh < 16.0 || !all && (x >= w || y >= h || x + bw <= 0.0 || y + bh <= 0.0) || out.len() >= 8 {
                    continue;
                }
                if session != ses {
                    todo.push((session.clone(), x, y));
                }
                let n = {
                    let mut s = self.st.lock().unwrap();
                    s.seen.iter().position(|i| *i == id).unwrap_or_else(|| {
                        s.seen.push(id.clone());
                        s.seen.len() - 1
                    }) + 1
                };
                out.push(Frame { n, at: [x, y, bw, bh], id, session });
            }
        }
        out
    }

    /// Where a frame is, measured from the corner of the page that `session` is for.
    async fn frame_box(&self, session: &str, frame: &str) -> Option<[f64; 4]> {
        let o = self.cdp.call(Some(session), "DOM.getFrameOwner", json!({"frameId": frame})).await.ok()?;
        let m = self.cdp.call(Some(session), "DOM.getBoxModel", json!({"backendNodeId": o["backendNodeId"]})).await.ok()?;
        let c = |i: usize| m["model"]["content"][i].as_f64();
        Some([c(0)?, c(1)?, c(4)? - c(0)?, c(5)? - c(1)?])
    }

    /// Like `eval`, in a frame from another site; `w` by `h` is what shows of the page around it.
    pub async fn eval_frame(&self, f: &Frame, w: f64, h: f64, expr: &str) -> Result<Value> {
        let [x, y, ..] = f.at;
        let expr = format!("(__dive.at({},[{},{},{},{}]),{expr})", f.n * 100_000, -x, -y, w - x, h - y);
        let known = self.st.lock().unwrap().worlds.get(&f.id).copied();
        if let Some(c) = known {
            match self.run(&f.session, c, &expr).await {
                Err(e) if !e.to_string().starts_with("page error:") => {}
                r => return r,
            }
        }
        let c = self.world(&f.session, &f.id).await?;
        self.st.lock().unwrap().worlds.insert(f.id.clone(), c);
        self.run(&f.session, c, &expr).await
    }

    async fn try_eval(&self, tab: &Tab, expr: &str) -> Result<Value> {
        let r = self.eval_once(tab, expr).await;
        // That a tab has closed is heard here a moment before it is off the list, and until then it would be the one in use still.
        let end = Instant::now() + Duration::from_millis(500);
        while r.as_ref().is_err_and(|e| e.to_string() == GONE) && self.tab(&tab.target).is_some() && Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        r
    }

    async fn eval_once(&self, tab: &Tab, expr: &str) -> Result<Value> {
        let ctx = match tab.context {
            Some(c) => c,
            None => {
                let c = self.world(&tab.session, &tab.target).await?;
                self.edit(&tab.target, |t| {
                    if t.navs == tab.navs {
                        t.context = Some(c)
                    }
                });
                c
            }
        };
        self.run(&tab.session, ctx, expr).await
    }

    async fn run(&self, session: &str, ctx: i64, expr: &str) -> Result<Value> {
        let r = self
            .cdp
            .call(
                Some(session),
                "Runtime.evaluate",
                json!({"expression": expr, "contextId": ctx, "awaitPromise": true, "returnByValue": true, "userGesture": true}),
            )
            .await?;
        if let Some(e) = r.get("exceptionDetails") {
            bail!("page error: {}", e["exception"]["description"].as_str().or(e["text"].as_str()).unwrap_or("?"));
        }
        Ok(r["result"]["value"].clone())
    }

    pub async fn goto(&self, url: &str, new_tab: bool) -> Result<()> {
        if new_tab {
            let r = self.cdp.call(None, "Target.createTarget", json!({"url": url})).await?;
            let id = r["targetId"].as_str().unwrap_or_default().to_string();
            let t = Instant::now();
            while self.tab(&id).is_none() && t.elapsed() < Duration::from_secs(5) {
                tokio::time::sleep(Duration::from_millis(4)).await;
            }
            self.st.lock().unwrap().active = Some(id);
            return Ok(());
        }
        let t = self.active()?;
        self.edit(&t.target, |t| {
            t.loading = true;
            t.context = None;
        });
        let r = self.cdp.call(Some(&t.session), "Page.navigate", json!({"url": url})).await?;
        if let Some(e) = r["errorText"].as_str().filter(|e| *e != "net::ERR_ABORTED") {
            self.edit(&t.target, |t| t.loading = false);
            bail!("could not open {url}: {e}");
        }
        Ok(())
    }

    /// Waits until the document is parsed (not for images or ads) when a page load is under way.
    pub async fn ready(&self, max: Duration) {
        let Ok(t) = self.active() else { return };
        let end = Instant::now() + max;
        while Instant::now() < end && self.tab(&t.target).is_some_and(|t| t.loading) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    pub fn is_loading(&self) -> bool {
        self.active().is_ok_and(|t| t.loading)
    }

    /// The page is loading, or waits for an answer from somewhere.
    pub fn fetching(&self) -> bool {
        let s = self.st.lock().unwrap();
        let Some(t) = s.tabs.iter().find(|t| Some(&t.target) == s.active.as_ref()) else { return false };
        t.loading || s.asked.iter().any(|(k, at)| k.0 == t.session && at.0.elapsed() < Duration::from_secs(4))
    }

    /// Whether the page still waits for an answer it asked for since then. What it asks for over and over it asks for by itself, not because of what was done.
    pub fn asked_since(&self, then: Instant) -> bool {
        let s = self.st.lock().unwrap();
        let Some(t) = s.tabs.iter().find(|t| Some(&t.target) == s.active.as_ref()) else { return false };
        s.asked.iter().any(|(k, (at, n))| k.0 == t.session && *at > then && *n < 3)
    }

    pub async fn back(&self, delta: i64) -> Result<()> {
        let t = self.active()?;
        let h = self.cdp.call(Some(&t.session), "Page.getNavigationHistory", json!({})).await?;
        let i = h["currentIndex"].as_i64().unwrap_or(0) + delta;
        let e = h["entries"].get(i.max(0) as usize).filter(|_| i >= 0).ok_or_else(|| anyhow!("no page to go to"))?;
        self.edit(&t.target, |t| t.context = None);
        self.cdp.call(Some(&t.session), "Page.navigateToHistoryEntry", json!({"entryId": e["id"]})).await?;
        Ok(())
    }

    pub async fn switch(&self, which: &str) -> Result<String> {
        let tabs = self.named().await;
        let w = which.to_lowercase();
        // A number that no tab stands at is part of a name: "2048".
        let t = match w.trim_start_matches("tab ").parse::<usize>().ok().and_then(|n| tabs.get(n.wrapping_sub(1))) {
            Some(t) => Some(t),
            None => tabs.iter().rev().find(|t| t.title.to_lowercase().contains(&w) || t.url.to_lowercase().contains(&w)).or_else(|| {
                tabs.iter().map(|t| (matching::title(which, &t.title), t)).filter(|h| h.0 >= 50.0).max_by(|a, b| a.0.total_cmp(&b.0)).map(|h| h.1)
            }),
        }
        .ok_or_else(|| anyhow!("no tab matches \"{which}\"; open are: {}", tabs.iter().map(|t| t.title.as_str()).collect::<Vec<_>>().join(" | ")))?;
        self.cdp.call(None, "Target.activateTarget", json!({"targetId": t.target})).await?;
        self.st.lock().unwrap().active = Some(t.target.clone());
        Ok(t.title.clone())
    }

    /// Closes every tab whose title or address has all the words of `which`, at once; `all`, `others` for all but the one
    /// in use, or a tab's number.
    pub async fn close_tabs(&self, which: &str) -> Result<usize> {
        let (tabs, here) = (self.named().await, self.active()?.target);
        let w = which.to_lowercase();
        // A number that no tab stands at may still be what one is called, "2048", but never what several have somewhere.
        let numbered = match w.trim_start_matches("tab ").parse::<usize>() {
            Ok(n) => Some(tabs.get(n.wrapping_sub(1)).map(|t| t.target.clone()).or_else(|| matching::sole(n, tabs.iter().map(|t| (t.title.as_str(), t.target.clone())))).unwrap_or_default()),
            Err(_) => None,
        };
        let hit = |t: &Tab| match w.as_str() {
            _ if numbered.is_some() => numbered.as_ref() == Some(&t.target),
            "all" => true,
            "others" | "other" => t.target != here,
            _ => {
                let has = format!("{} {}", t.title, t.url).to_lowercase();
                let words: Vec<&str> = has.split(|c: char| !c.is_alphanumeric()).collect();
                // A short name, like X, has to be a word by itself.
                w.split_whitespace().all(|x| words.contains(&x) || x.chars().count() > 3 && has.contains(x))
            }
        };
        let (gone, left): (Vec<Tab>, Vec<Tab>) = tabs.into_iter().partition(hit);
        if gone.is_empty() {
            bail!("no tab matches \"{which}\"; open are: {}", left.iter().map(|t| t.title.as_str()).collect::<Vec<_>>().join(" | "));
        }
        // Without any tab the browser would close.
        let last = left.is_empty().then(|| gone[gone.len() - 1].target.clone());
        futures_util::future::try_join_all(gone.iter().filter(|t| Some(&t.target) != last.as_ref()).map(|t| self.cdp.call(None, "Target.closeTarget", json!({"targetId": t.target})))).await?;
        let next = {
            let mut s = self.st.lock().unwrap();
            s.tabs.retain(|x| Some(&x.target) == last.as_ref() || !gone.iter().any(|t| t.target == x.target));
            if !s.active.as_ref().is_some_and(|a| s.tabs.iter().any(|t| &t.target == a)) {
                s.active = s.tabs.iter().max_by_key(|t| t.opened).map(|t| t.target.clone());
            }
            s.active.clone()
        };
        if last.is_some() {
            self.goto("about:blank", false).await?;
        } else if let Some(n) = next {
            self.cdp.call(None, "Target.activateTarget", json!({"targetId": n})).await?;
        }
        Ok(gone.len())
    }

    pub async fn close_tab(&self) -> Result<()> {
        let t = self.active()?;
        if self.tabs().len() == 1 {
            return self.goto("about:blank", false).await;
        }
        self.cdp.call(None, "Target.closeTarget", json!({"targetId": t.target})).await?;
        let next = {
            let mut s = self.st.lock().unwrap();
            s.tabs.retain(|x| x.target != t.target);
            s.active = s.tabs.iter().max_by_key(|t| t.opened).map(|t| t.target.clone());
            s.active.clone()
        };
        if let Some(n) = next {
            self.cdp.call(None, "Target.activateTarget", json!({"targetId": n})).await?;
        }
        Ok(())
    }

    /// What pages said in message boxes since this was last asked.
    pub fn said(&self) -> Vec<String> {
        std::mem::take(&mut self.st.lock().unwrap().said)
    }

    /// The same, left there for whoever is to be told.
    pub fn saying(&self) -> Vec<String> {
        self.st.lock().unwrap().said.clone()
    }

    /// Rests the pointer on a spot, for what only opens then.
    pub async fn hover(&self, x: f64, y: f64) -> Result<()> {
        let t = self.active()?;
        self.cdp.call(Some(&t.session), "Input.dispatchMouseEvent", json!({"type": "mouseMoved", "x": x, "y": y, "button": "none"})).await?;
        Ok(())
    }

    /// A trusted click at page coordinates. Press and release are pipelined, so this costs one round trip.
    pub async fn click(&self, x: f64, y: f64, button: &str, count: u32) -> Result<()> {
        let t = self.active()?;
        let s = Some(t.session.as_str());
        let m = |ty: &str, n: u32| json!({"type": ty, "x": x, "y": y, "button": if ty == "mouseMoved" { "none" } else { button }, "clickCount": n, "buttons": if ty == "mousePressed" { 1 } else { 0 }});
        let mut last = self.cdp.send(s, "Input.dispatchMouseEvent", m("mouseMoved", 0));
        for n in 1..=count {
            drop(self.cdp.send(s, "Input.dispatchMouseEvent", m("mousePressed", n)));
            last = self.cdp.send(s, "Input.dispatchMouseEvent", m("mouseReleased", n));
        }
        // A click that opens a dialog or leaves the page may never answer; don't hang on it.
        let _ = tokio::time::timeout(Duration::from_millis(400), last).await;
        Ok(())
    }

    pub async fn drag(&self, from: (f64, f64), to: (f64, f64)) -> Result<()> {
        let t = self.active()?;
        let s = Some(t.session.as_str());
        let m = |ty: &str, x: f64, y: f64, b: u32| json!({"type": ty, "x": x, "y": y, "button": "left", "clickCount": 1, "buttons": b});
        drop(self.cdp.send(s, "Input.dispatchMouseEvent", m("mousePressed", from.0, from.1, 1)));
        for i in 1..=8 {
            let k = i as f64 / 8.0;
            drop(self.cdp.send(s, "Input.dispatchMouseEvent", m("mouseMoved", from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k, 1)));
            tokio::time::sleep(Duration::from_millis(4)).await;
        }
        self.cdp.call(s, "Input.dispatchMouseEvent", m("mouseReleased", to.0, to.1, 0)).await?;
        Ok(())
    }

    /// Turns the wheel over the middle of the page, for what scrolls by itself: canvases, maps.
    pub async fn wheel(&self, screens: f64) -> Result<()> {
        let v = self.eval("[innerWidth, innerHeight]").await?;
        let (w, h) = (v[0].as_f64().unwrap_or(800.0), v[1].as_f64().unwrap_or(600.0));
        let t = self.active()?;
        self.cdp.call(Some(&t.session), "Input.dispatchMouseEvent", json!({"type": "mouseWheel", "x": w / 2.0, "y": h / 2.0, "deltaX": 0, "deltaY": screens * h * 0.85})).await?;
        Ok(())
    }

    pub async fn insert_text(&self, text: &str) -> Result<()> {
        let t = self.active()?;
        self.cdp.call(Some(&t.session), "Input.insertText", json!({"text": text})).await?;
        Ok(())
    }

    /// Presses a chord such as `ctrl+shift+t` or `Enter`.
    pub async fn key(&self, chord: &str) -> Result<()> {
        let t = self.active()?;
        let k = crate::keys::parse(chord)?;
        let text = if k.mods & !8 == 0 { k.text.clone() } else { None };
        let ev = |ty: &str| {
            let mut v = json!({"type": ty, "modifiers": k.mods, "key": k.key, "code": k.code, "windowsVirtualKeyCode": k.vk});
            if ty == "keyDown" {
                if let Some(t) = &text {
                    v["text"] = t.as_str().into();
                }
                let cmd = match (k.mods, k.key.as_str()) {
                    (2, "a") => Some("selectAll"),
                    (2, "c") => Some("copy"),
                    (2, "v") => Some("paste"),
                    (2, "x") => Some("cut"),
                    (2, "z") => Some("undo"),
                    _ => None,
                };
                if let Some(c) = cmd {
                    v["commands"] = json!([c]);
                }
            }
            v
        };
        let s = Some(t.session.as_str());
        drop(self.cdp.send(s, "Input.dispatchKeyEvent", ev("keyDown")));
        let up = self.cdp.send(s, "Input.dispatchKeyEvent", ev("keyUp"));
        let _ = tokio::time::timeout(Duration::from_millis(400), up).await;
        Ok(())
    }

    pub async fn focus_page(&self) -> Result<()> {
        let t = self.active()?;
        self.cdp.call(Some(&t.session), "Page.bringToFront", json!({})).await?;
        self.eval("(()=>{const c=document.querySelector('canvas');window.focus();if(document.activeElement===document.body&&c){c.tabIndex=c.tabIndex<0?-1:c.tabIndex;c.focus({preventScroll:true})}})()").await?;
        Ok(())
    }

    pub async fn screenshot(&self) -> Result<Vec<u8>> {
        use base64::Engine;
        let t = self.active()?;
        let r = self
            .cdp
            .call(Some(&t.session), "Page.captureScreenshot", json!({"format": "jpeg", "quality": 60, "optimizeForSpeed": true}))
            .await?;
        Ok(base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().unwrap_or_default())?)
    }

    /// Opens the connection to a site before the page is asked for. Costs nothing visible.
    pub fn preconnect(&self, url: &str) {
        if let Ok(t) = self.active()
            && let Ok(u) = serde_json::to_string(url)
        {
            let b = self.cdp.clone();
            let e = format!("(()=>{{const l=document.createElement('link');l.rel='preconnect';l.href={u};document.head?.append(l);setTimeout(()=>l.remove(),5000)}})()");
            if let Some(c) = t.context {
                drop(b.send(Some(&t.session), "Runtime.evaluate", json!({"expression": e, "contextId": c})));
            }
        }
    }
}

/// The frames in a page's tree that belong to another site than what they are in.
fn foreign(t: &Value, session: &str, out: &mut Vec<(String, String)>) {
    for k in t["childFrames"].as_array().into_iter().flatten() {
        let f = &k["frame"];
        if f["securityOrigin"] != t["frame"]["securityOrigin"] && f["url"].as_str().is_some_and(|u| u.starts_with("http")) {
            out.push((f["id"].as_str().unwrap_or_default().into(), session.into()));
        }
        foreign(k, session, out);
    }
}

fn on_event(cdp: &Arc<Cdp>, st: &Mutex<State>, m: &Value) {
    let p = &m["params"];
    let sid = m["sessionId"].as_str().unwrap_or_default();
    let mut s = st.lock().unwrap();
    match m["method"].as_str().unwrap_or_default() {
        "Target.attachedToTarget" if p["targetInfo"]["type"] == "page" => {
            let i = &p["targetInfo"];
            let session = p["sessionId"].as_str().unwrap_or_default().to_string();
            let url = i["url"].as_str().unwrap_or_default().to_string();
            if url.starts_with("devtools:") || url.starts_with("chrome-extension:") {
                return;
            }
            for (me, pa) in [
                ("Page.enable", json!({})),
                ("Page.setLifecycleEventsEnabled", json!({"enabled": true})),
                ("Network.enable", json!({"maxTotalBufferSize": 0, "maxResourceBufferSize": 0})),
                // A small window a page opens is held back until this, though we asked for no waiting; the page that opened it hangs too.
                ("Runtime.runIfWaitingForDebugger", json!({})),
                ("Target.setAutoAttach", json!({"autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true})),
            ] {
                drop(cdp.send(Some(&session), me, pa));
            }
            s.seq += 1;
            let t = Tab {
                target: i["targetId"].as_str().unwrap_or_default().into(),
                session,
                title: i["title"].as_str().unwrap_or_default().into(),
                loading: !url.is_empty() && url != "about:blank",
                url,
                opened: s.seq,
                ..Default::default()
            };
            // New tabs come to the front, as in a normal browser.
            s.active = Some(t.target.clone());
            s.tabs.push(t);
        }
        "Target.attachedToTarget" if p["targetInfo"]["type"] == "iframe" => {
            let session = p["sessionId"].as_str().unwrap_or_default().to_string();
            drop(cdp.send(Some(&session), "Page.enable", json!({})));
            drop(cdp.send(Some(&session), "Target.setAutoAttach", json!({"autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true})));
            s.kids.push((session, p["targetInfo"]["targetId"].as_str().unwrap_or_default().into(), sid.into()));
        }
        "Target.targetInfoChanged" => {
            let i = &p["targetInfo"];
            if let Some(t) = s.tabs.iter_mut().find(|t| i["targetId"] == t.target.as_str()) {
                t.title = i["title"].as_str().unwrap_or_default().into();
                t.url = i["url"].as_str().unwrap_or_default().into();
            }
        }
        "Target.targetDestroyed" | "Target.detachedFromTarget" => {
            let id = p["targetId"].as_str().unwrap_or_default().to_string();
            let ses = p["sessionId"].as_str().unwrap_or("-");
            s.kids.retain(|k| k.0 != ses);
            s.asked.retain(|k, _| k.0 != ses);
            s.again.retain(|k, _| k.0 != ses);
            s.tabs.retain(|t| t.target != id && t.session != ses);
            if s.active.as_ref().is_none_or(|a| !s.tabs.iter().any(|t| &t.target == a)) {
                s.active = s.tabs.iter().max_by_key(|t| t.opened).map(|t| t.target.clone());
            }
        }
        "Dive.closed" => {
            s.tabs.clear();
            s.gone = true;
        }
        "Page.frameNavigated" if p["frame"]["parentId"].is_null() => {
            if let Some(t) = s.tabs.iter_mut().find(|t| t.session == sid) {
                t.context = None;
                t.navs += 1;
                // A page brought back whole (going back) is there at once and reports no loading.
                t.loading = p["type"] != "BackForwardCacheRestore";
                t.url = p["frame"]["url"].as_str().unwrap_or_default().into();
            }
        }
        "Page.frameStartedNavigating" | "Page.frameRequestedNavigation" => {
            if let Some(t) = s.tabs.iter_mut().find(|t| t.session == sid && p["frameId"] == t.target.as_str())
                && p["navigationType"] != "sameDocument"
                && p["navigationType"] != "historySameDocument"
            {
                t.loading = true;
            }
        }
        "Page.domContentEventFired" | "Page.loadEventFired" | "Page.frameStoppedLoading" => {
            let top = p["frameId"].is_null();
            if let Some(t) = s.tabs.iter_mut().find(|t| t.session == sid && (top || p["frameId"] == t.target.as_str())) {
                t.loading = false;
            }
        }
        "Network.requestWillBeSent" if matches!(p["type"].as_str(), Some("Document" | "XHR" | "Fetch" | "Script" | "Stylesheet")) => {
            let r = |k: &str| p["request"][k].as_str().unwrap_or_default().to_string();
            if s.again.len() > 2000 {
                s.again.clear();
            }
            let (now, e) = (Instant::now(), s.again.entry((sid.into(), r("url"), r("postData"))).or_insert((Instant::now(), 0)));
            // Asked for now and then it is no page that keeps asking, but somebody who does the same again.
            *e = (now, if now - e.0 > Duration::from_secs(20) { 1 } else { e.1 + 1 });
            let n = e.1;
            s.asked.insert((sid.into(), p["requestId"].as_str().unwrap_or_default().into()), (now, n));
        }
        "Network.loadingFinished" | "Network.loadingFailed" => {
            s.asked.remove(&(sid.into(), p["requestId"].as_str().unwrap_or_default().into()));
        }
        "Runtime.bindingCalled" if p["name"] == "diveSaw" => {
            if let (Some(saw), Ok(at)) = (&s.saw, serde_json::from_str(p["payload"].as_str().unwrap_or_default())) {
                let _ = saw.send(at);
            }
        }
        "Page.javascriptDialogOpening" => {
            // alert() only blocks the page; accept it. Questions are dismissed: the agent never says yes unseen.
            let ok = p["type"] == "alert" || p["type"] == "beforeunload";
            if let Some(t) = p["message"].as_str().filter(|t| !t.is_empty()) {
                s.said.push(format!("{}{}", t.chars().take(300).collect::<String>(), if ok { "" } else { " (answered with Cancel)" }));
            }
            drop(cdp.send(Some(sid), "Page.handleJavaScriptDialog", json!({"accept": ok})));
        }
        _ => {}
    }
}
