//! GNOME desktop: input through Mutter's RemoteDesktop API, live frames through its ScreenCast API, and window boxes from
//! our Shell extension when it is loaded.
use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::watch;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value as V};
use zbus::{Connection, Proxy};

const RD: &str = "org.gnome.Mutter.RemoteDesktop";
const SC: &str = "org.gnome.Mutter.ScreenCast";
const SHELL: &str = "org.computerdive.Shell";
const ESCAPE: u32 = 0xff1b;

pub struct Desk {
    pub bus: Connection,
    session: OwnedObjectPath,
    stream: OwnedObjectPath,
    pub size: (u32, u32),
    pub node: u32,
    /// When we last moved the real pointer.
    pointed: Mutex<Option<Instant>>,
    frames: tokio::sync::Mutex<Option<Arc<Frames>>>,
    /// What we have put on the clipboard, by type. None until the first time.
    clip: tokio::sync::Mutex<Option<Arc<Clip>>>,
}

struct Clip {
    held: Mutex<Vec<(String, Vec<u8>)>>,
    given: tokio::sync::Notify,
}

const SESSION: &str = "org.gnome.Mutter.RemoteDesktop.Session";
const PLAIN: [&str; 4] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING", "STRING"];

impl Desk {
    pub async fn open() -> Result<Arc<Desk>> {
        let bus = Connection::session().await.context("no session bus")?;
        let rd = Proxy::new(&bus, RD, "/org/gnome/Mutter/RemoteDesktop", RD).await?;
        let session: OwnedObjectPath = rd.call("CreateSession", &()).await?;
        let sess = Proxy::new(&bus, RD, session.clone(), "org.gnome.Mutter.RemoteDesktop.Session").await?;
        let id: String = sess.get_property("SessionId").await?;
        let sc = Proxy::new(&bus, SC, "/org/gnome/Mutter/ScreenCast", SC).await?;
        let opts: HashMap<&str, V> = HashMap::from([("remote-desktop-session-id", V::from(id))]);
        let cast: OwnedObjectPath = sc.call("CreateSession", &(opts,)).await?;
        let cast = Proxy::new(&bus, SC, cast, "org.gnome.Mutter.ScreenCast.Session").await?;
        // cursor-mode 0: the pointer is left out of the frames, so vision and games never see it.
        let props: HashMap<&str, V> = HashMap::from([("cursor-mode", V::from(0u32))]);
        let stream: OwnedObjectPath = cast.call("RecordMonitor", &("", props)).await?;
        let st = Proxy::new(&bus, SC, stream.clone(), "org.gnome.Mutter.ScreenCast.Stream").await?;
        let mut added = st.receive_signal("PipeWireStreamAdded").await?;
        sess.call::<_, _, ()>("Start", &()).await?;
        let msg = tokio::time::timeout(Duration::from_secs(5), added.next()).await.context("no screen stream")?.ok_or_else(|| anyhow!("no screen stream"))?;
        let node: u32 = msg.body().deserialize()?;
        let params: HashMap<String, OwnedValue> = st.get_property("Parameters").await.unwrap_or_default();
        let size = params.get("size").and_then(|v| <(i32, i32)>::try_from(v.clone()).ok()).unwrap_or((1280, 800));
        let d = Arc::new(Desk { bus, session, stream, size: (size.0 as u32, size.1 as u32), node, pointed: Default::default(), frames: Default::default(), clip: Default::default() });
        // Mutter creates the virtual keyboard on first use and apps miss that first press, so spend it on an unmapped key.
        for down in [true, false] {
            d.send("NotifyKeyboardKeycode", &(240u32, down)).await?;
        }
        // The same goes for the pointer, where the computer has none of its own.
        d.send("NotifyPointerMotionRelative", &(0.0f64, 0.0f64)).await?;
        Ok(d)
    }

    /// Sends an input event without waiting for the compositor's answer: microseconds instead of a round trip.
    async fn send<B: serde::ser::Serialize + zbus::zvariant::DynamicType>(&self, method: &str, body: &B) -> Result<()> {
        let m = zbus::message::Message::method_call(self.session.clone(), method)?
            .destination(RD)?
            .interface("org.gnome.Mutter.RemoteDesktop.Session")?
            .with_flags(zbus::message::Flags::NoReplyExpected)?
            .build(body)?;
        self.bus.send(&m).await?;
        Ok(())
    }

