//! The user's own browser: where addresses open unless they ask for ours. It is worked like any other app, by its window, its keyboard and
//! what it tells the accessibility bus, so that they are signed in everywhere and nothing has to be set up in it.
use super::*;
use crate::settings;
use tokio::sync::OnceCell;

/// The browser that addresses open in here.
struct Browser {
    name: String,
    file: PathBuf,
    /// Its program with the profile to use, where one is set and the program knows profiles.
    with: Option<Vec<String>>,
}

/// The default browser, asked for once.
async fn theirs() -> Option<&'static Browser> {
    static B: OnceCell<Option<Browser>> = OnceCell::const_new();
    B.get_or_init(|| async {
        let o = tokio::process::Command::new("xdg-settings").args(["get", "default-web-browser"]).output().await.ok()?;
        let (name, file, exec) = apps::launcher(String::from_utf8_lossy(&o.stdout).trim())?;
        let with = settings::profile().and_then(|p| Some(vec![apps::chromium_program(&exec)?, format!("--profile-directory={p}")]));
        Some(Browser { name, file, with })
    })
    .await
    .as_ref()
}

/// Finds out early which it is, so that the first address doesn't wait for that.
pub async fn ready() {
    theirs().await;
}

impl Browser {
    /// Has it open `url`, in a new tab if it is running.
    fn go(&self, url: &str) -> Result<()> {
        let (exe, args) = match &self.with {
            Some(w) => (w[0].clone(), vec![w[1].clone(), url.into()]),
            None => ("gio".into(), vec!["launch".into(), self.file.to_string_lossy().into_owned(), url.into()]),
        };
        let quiet = std::process::Stdio::null;
        // Not one of our children: it outlives us.
        std::process::Command::new(exe).env_remove("CHROME_DESKTOP").args(args).stdin(quiet()).stdout(quiet()).stderr(quiet()).spawn()?;
        Ok(())
    }
}

/// Nothing there yet: what a new tab shows until its page comes.
fn blank(url: &str) -> bool {
    url.is_empty() || ["about:blank", "about:newtab", "about:home", "about:privatebrowsing"].contains(&url) || url.starts_with("chrome://new-tab") || url.starts_with("chrome://newtab")
}

/// Whether the browser's field for the address holds just this one, to the last letter. Some leave out how it begins.
fn holds(field: &str, url: &str) -> bool {
    let whole = |u: &str| u.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_string();
    whole(field) == whole(url)
}

/// Firefox keeps the address it could not load; only the title tells.
fn failed(url: &str, title: &str) -> bool {
    title == "Problem loading page" || url.starts_with("chrome-error:") || url.starts_with("about:neterror") || url.starts_with("about:certerror")
}

/// What the front page of a site is called, for those that are kept open in a tab.
const HOMES: [(&str, &str); 14] = [
    ("www.youtube.com", "youtube"),
    ("web.whatsapp.com", "whatsapp"),
    ("github.com", "github"),
    ("x.com", "home x"),
    ("www.linkedin.com", "feed linkedin"),
    ("www.facebook.com", "facebook"),
    ("www.instagram.com", "instagram"),
    ("chatgpt.com", "chatgpt"),
    ("claude.ai", "claude"),
    ("drive.google.com", "my drive google drive"),
    ("www.netflix.com", "home netflix"),
    ("www.twitch.tv", "twitch"),
    ("web.telegram.org", "telegram web"),
    // With the user's address before it.
    ("mail.google.com", "gmail"),
];

/// What a tab with the front page at `url` is called. None for any other page.
fn home(url: &str) -> Option<&'static str> {
    let rest = url.split_once("://")?.1.trim_end_matches('/');
    HOMES.iter().find(|h| h.0 == rest).map(|h| h.1)
}

/// Whether a tab called `title` has the front page called `home`: open already, it needn't be opened again.
fn shows(title: &str, home: &str) -> bool {
    // "(3) WhatsApp": how much is new.
    let t = title.trim_start_matches(|c: char| "()+ ".contains(c) || c.is_ascii_digit());
    let t = matching::norm(t);
    if home == "gmail" { title.contains('@') && t.ends_with(" gmail") } else { t == home }
}

fn bare(url: &str) -> &str {
    url.split('#').next().unwrap_or_default().trim_end_matches('/')
}