    /// Returns once the compositor has handled everything sent so far.
    pub async fn flush(&self) -> Result<()> {
        self.bus.call_method(Some(RD), "/org/gnome/Mutter/RemoteDesktop", Some("org.freedesktop.DBus.Peer"), "Ping", &()).await?;
        Ok(())
    }

    /// The real pointer is in our hands, or was a moment ago.
    pub fn pointing(&self) -> bool {
        self.pointed.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
    }

    pub async fn move_to(&self, x: f64, y: f64) -> Result<()> {
        *self.pointed.lock().unwrap() = Some(Instant::now());
        // Past the edge it would stop short, and that would look like the user's own hand.
        let (x, y) = (x.clamp(0.0, self.size.0 as f64 - 1.0), y.clamp(0.0, self.size.1 as f64 - 1.0));
        // Told to the shell first, so it can tell our motion from the user's.
        self.expect(x, y).await;
        self.send("NotifyPointerMotionAbsolute", &(self.stream.as_str(), x, y)).await
    }

    pub async fn button(&self, b: &str, down: bool) -> Result<()> {
        let code = match b {
            "right" => 0x111,
            "middle" => 0x112,
            _ => 0x110,
        };
        self.send("NotifyPointerButton", &(code, down)).await
    }

    pub async fn click(&self, x: f64, y: f64, button: &str, count: u32) -> Result<()> {
        self.move_to(x, y).await?;
        for _ in 0..count {
            self.button(button, true).await?;
            self.button(button, false).await?;
        }
        self.flush().await
    }

    pub async fn drag(&self, a: (f64, f64), b: (f64, f64)) -> Result<()> {
        self.move_to(a.0, a.1).await?;
        self.button("left", true).await?;
        for i in 1..=12 {
            let k = i as f64 / 12.0;
            self.move_to(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k).await?;
            tokio::time::sleep(Duration::from_millis(4)).await;
        }
        self.button("left", false).await?;
        self.flush().await
    }

    pub async fn sym(&self, sym: u32, down: bool) -> Result<()> {
        if down && sym == ESCAPE {
            // Or the shell would take it for the user's, which means stop.
            self.expect(-1.0, -1.0).await;
        }
        self.send("NotifyKeyboardKeysym", &(sym, down)).await
    }

    pub async fn key(&self, chord: &str) -> Result<()> {
        let k = crate::keys::parse(chord)?;
        let mods: Vec<u32> = [(1, 0xffe9), (2, 0xffe3), (4, 0xffeb), (8, 0xffe1)].iter().filter(|m| k.mods & m.0 != 0).map(|m| m.1).collect();
        for m in &mods {
            self.sym(*m, true).await?;
        }
        self.sym(k.sym, true).await?;
        self.sym(k.sym, false).await?;
        for m in mods.iter().rev() {
            self.sym(*m, false).await?;
        }
        self.flush().await
    }

    /// Types `text`, or pastes it when it is long or has what the keyboard doesn't; the clipboard is put back after.
    pub async fn write(&self, text: &str, terminal: bool) -> Result<()> {
        if text.is_ascii() && text.len() < 200 {
            return self.type_text(text).await;
        }
        let c = self.clipboard().await.context("this app only takes keyboard characters, and the clipboard is not to be had")?;
        let before = self.copied().await;
        *c.held.lock().unwrap() = PLAIN.iter().map(|m| (m.to_string(), text.as_bytes().to_vec())).collect();
        self.offer(&c).await?;
        let given = c.given.notified();
        self.key(if terminal { "ctrl+shift+v" } else { "ctrl+v" }).await?;
        let taken = tokio::time::timeout(Duration::from_millis(1500), given).await.is_ok();
        // Some apps ask twice.
        tokio::time::sleep(Duration::from_millis(60)).await;
        *c.held.lock().unwrap() = before;
        self.offer(&c).await?;
        if !taken {
            bail!("the app did not take the text");
        }
        Ok(())
    }