fn site(url: &str) -> &str {
    gate::host(url).trim_start_matches("www.")
}

/// An address as a browser's field writes it, which leaves out what goes without saying.
fn plain(url: &str) -> &str {
    let url = bare(url);
    url.split_once("://").map_or(url, |u| u.1).trim_start_matches("www.")
}

/// Only the site is asked for, no page of it.
fn front_page(url: &str) -> bool {
    bare(url).split_once("://").is_some_and(|u| !u.1.contains(['/', '?']))
}

/// Whether a tab that shows `there` is what opening `url` is after. What comes behind a `#`, if given, is a page of its own in many web apps.
fn again(url: &str, there: &str) -> bool {
    if url.split_once('#').is_some_and(|u| !u.1.is_empty()) {
        return url == there;
    }
    bare(url) == bare(there) || front_page(url) && home(url).is_none() && site(url) == site(there)
}

/// Whether a tab's title may be of a site called so: "untitled - Paint" of jspaint.app.
fn resembles(title: &str, host: &str) -> bool {
    let name = host.trim_start_matches("www.").rsplit_once('.').map_or(host, |h| h.0).to_lowercase();
    matching::norm(title).split_whitespace().any(|w| w.len() > 3 && name.contains(w))
}

fn id(w: &Value) -> u64 {
    w["id"].as_u64().unwrap_or(0)
}

impl App {
    fn reader(&self) -> Result<&a11y::Desktop> {
        self.a11y.as_ref().ok_or_else(|| anyhow!("the user's browser can't be read here; open(address, {{own: true}}) uses yours"))
    }

    /// Opens an address in the user's browser: in the tab this job already has there, in one that shows it already, or in a new one.
    pub async fn visit(self: &Arc<Self>, url: &str, new: bool) -> Result<String> {
        let b = theirs().await.ok_or_else(|| anyhow!("no default browser is set on this computer; open(address, {{own: true}}) uses yours"))?;
        let (d, a, host) = (self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?, self.reader()?, gate::host(url));
        self.set_place(Place::Desk);
        let mut all = self.windows().await;
        let mine: Vec<Value> = apps::windows(&all, &b.name).into_iter().cloned().collect();
        let own = |all: &[Value]| front(all).filter(|w| mine.iter().any(|m| id(m) == id(w))).map(id);
        // Its windows are of one program.
        let pid = mine.first().and_then(|w| w["pid"].as_u64()).unwrap_or(0) as u32;
        if !new {
            let (home, been) = (home(url), self.been(url));
            let all_tabs = if home.is_some() || !been.is_empty() || front_page(url) { a.all_tabs(pid).await } else { vec![] };
            let (mut sure, mut likely) = (vec![], vec![]);
            for t in all_tabs {
                if home.is_some_and(|h| shows(&t.1, h)) || been.contains(&t.0) {
                    sure.push(t);
                } else if home.is_none() && front_page(url) && resembles(&t.1, host) {
                    likely.push(t);
                }
            }
            // The address of a tab the user has opened themselves is only known once it is in front.
            for (tab, title, window) in sure.into_iter().take(1).chain(likely.into_iter().take(2)) {
                self.point_at_bar(a);
                self.show_tab(a, &tab).await;
                let w = mine.iter().find(|w| s(w, "title") == window).or(mine.first()).map(id);
                self.in_front(w.filter(|w| Some(*w) != own(&all))).await?;
                if self.until(1500, |now| now.front() == Some(&tab) && !now.url.is_empty()).await && (home.is_some() || self.shown_is(host).await) {
                    *self.tab.lock().unwrap() = Some(tab);
                    let left = if home.is_some() { "" } else { " as it was left ({new: true} opens another)" };
                    return Ok(format!("{title} was open already, its tab is in front{left}"));
                }
                // It would not come up or shows something else, so the address is opened as if there were none.
                all = self.windows().await;
            }
        }
        let here = own(&all);
        let before = if here.is_some() { a.page(&all).await } else { None };
        // The tabs there are already: a new one is none of them, so that an old one that moves on by itself meanwhile isn't taken for it.
        // What another window hides can't be asked for its page, but its tabs are known too.
        let mut known: Vec<a11y::Ref> = match &before {
            Some(p) if mine.len() == 1 => p.tabs.iter().map(|t| t.0.clone()).collect(),
            _ if !mine.is_empty() => a.all_tabs(pid).await.into_iter().map(|t| t.0).collect(),
            _ => vec![],
        };
        // One that shows nothing yet may take what comes itself.
        if let Some(t) = before.as_ref().filter(|p| blank(&p.url)).and_then(|p| p.front()) {
            known.retain(|k| k != t);
        }
        let ours = self.tab.lock().unwrap().clone();
        self.point_at_bar(a);
        let same = match &before {
            Some(p) if !new && ours.is_some() && p.front() == ours.as_ref() => self.address(d, a, url, here).await?,
            _ => false,
        };
        if !same {
            b.go(url)?;
            if let ([w], None) = (&mine[..], here) {
                // The only one it can come up in.
                let _ = self.raise(id(w)).await;
            }
        }
        // Until the page has come: another document, with an address.
        let (began, was) = (Instant::now(), before.as_ref().map(|p| (p.at.clone(), p.url.clone())));
        let patience = Duration::from_secs(if mine.is_empty() { 20 } else { 10 });
        // A new tab, or the one that is being sent elsewhere: not one that was there and does something by itself.
        let ours = |p: &a11y::Page| same || known.is_empty() || p.front().is_some_and(|t| !known.contains(t));
        let (mut raised, mut mute, mut asked, mut broken, mut coming, mut nameless) = (0, None::<Instant>, Instant::now(), None::<Instant>, None::<Instant>, None::<Instant>);
        loop {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let now = self.windows().await;
            let its: Vec<&Value> = apps::windows(&now, &b.name);
            // GNOME leaves the window where it was, behind the one in use, when a program opens something in it.
            let changed = its.iter().find(|w| mine.iter().find(|m| id(m) == id(w)).is_none_or(|m| s(m, "title") != s(w, "title")));
            let shown = front(&now).map(id);
            if let Some(w) = changed.filter(|_| !same).map(|w| id(w)).filter(|w| Some(*w) != shown && raised != *w) {
                raised = w;
                let _ = self.raise(w).await;
                continue;
            }
            let here = its.iter().any(|w| Some(id(w)) == shown);
            if here {
                match a.page(&now).await {
                    Some(p) if !blank(&p.url) && was != Some((p.at.clone(), p.url.clone())) && ours(&p) => {
                        let title = p.tabs.get(p.tab).map(|t| t.1.as_str()).unwrap_or("the browser shows an error");
                        if failed(&p.url, title) {
                            // A new tab can be there a moment before its page, with a failed one still showing.
                            if broken.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(500) {
                                continue;
                            }
                            *self.tab.lock().unwrap() = p.front().cloned();
                            bail!("{host} did not load: {title}");
                        }
                        // The page that was there may only have changed its own address. And until it is called something the tab goes by its address: whether
                        // it failed isn't known yet.
                        let old = was.as_ref().is_some_and(|w| w.0 == p.at) && bare(&p.url) != bare(url);
                        // With the wanted address still in the field, the one that was there is only waiting to go.
                        let old = old && (began.elapsed() < Duration::from_millis(1500) || began.elapsed() < patience && plain(&self.in_field(a).await) == plain(url));
                        let unnamed = title.is_empty() || plain(&p.url).starts_with(plain(title));
                        if old || unnamed && nameless.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(400) {
                            continue;
                        }
                        *self.tab.lock().unwrap() = p.front().cloned();
                        self.seen_tab(&p);
                        let came = gate::host(&p.url);
                        let led = if came.trim_start_matches("www.") == host.trim_start_matches("www.") || came.is_empty() { String::new() } else { format!(", which led to {came}") };
                        return Ok(format!("opened {host}{led}, in the user's {}", b.name));
                    }
                    // One that has just started tells what it shows only after somebody has looked. Nor is any address told of a page that is
                    // still being sent: then the field with the address says whose it is.
                    Some(p) if p.url.is_empty() && asked.elapsed() > Duration::from_millis(250) => {
                        let _ = a.look(&now, None).await;
                        asked = Instant::now();
                        if ours(&p) && site(&self.in_field(a).await) == site(url) {
                            if coming.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2) {
                                return Ok(self.still_coming(b, host, &p));
                            }
                        } else {
                            coming = None;
                        }
                    }
                    Some(_) => mute = None,
                    // It doesn't tell what it shows: then its title has to do, once it has changed and stays.
                    None if changed.is_some() && mute.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(900) => {
                        *self.tab.lock().unwrap() = None;
                        return Ok(format!("opened {host} in the user's {}, which can't be read as text until it is started again", b.name));
                    }
                    None => {}
                }
            }
            if began.elapsed() > patience {
                // It may be there all the same, or on its way: saying it has not come would send the model looking for what is in front of it.
                let mut there = String::new();
                if here && let Some(p) = a.page(&now).await {
                    let busy = a.look(&now, None).await.is_ok_and(|w| w.page.busy);
                    let field = self.in_field(a).await;
                    there = if p.url.is_empty() { field.clone() } else { p.url.clone() };
                    // The field has the address as soon as it is being gone to, while the page from before still shows.
                    let going = plain(&field) == plain(url) || p.url.is_empty() && ours(&p) && !field.is_empty();
                    // Nor does every browser show it there: that its own tab is at work says as much.
                    if going || same && busy || plain(&there) == plain(url) {
                        return Ok(self.still_coming(b, host, &p));
                    }
                }
                let what = front(&now).map_or("nothing".into(), |f| format!("\"{}\" ({})", clip(s(f, "title"), 60), s(f, "app")));
                let at = if there.is_empty() { String::new() } else { format!(", at {}", clip(&there, 80)) };
                bail!("{host} has not come up in {} after {} s; in front is {what}{at}", b.name, patience.as_secs());
            }
        }
    }

    /// What the field with the address holds, in the window last looked at.
    async fn in_field(&self, a: &a11y::Desktop) -> String {
        match a.bar() {
            Some((at, _)) => a.held(&at).await,
            None => String::new(),
        }
    }

    /// The page is in front and has not finished coming: what `open` says then.
    fn still_coming(&self, b: &Browser, host: &str, p: &a11y::Page) -> String {
        *self.tab.lock().unwrap() = p.front().cloned();
        format!("{host} is in front in the user's {} and still loading: wait(words) goes on when its words are there, see() shows what there is so far", b.name)
    }

    /// Puts an address in the browser's own field, for the tab in front. False, with nothing typed, if the field didn't take the keyboard.
    async fn address(&self, d: &Arc<crate::desk::Desk>, a: &a11y::Desktop, url: &str, window: Option<u64>) -> Result<bool> {
        let Some((bar, _)) = a.bar() else { return Ok(false) };
        let _h = self.hands.lock().await;
        if !self.has_keys(window).await {
            return Ok(false);
        }
        // A page that changes its address in that very moment has it written anew, and ours stands beside it: then once more.
        for last in [false, true] {
            d.key("ctrl+l").await?;
            if !a.gets(&bar, a11y::FOCUSED).await || !self.has_keys(window).await {
                return Ok(false);
            }
            d.write(url, false, unseen_keep()).await?;
            // Or what it guesses the rest to be goes along.
            d.key("Delete").await?;
            let end = Instant::now() + Duration::from_secs(1);
            // One that tells nothing all that time never does.
            let right = loop {
                let field = a.told(&bar).await.filter(|f| !f.is_empty());
                if field.as_ref().is_some_and(|f| holds(f, url)) {
                    break true;
                }
                if Instant::now() > end {
                    break field.is_none();
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            };
            d.arrived().await;
            if !self.has_keys(window).await {
                return Ok(false);
            }
            if right {
                break;
            }
            if last {
                d.key("Escape").await?;
                return Ok(false);
            }
        }
        d.key("Enter").await?;
        Ok(true)
    }

    /// Keys go to whichever window has the keyboard, and the user may have gone to another.
    async fn has_keys(&self, window: Option<u64>) -> bool {
        front(&self.windows().await).map(id) == window
    }

    /// Presses a shortcut of the browser's, only if `window` still has the keyboard: looked at with the hands held, right before the key.
    async fn press_in(&self, d: &Arc<crate::desk::Desk>, window: Option<u64>, chord: &str) -> Result<()> {
        let _h = self.hands.lock().await;
        if !self.has_keys(window).await {
            bail!("another window came to the front, so {chord} was not pressed");
        }
        d.key(chord).await
    }

    /// The titles of the tabs in the user's browser while another window is in front. With the browser in front the look itself tells them.
    pub(super) async fn their_tabs(&self, all: &[Value]) -> Vec<String> {
        let (Ok(a), Some(b)) = (self.reader(), theirs().await) else { return vec![] };
        let its = apps::windows(all, &b.name);
        match its.first().and_then(|w| w["pid"].as_u64()) {
            Some(pid) if its.iter().all(|w| w["focused"] != true) => a.all_tabs(pid as u32).await.into_iter().map(|t| t.1).collect(),
            _ => vec![],
        }
    }

    /// Remembers what the tab in front shows, so that it is gone on with there when its address is wanted again.
    pub(super) fn seen_tab(&self, p: &a11y::Page) {
        if let Some(t) = p.front().filter(|_| p.url.starts_with("http")) {
            let mut all = self.tabs.lock().unwrap();
            all.retain(|k| k.0 != *t);
            all.push((t.clone(), p.url.clone()));
            let over = all.len().saturating_sub(60);
            all.drain(..over);
        }
    }

    /// Whether the page in front in the user's browser is of this site.
    async fn shown_is(&self, host: &str) -> bool {
        let Ok(a) = self.reader() else { return false };
        a.page(&self.windows().await).await.is_some_and(|p| site(&p.url) == host.trim_start_matches("www."))
    }

    /// The tabs that `url` was last seen in, the latest first: the very page, or anything of its site if only that is asked for.
    fn been(&self, url: &str) -> Vec<a11y::Ref> {
        self.tabs.lock().unwrap().iter().rev().filter(|t| again(url, &t.1)).map(|t| t.0.clone()).collect()
    }

    /// Puts a tab at the front of its window, with the pointer on it.
    async fn show_tab(&self, a: &a11y::Desktop, tab: &a11y::Ref) {
        if let (Some(b), Some(w)) = (a.place(tab).await, front(&self.windows().await)) {
            let n = |k: &str| w[k].as_f64().unwrap_or(0.0);
            self.cursor(n("x") + b[0] + (b[2] / 2.0).min(70.0), n("y") + b[1] + b[3] / 2.0, "click");
            self.arrive().await;
        }
        a.show_tab(tab).await;
    }

    fn point_at_bar(&self, a: &a11y::Desktop) {
        if let Some((_, b)) = a.bar() {
            self.cursor(b[0] + 60.0_f64.min(b[2] / 2.0), b[1] + b[3] / 2.0, "click");
        }
    }

    /// Brings a window to the front and waits until it is there.
    pub(super) async fn in_front(&self, w: Option<u64>) -> Result<()> {
        let Some(w) = w.filter(|_| self.desk.is_some()) else { return Ok(()) };
        self.raise(w).await?;
        for _ in 0..60 {
            if front(&self.windows().await).map(id) == Some(w) {
                return Ok(());
            }
            self.windows_change(Duration::from_millis(15)).await;
        }
        // One with a dialog open doesn't come up itself, the dialog does.
        let all = self.windows().await;
        if let (Some(f), Some(w)) = (front(&all), all.iter().find(|x| x["id"] == w)) && f["pid"] == w["pid"] {
            return Ok(());
        }
        bail!("that window did not come to the front")
    }

    /// The browser in use with its tabs, its window brought to the front if another is.
    async fn tabs_here(&self) -> Result<(Vec<Value>, a11y::Page)> {
        let a = self.reader()?;
        let all = self.windows().await;
        if let Some(p) = a.page(&all).await.filter(|p| p.browser()) {
            return Ok((all, p));
        }
        let b = theirs().await.ok_or_else(|| anyhow!("no browser is in front"))?;
        let w = apps::windows(&all, &b.name).into_iter().max_by_key(|w| w["z"].as_i64()).map(id).ok_or_else(|| anyhow!("no window of {} is open", b.name))?;
        self.in_front(Some(w)).await?;
        let all = self.windows().await;
        let mut p = a.page(&all).await.filter(|p| p.browser());
        if p.is_none() && let Some(pid) = front(&all).and_then(|w| w["pid"].as_u64()) {
            // It may never have been asked.
            a.all_tabs(pid as u32).await;
            p = a.page(&all).await.filter(|p| p.browser());
        }
        let p = p.ok_or_else(|| anyhow!("{} doesn't tell its tabs; use key('ctrl+Tab') and a picture", b.name))?;
        Ok((all, p))
    }

    /// Waits until `is` says so of the browser in front.
    async fn until(&self, ms: u64, is: impl Fn(&a11y::Page) -> bool) -> bool {
        let Ok(a) = self.reader() else { return false };
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            if a.page(&self.windows().await).await.is_some_and(|p| is(&p)) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        false
    }

    /// `tab()` in the user's browser.
    pub async fn their_tab(&self, op: &str, which: &str) -> Result<String> {
        let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
        let (all, p) = self.tabs_here().await?;
        let window = front(&all).map(id);
        let titles = || p.tabs.iter().map(|t| t.1.as_str()).collect::<Vec<_>>().join(" | ");
        let a = self.reader()?;
        if op != "close" && which == "new" {
            self.press_in(d, window, "ctrl+t").await?;
            if !self.until(1500, |now| now.front() != p.front()).await {
                bail!("no new tab came up");
            }
            // It is this job's from now on.
            *self.tab.lock().unwrap() = a.page(&self.windows().await).await.and_then(|p| p.front().cloned());
            return Ok("new tab".into());
        }
        if op != "close" && which != "close" {
            // A number that no tab stands at is part of a name: "2048".
            let hit = which.trim_start_matches("tab ").parse::<usize>().ok().and_then(|n| p.tabs.get(n.wrapping_sub(1)).cloned()).or_else(|| best(&p.tabs, which));
            let (tab, title) = match hit {
                Some(t) => t,
                None => {
                    // In another of its windows.
                    let pid = front(&all).and_then(|w| w["pid"].as_u64()).unwrap_or(0) as u32;
                    let others = a.all_tabs(pid).await;
                    let list: Vec<_> = others.iter().map(|t| (t.0.clone(), t.1.clone())).collect();
                    let Some(t) = best(&list, which) else {
                        // Or one of the separate browser's.
                        if let Some(own) = self.browser_ready()
                            && let Ok(title) = own.switch(which).await
                        {
                            self.set_place(Place::Web);
                            self.browser_front(&own).await;
                            return Ok(format!("switched to {title}"));
                        }
                        bail!("no tab matches \"{which}\"; open are: {}", titles());
                    };
                    let window = others.iter().find(|o| o.0 == t.0).map(|o| o.2.clone()).unwrap_or_default();
                    self.in_front(all.iter().find(|w| s(w, "title") == window).map(id)).await?;
                    t
                }
            };
            self.show_tab(a, &tab).await;
            // A busy browser doesn't always take the first asking.
            if !self.until(1500, |now| now.front() == Some(&tab)).await {
                a.show_tab(&tab).await;
                if !self.until(1500, |now| now.front() == Some(&tab)).await {
                    bail!("the tab \"{title}\" did not come to the front");
                }
            }
            *self.tab.lock().unwrap() = Some(tab);
            return Ok(format!("switched to {title}"));
        }
        // Closing: the one in front, or those that are called so.
        let which = if op == "close" { which } else { "" };
        // A number that no tab stands at may still be what one is called, "2048", but never what several have somewhere.
        let nth = which.trim_start_matches("tab ").parse::<usize>().ok();
        let nth = nth.map(|n| if (1..=p.tabs.len()).contains(&n) { Some(n - 1) } else { matching::sole(n, p.tabs.iter().enumerate().map(|(i, t)| (&t.1, i))) });
        let gone: Vec<(usize, &(_, String))> = p
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, t)| match which {
                "" => *i == p.tab,
                "all" => true,
                "others" | "other" => *i != p.tab,
                _ if nth.is_some() => nth == Some(Some(*i)),
                w => matching::about(&t.1, w) || matching::title(w, &t.1) >= 98.0,
            })
            .collect();
        if gone.is_empty() {
            bail!("no tab matches \"{which}\"; open are: {}", titles());
        }
        let n = gone.len();
        for (done, (_, (tab, title))) in gone.into_iter().enumerate() {
            a.show_tab(tab).await;
            if !a.gets(tab, a11y::SELECTED).await {
                bail!("the tab \"{title}\" did not come to the front, so it was not closed");
            }
            self.press_in(d, window, "ctrl+w").await.with_context(|| format!("\"{title}\" was not closed, after closing {done} of {n}"))?;
            // With its last tab the window goes too.
            let end = Instant::now() + Duration::from_millis(2000);
            loop {
                let now = self.windows().await;
                let there = match a.page(&now).await {
                    Some(p) if p.browser() => p.tabs.iter().any(|t| t.0 == *tab),
                    _ => a.alive(tab).await && now.iter().any(|w| w["focused"] == true && all.iter().any(|o| o["focused"] == true && id(o) == id(w))),
                };
                if !there {
                    break;
                }
                if Instant::now() > end {
                    bail!("the tab \"{title}\" is still open; it may be asking whether to leave the page");
                }
                tokio::time::sleep(Duration::from_millis(12)).await;
            }
        }
        // Back to where they were, if that is still there.
        if let Some(t) = p.front() && a.alive(t).await {
            a.show_tab(t).await;
        }
        Ok(format!("closed {n} tab{}", if n == 1 { "" } else { "s" }))
    }

    /// Back or forward in the user's browser.
    pub async fn their_step(&self, back: bool) -> Result<String> {
        let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
        let (all, p) = self.tabs_here().await?;
        self.press_in(d, front(&all).map(id), if back { "alt+Left" } else { "alt+Right" }).await?;
        let way = if back { "back" } else { "forward" };
        if !self.until(4000, |now| !now.url.is_empty() && (&now.at, &now.url) != (&p.at, &p.url)).await {
            bail!("going {way} changed nothing: there may be no page to go to");
        }
        Ok(format!("went {way}"))
    }

    /// What plays on this computer, in the browser or elsewhere, through the controls that programs give the desktop.
    pub async fn their_media(&self, op: &str, to: &str) -> Result<String> {
        let bus = &self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?.bus;
        crate::system::media(bus, op, to).await
    }
}