    async fn clipboard(&self) -> Result<Arc<Clip>> {
        let mut g = self.clip.lock().await;
        if let Some(c) = g.as_ref() {
            return Ok(c.clone());
        }
        let p = Proxy::new(&self.bus, RD, self.session.clone(), SESSION).await?;
        p.call::<_, _, ()>("EnableClipboard", &(HashMap::<&str, V>::new(),)).await?;
        let c = Arc::new(Clip { held: Default::default(), given: Default::default() });
        let mut asked = p.receive_signal("SelectionTransfer").await?;
        let (me, p) = (c.clone(), p.to_owned());
        tokio::spawn(async move {
            while let Some(m) = asked.next().await {
                let Ok((kind, serial)) = m.body().deserialize::<(String, u32)>() else { continue };
                let data = me.held.lock().unwrap().iter().find(|h| h.0 == kind).map(|h| h.1.clone());
                let Ok(fd) = p.call::<_, _, zbus::zvariant::OwnedFd>("SelectionWrite", &(serial,)).await else { continue };
                let ok = match (data, tokio::net::unix::pipe::Sender::from_owned_fd(fd.into())) {
                    (Some(d), Ok(mut f)) => matches!(tokio::time::timeout(Duration::from_secs(3), f.write_all(&d)).await, Ok(Ok(()))),
                    _ => false,
                };
                let _ = p.call::<_, _, ()>("SelectionWriteDone", &(serial, ok)).await;
                me.given.notify_waiters();
            }
        });
        Ok(g.insert(c).clone())
    }

    /// Says what we have for the clipboard now.
    async fn offer(&self, c: &Clip) -> Result<()> {
        let kinds: Vec<String> = c.held.lock().unwrap().iter().map(|h| h.0.clone()).collect();
        // Nothing at all means it is empty again.
        let opts: HashMap<&str, V> = if kinds.is_empty() { HashMap::new() } else { HashMap::from([("mime-types", V::from(kinds))]) };
        self.bus.call_method(Some(RD), &self.session, Some(SESSION), "SetSelection", &(opts,)).await?;
        Ok(())
    }

    /// What is on the user's clipboard, in the kinds that matter, to be put back.
    async fn copied(&self) -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<(String, Vec<u8>)> = vec![];
        for kind in [PLAIN[0], "text/html", "image/png", "text/uri-list", "x-special/gnome-copied-files"] {
            let Ok(m) = self.bus.call_method(Some(RD), &self.session, Some(SESSION), "SelectionRead", &(kind,)).await else { continue };
            let Ok(fd) = m.body().deserialize::<zbus::zvariant::OwnedFd>() else { continue };
            let Ok(f) = tokio::net::unix::pipe::Receiver::from_owned_fd(fd.into()) else { continue };
            let mut v = vec![];
            if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_millis(700), f.take(64 << 20).read_to_end(&mut v)).await
                && !v.is_empty()
            {
                if kind == PLAIN[0] {
                    out.extend(PLAIN[1..].iter().map(|m| (m.to_string(), v.clone())));
                }
                out.push((kind.into(), v));
            }
        }
        out
    }

    async fn type_text(&self, text: &str) -> Result<()> {
        for (i, c) in text.chars().enumerate() {
            let s = crate::keys::keysym(c);
            self.sym(s, true).await?;
            self.sym(s, false).await?;
            // Apps read keys in order but some drop them when hundreds land in one frame.
            if i % 24 == 23 {
                self.flush().await?;
                tokio::time::sleep(Duration::from_millis(4)).await;
            }
        }
        self.flush().await
    }

    pub async fn wheel(&self, steps: i32, horizontal: bool) -> Result<()> {
        self.send("NotifyPointerAxisDiscrete", &(horizontal as u32, steps)).await?;
        self.flush().await
    }

    /// Leaves GNOME's overview if it is open: windows are shrunk there and clicks would miss.
    pub async fn close_overview(&self) {
        if let Ok(p) = Proxy::new(&self.bus, "org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell").await
            && p.get_property::<bool>("OverviewActive").await.unwrap_or(false)
        {
            let _ = p.set_property("OverviewActive", false).await;
        }
    }

    pub async fn windows(&self) -> Result<Vec<Value>> {
        let r = tokio::time::timeout(
            Duration::from_millis(300),
            self.bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), "GetWindows", &()),
        )
        .await??;
        let s: String = r.body().deserialize()?;
        Ok(serde_json::from_str(&s)?)
    }

    pub async fn focus_window(&self, id: u64) -> Result<bool> {
        let r = self.bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), "FocusWindow", &(id,)).await?;
        Ok(r.body().deserialize()?)
    }

    /// False when our extension isn't there to do it.
    pub async fn window_action(&self, id: u64, what: &str) -> Result<bool> {
        let r = self.bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), "WindowAction", &(id, what)).await;
        Ok(match r {
            Ok(m) => m.body().deserialize()?,
            Err(_) => false,
        })
    }

    /// Tells the extension the next pointer motion is ours, so it isn't taken for the user grabbing the mouse.
    async fn expect(&self, x: f64, y: f64) {
        if let Ok(b) = zbus::message::Message::method_call("/org/computerdive/Shell", "Expect")
            .and_then(|b| b.destination(SHELL))
            .and_then(|b| b.interface(SHELL))
            .and_then(|b| b.with_flags(zbus::message::Flags::NoReplyExpected))
            && let Ok(m) = b.build(&(x, y))
        {
            let _ = self.bus.send(&m).await;
        }
    }

    pub async fn frames(&self) -> Result<Arc<Frames>> {
        let mut g = self.frames.lock().await;
        // The capture ends by itself when the screen changes size.
        if let Some(f) = g.as_ref().filter(|f| f.seq.has_changed().is_ok()) {
            return Ok(f.clone());
        }
        *g = None;
        Ok(g.insert(Frames::start(self.node).await?).clone())
    }

    /// The frames if they are already coming in; never waits for them.
    pub fn frames_now(&self) -> Option<Arc<Frames>> {
        self.frames.try_lock().ok()?.clone().filter(|f| f.seq.has_changed().is_ok())
    }

    /// Stops the capture, unless a reflex program is using it: copying every frame costs a few percent of a core.
    pub async fn rest(&self) {
        let mut g = self.frames.lock().await;
        if g.as_ref().is_some_and(|f| Arc::strong_count(f) == 1) {
            *g = None;
        }
    }
}