fn best(tabs: &[(a11y::Ref, String)], which: &str) -> Option<(a11y::Ref, String)> {
    let hits = tabs.iter().map(|t| (matching::title(which, &t.1), t)).filter(|h| h.0 >= 50.0);
    hits.max_by(|a, b| a.0.total_cmp(&b.0)).map(|h| h.1.clone()).or_else(|| tabs.iter().rev().find(|t| t.1.to_lowercase().contains(&which.to_lowercase())).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_that_is_open_is_gone_on_with() {
        let there = "https://jspaint.app/#local:3f2a";
        assert!(again("https://jspaint.app", there) && again("https://www.jspaint.app/", there), "the site alone");
        assert!(again("https://shop.example/cart?a=1", "https://shop.example/cart?a=1#top"), "the very page");
        assert!(!again("https://shop.example/#/cart", "https://shop.example/#/help") && again("https://shop.example/#/cart", "https://shop.example/#/cart"), "a page behind a #");
        assert!(!again("https://shop.example/cart", "https://shop.example/help"), "another page of the site");
        assert!(!again("https://www.youtube.com/", "https://www.youtube.com/watch?v=x"), "one whose front page is known by its name");
        assert!(!again("https://other.example/", there));
        assert!(resembles("untitled - Paint", "jspaint.app") && resembles("Play Chess Online - Chess.com", "www.chess.com"));
        assert!(!resembles("Inbox - Mail", "jspaint.app") && !resembles("How to get an app", "jspaint.app"));
    }

    #[test]
    fn a_site_that_is_open_is_known_by_its_tab() {
        for (title, url) in [
            ("YouTube", "https://www.youtube.com/"),
            ("(12) YouTube", "https://www.youtube.com/"),
            ("(3) WhatsApp", "https://web.whatsapp.com/"),
            ("Inbox (4) - someone@example.org - Gmail", "https://mail.google.com/"),
        ] {
            assert!(shows(title, home(url).unwrap()), "{title}");
        }
        assert!(!shows("A song - YouTube", "youtube") && !shows("How Gmail works", "gmail"));
        assert!(home("https://www.youtube.com/watch?v=1").is_none() && home("https://example.org/").is_none());
        assert!(blank("about:blank") && blank("") && blank("chrome://new-tab-page/") && !blank("https://example.org/"));
    }
}