/// Newest screen frame in shared memory, written by `eyes/dive_eyes.py`.
pub struct Frames {
    map: memmap2::MmapRaw,
    pub seq: watch::Receiver<u64>,
    _child: tokio::process::Child,
}

const HEAD: usize = 64;

impl Frames {
    async fn start(node: u32) -> Result<Arc<Frames>> {
        let path = crate::paths::runtime().join(format!("frames-{}", std::process::id()));
        let script = crate::paths::repo().join("eyes/dive_eyes.py");
        let mut child = tokio::process::Command::new("/usr/bin/python3")
            .arg(script)
            .arg(node.to_string())
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let first = tokio::time::timeout(Duration::from_secs(8), lines.next_line()).await.context("screen capture did not start")??;
        let Some(first) = first else { bail!("screen capture failed") };
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&path)?;
        let map = memmap2::MmapOptions::new().map_raw(&f)?;
        let _ = std::fs::remove_file(&path);
        let (tx, seq) = watch::channel(first.trim().parse().unwrap_or(0));
        tokio::spawn(async move {
            while let Ok(Some(l)) = lines.next_line().await {
                if let Ok(n) = l.trim().parse() {
                    let _ = tx.send(n);
                }
            }
        });
        Ok(Arc::new(Frames { map, seq, _child: child }))
    }

    /// Copies the newest frame out. Returns (width, height, capture time in µs since boot, BGRx bytes).
    pub fn latest(&self, out: &mut Vec<u8>) -> (usize, usize, u64) {
        // SAFETY: the writer never touches the slot named in the header until two newer frames exist; the sequence
        // number is checked again after the copy and the copy is repeated if the slot was reused.
        unsafe {
            let p = self.map.as_ptr();
            let rd = |i: usize| (p as *const AtomicU64).add(i).as_ref().unwrap().load(Ordering::Acquire);
            loop {
                let seq = rd(0);
                let (w, h) = (rd(1) as usize, rd(2) as usize);
                let n = w * h * 4;
                let slot = (seq % 3) as usize;
                let ts = rd(4 + slot);
                out.clear();
                out.reserve(n);
                std::ptr::copy_nonoverlapping(p.add(HEAD + slot * n), out.as_mut_ptr(), n);
                out.set_len(n);
                if rd(0) < seq + 2 {
                    return (w, h, ts);
                }
            }
        }
    }
}
