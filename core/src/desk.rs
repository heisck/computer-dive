//! GNOME desktop: input through Mutter's RemoteDesktop API, live frames through its ScreenCast API, and window boxes from
//! our Shell extension when it is loaded.
use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::watch;
use zbus::{OwnedObjectPath, OwnedVariant as OwnedValue, Variant as V};
use zbus::{Connection, Proxy};

const RD: &str = "org.gnome.Mutter.RemoteDesktop";
const SC: &str = "org.gnome.Mutter.ScreenCast";
const SHELL: &str = "org.computerdive.Shell";
const ESCAPE: u32 = 0xff1b;
/// How long the user may keep the mouse to themselves before what needs it is given up.
const BUSY: Duration = Duration::from_secs(5);

/// What a long drag takes from one place to the next, in the extension too.
pub const STEP_MS: u64 = 6;

pub struct Desk {
    pub bus: Connection,
    now: Mutex<Arc<Session>>,
    /// Only one opens a new one.
    opening: tokio::sync::Mutex<()>,
    /// When we last moved the real pointer, and where to.
    pointed: Mutex<Option<Instant>>,
    at: Mutex<(f64, f64)>,
    /// What the loaded copy of our extension is too old for.
    lacks: Mutex<HashSet<&'static str>>,
    /// The extension has the pointer staying where we pointed.
    held: AtomicBool,
    /// Goes up when a long drag under way is to be let go where it has got to.
    cuts: AtomicU64,
    /// Where something was last pointed at on purpose: the wheel is for what is there.
    pub aim: Mutex<Option<(f64, f64)>>,
    /// Our last click, and where.
    tapped: Mutex<Option<Tapped>>,
    /// While the user has the mouse themselves.
    pub hold: Hold,
    /// When we last pressed a key that GNOME may not have come to yet, in ms of the clock that it goes by too.
    keyed: Mutex<Option<u64>>,
    /// The windows as our extension last told of them; it does so whenever they change.
    known: Mutex<Option<Known>>,
    /// The window the shell was last told our keys are for; 0 for whatever is in front.
    meant: AtomicU64,
    /// The window that was last seen to be the right one for keys, and how many acts of ours there had been by then.
    checked: Mutex<(u64, u64)>,
    /// Keys of ours may not have arrived, as the user had gone to another window.
    lost: AtomicBool,
    /// Told anew.
    told: tokio::sync::Notify,
    /// Every window there has been, and when the last new one was first told of.
    came: Mutex<(Option<HashSet<u64>>, Option<Instant>)>,
    /// Counts what we do that may change them.
    acts: AtomicU64,
    frames: tokio::sync::Mutex<Eyes>,
    /// The capture won't begin; it is being tried at the side.
    unseeing: AtomicBool,
    /// When somebody last needed to see the screen, and word of it.
    used: Mutex<Option<Instant>>,
    pub looked: tokio::sync::Notify,
    /// What we have put on the clipboard, by type. None until the first time.
    clip: tokio::sync::Mutex<Option<Arc<Clip>>>,
}

/// Keeps what comes next waiting for a while, without ending it.
#[derive(Default)]
pub struct Hold(Mutex<Option<Instant>>);

impl Hold {
    /// Nothing goes on for this long, counted from now.
    pub fn on(&self, time: Duration) {
        *self.0.lock().unwrap() = Some(Instant::now() + time);
    }

    pub fn off(&self) {
        *self.0.lock().unwrap() = None;
    }

    pub fn is_on(&self) -> bool {
        self.0.lock().unwrap().is_some_and(|t| Instant::now() < t)
    }

    /// Returns once nothing is held; true if there was a wait.
    pub async fn free(&self) -> bool {
        let was = self.is_on();
        while self.is_on() {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        was
    }
}

/// GNOME's leave to use the pointer, the keyboard and the screen. It ends when the user presses "Stop Screen Sharing", for one.
struct Session {
    path: OwnedObjectPath,
    stream: OwnedObjectPath,
    node: u32,
    /// As windows and pages count it: a 1920 wide screen set to 125% is 1536 wide.
    size: (u32, u32),
    /// Pixels of the screen itself to one of those. Frames come in them, and Mutter takes the pointer's place in them.
    dense: f64,
    over: Arc<AtomicBool>,
}

struct Clip {
    held: Mutex<Vec<(String, Vec<u8>)>>,
    /// Counts what of it somebody has taken. Who, the compositor doesn't say.
    taken: watch::Sender<u64>,
    /// When the last one asked for what we offer.
    last: Mutex<Option<Instant>>,
    /// The kinds of what somebody else has put there, and whether what is there is ours.
    others: Mutex<(Vec<String>, bool)>,
    /// The last paste that was seen to have arrived.
    arrived: watch::Sender<u64>,
    /// The number of the last paste, and what it still owes the user. Held for as long as one is pasting.
    owed: tokio::sync::Mutex<(u64, Option<Owed>)>,
}

/// What was on the clipboard before our text, which is to go back there once the app has that.
struct Owed {
    before: Kinds,
    text: Vec<u8>,
    /// How much had been taken when the key was pressed: what is taken after that is for the app.
    since: u64,
}

/// When a click of ours was, where, and whether a key was pressed since.
type Tapped = (Instant, (f64, f64), bool);

struct Known {
    /// Counts their changes.
    n: u64,
    all: Vec<Value>,
    /// When that was said, and what we had done by the time it was asked for.
    at: Instant,
    acts: u64,
    /// When GNOME last had something from the keyboard or the mouse, on the same clock as `keyed`.
    input: u64,
}

/// For so long what the extension has told of the windows is gone by without asking.
const HOLDS: Duration = Duration::from_secs(2);
/// So long a window is new: GNOME may still be growing it to its size, and a click at its place then goes to what lies under it.
const NEW: Duration = Duration::from_secs(3);

/// Milliseconds on the clock GNOME tells of input by.
fn clock() -> u64 {
    crate::reflex::now_us() / 1000
}

type Kinds = Vec<(String, Vec<u8>)>;
/// How long an app may take to ask for what is pasted before that is said.
const PASTE_WAIT: Duration = Duration::from_secs(5);
/// One that never asks gets this long, then the old content goes back.
const NEVER: Duration = Duration::from_secs(60);

impl Session {
    async fn open(bus: &Connection) -> Result<Session> {
        // So that the top bar isn't lit up for it. Without our extension it is.
        let _ = tokio::time::timeout(Duration::from_secs(2), bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), "ExpectSession", &())).await;
        let rd = Proxy::new(bus, RD, "/org/gnome/Mutter/RemoteDesktop", RD).await?;
        let path: OwnedObjectPath = rd.call("CreateSession", &()).await?;
        let sess = Proxy::new(bus, RD, path.clone(), SESSION).await?;
        let id: String = sess.get_property("SessionId").await?;
        let sc = Proxy::new(bus, SC, "/org/gnome/Mutter/ScreenCast", SC).await?;
        let opts: HashMap<&str, V> = HashMap::from([("remote-desktop-session-id", V::from(id))]);
        let cast: OwnedObjectPath = sc.call("CreateSession", &(opts,)).await?;
        let cast = Proxy::new(bus, SC, cast, "org.gnome.Mutter.ScreenCast.Session").await?;
        // cursor-mode 0: the pointer is left out of the frames, so vision and games never see it.
        let props: HashMap<&str, V> = HashMap::from([("cursor-mode", V::from(0u32))]);
        let stream: OwnedObjectPath = cast.call("RecordMonitor", &("", props)).await?;
        let st = Proxy::new(bus, SC, stream.clone(), "org.gnome.Mutter.ScreenCast.Stream").await?;
        let mut added = st.receive_signal("PipeWireStreamAdded").await?;
        let mut closed = sess.receive_signal("Closed").await?;
        sess.call::<_, _, ()>("Start", &()).await?;
        let msg = tokio::time::timeout(Duration::from_secs(5), added.next()).await.context("no screen stream")?.ok_or_else(|| anyhow!("no screen stream"))?;
        let node: u32 = msg.body().deserialize()?;
        let params: HashMap<String, OwnedValue> = st.get_property("Parameters").await.unwrap_or_default();
        let size = params.get("size").and_then(|v| <(i32, i32)>::try_from(v.clone()).ok()).unwrap_or((1280, 800));
        let dense = dense(bus).await.unwrap_or(1.0);
        let over = Arc::new(AtomicBool::new(false));
        let o = over.clone();
        tokio::spawn(async move {
            closed.next().await;
            o.store(true, Ordering::SeqCst);
        });
        Ok(Session { path, stream, node, size: (size.0 as u32, size.1 as u32), dense, over })
    }
}

type Monitor = (String, String, String, String);
type Props = HashMap<String, OwnedValue>;
type Mode = (String, i32, i32, f64, f64, Vec<f64>, Props);
type Logical = (i32, i32, f64, u32, bool, Vec<Monitor>, Props);
type State = (u32, Vec<(Monitor, Vec<Mode>, Props)>, Vec<Logical>, Props);

/// The scale set for the main screen, where Mutter lays the desktop out in scaled pixels.
async fn dense(bus: &Connection) -> Result<f64> {
    const DC: &str = "org.gnome.Mutter.DisplayConfig";
    let r = bus.call_method(Some(DC), "/org/gnome/Mutter/DisplayConfig", Some(DC), "GetCurrentState", &()).await?;
    let (_, _, all, props): State = r.body().deserialize()?;
    let scaled = props.get("layout-mode").is_none_or(|v| u32::try_from(v).is_ok_and(|m| m == 1));
    Ok(all.iter().find(|m| m.4).filter(|_| scaled).map_or(1.0, |m| m.2))
}

const SESSION: &str = "org.gnome.Mutter.RemoteDesktop.Session";
const PLAIN: [&str; 4] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING", "STRING"];

impl Desk {
    pub async fn open() -> Result<Arc<Desk>> {
        let bus = Connection::session().await.context("no session bus")?;
        let s = Session::open(&bus).await?;
        let d = Arc::new(Desk { bus, now: Mutex::new(s.into()), opening: Default::default(), pointed: Default::default(), at: Default::default(), lacks: Default::default(), held: Default::default(), cuts: Default::default(), aim: Default::default(), tapped: Default::default(), hold: Default::default(), keyed: Default::default(), known: Default::default(), meant: Default::default(), checked: Default::default(), lost: Default::default(), told: Default::default(), came: Default::default(), acts: Default::default(), frames: Default::default(), unseeing: Default::default(), used: Default::default(), looked: Default::default(), clip: Default::default() });
        d.wake().await?;
        d.listen().await?;
        Ok(d)
    }

    /// Hears of every change of the windows.
    async fn listen(self: &Arc<Self>) -> Result<()> {
        let shell = Proxy::new(&self.bus, SHELL, "/org/computerdive/Shell", SHELL).await?;
        let mut lost = shell.receive_signal("KeyLost").await?;
        let me = Arc::downgrade(self);
        tokio::spawn(async move {
            while lost.next().await.is_some() {
                let Some(d) = me.upgrade() else { return };
                d.lost.store(true, Ordering::SeqCst);
            }
        });
        let mut news = shell.receive_signal("Windows").await?;
        let me = Arc::downgrade(self);
        tokio::spawn(async move {
            while let Some(m) = news.next().await {
                let Some(d) = me.upgrade() else { return };
                let Ok((n, s)) = m.body().deserialize::<(u64, String)>() else { continue };
                {
                    let all: Vec<Value> = serde_json::from_str(&s).unwrap_or_default();
                    d.note(&all);
                    let mut k = d.known.lock().unwrap();
                    match k.as_mut() {
                        Some(k) if n > k.n => (k.n, k.all, k.at) = (n, all, Instant::now()),
                        Some(k) if n == k.n => {}
                        // The extension was started anew, or it isn't known yet what this follows.
                        _ => *k = None,
                    }
                }
                d.told.notify_waiters();
            }
        });
        Ok(())
    }

    /// Something was done just now that may have changed the windows: what is known of them doesn't hold any longer.
    pub fn acted(&self) {
        self.acts.fetch_add(1, Ordering::SeqCst);
    }

    /// Asks how the windows are now, after all that we did so far.
    pub async fn ask_windows(&self) -> Result<Vec<Value>> {
        let acts = self.acts.load(Ordering::SeqCst);
        if !self.lacks.lock().unwrap().contains("Now") {
            match self.bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), "Now", &()).await {
                Ok(r) => {
                    let (n, input, s) = r.body().deserialize::<(u64, u64, String)>()?;
                    let told: Vec<Value> = serde_json::from_str(&s)?;
                    self.note(&told);
                    let mut k = self.known.lock().unwrap();
                    // A later change may have been told of while this was on its way.
                    let all = match k.take() { Some(k) if k.n >= n => (k.n, k.all), _ => (n, told) };
                    *k = Some(Known { n: all.0, all: all.1, at: Instant::now(), acts, input });
                    return Ok(k.as_ref().map(|k| k.all.clone()).unwrap_or_default());
                }
                Err(e) if e.to_string().contains("UnknownMethod") => drop(self.lacks.lock().unwrap().insert("Now")),
                Err(e) => return Err(e.into()),
            }
        }
        let r = self.bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), "GetWindows", &()).await?;
        let all: Vec<Value> = serde_json::from_str(&r.body().deserialize::<String>()?)?;
        self.note(&all);
        Ok(all)
    }

    fn note(&self, all: &[Value]) {
        let mut came = self.came.lock().unwrap();
        let ids = all.iter().filter_map(|w| w["id"].as_u64());
        match &mut came.0 {
            // What is there when first asked has been there for long.
            None => came.0 = Some(ids.collect()),
            Some(was) => {
                if ids.fold(false, |new, id| was.insert(id) | new) {
                    came.1 = Some(Instant::now());
                }
            }
        }
    }

    /// Whether a window has only just come.
    pub fn newcomer(&self) -> bool {
        self.came.lock().unwrap().1.is_some_and(|t| t.elapsed() < NEW)
    }

    /// Mutter creates the virtual keyboard on first use and apps miss that first press, so spend it on an unmapped key.
    async fn wake(&self) -> Result<()> {
        for down in [true, false] {
            self.send("NotifyKeyboardKeycode", &(240u32, down)).await?;
        }
        // The same goes for the pointer, where the computer has none of its own.
        self.send("NotifyPointerMotionRelative", &(0.0f64, 0.0f64)).await
    }

    /// The session in use; a new one if the last was ended. Without this every click after that would go nowhere, without a word.
    async fn session(&self) -> Result<Arc<Session>> {
        let live = || Some(self.now.lock().unwrap().clone()).filter(|s| !s.over.load(Ordering::SeqCst));
        if let Some(s) = live() {
            return Ok(s);
        }
        let _one = self.opening.lock().await;
        if let Some(s) = live() {
            return Ok(s);
        }
        crate::trace("the desktop session was ended; opening a new one");
        let s = Arc::new(Session::open(&self.bus).await.context("the screen and mouse session was ended, and a new one could not be opened")?);
        *self.now.lock().unwrap() = s.clone();
        *self.clip.lock().await = None;
        Box::pin(self.wake()).await?;
        // Apps need a moment to learn of the new pointer, and miss the first click otherwise.
        tokio::time::sleep(Duration::from_millis(200)).await;
        Ok(s)
    }
    /// Sends an input event without waiting for the compositor's answer: microseconds instead of a round trip.
    async fn send<B: serde::ser::Serialize + zbus::DynamicType>(&self, method: &str, body: &B) -> Result<()> {
        let s = self.session().await?;
        self.send_in(&s, method, body).await
    }

    async fn send_in<B: serde::ser::Serialize + zbus::DynamicType>(&self, s: &Session, method: &str, body: &B) -> Result<()> {
        let m = zbus::message::Message::method_call(s.path.clone(), method)
            .destination(RD)
            .interface("org.gnome.Mutter.RemoteDesktop.Session")
            .with_flags(zbus::message::Flags::NO_REPLY_EXPECTED)
            .build(body)?;
        let sent = self.bus.send(&m).await;
        self.acted();
        Ok(sent?)
    }

    /// Returns once the compositor has handled everything sent so far. Any other answer of GNOME's tells the same: it takes things in their order.
    pub async fn flush(&self) -> Result<()> {
        self.bus.call_method(Some(RD), "/org/gnome/Mutter/RemoteDesktop", Some("org.freedesktop.DBus.Peer"), "Ping", &()).await?;
        Ok(())
    }

    pub fn size(&self) -> (u32, u32) {
        self.now.lock().unwrap().size
    }

    /// Pixels of a frame to each of those.
    pub fn dense(&self) -> f64 {
        self.now.lock().unwrap().dense
    }

    /// The real pointer is in our hands, or was a moment ago.
    pub fn pointing(&self) -> bool {
        self.pointed.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
    }

    /// The pointer stays there for a while. With our extension the user doesn't see it go, and has it back as soon as they move it.
    pub async fn move_to(&self, x: f64, y: f64) -> Result<()> {
        self.hold.free().await;
        // Past the edge it would stop short, and that would look like the user's own hand.
        let s = self.session().await?;
        let (x, y) = (x.clamp(0.0, s.size.0 as f64 - 1.0), y.clamp(0.0, s.size.1 as f64 - 1.0));
        *self.at.lock().unwrap() = (x, y);
        if self.by_shell("Point", &(x, y)).await? {
            self.held.store(true, Ordering::Relaxed);
            return Ok(());
        }
        *self.pointed.lock().unwrap() = Some(Instant::now());
        // Told to the shell first, so it can tell our motion from the user's.
        self.expect(x, y).await;
        self.send_in(&s, "NotifyPointerMotionAbsolute", &(s.stream.as_str(), x * s.dense, y * s.dense)).await
    }

    /// Rests the pointer there, and returns once it is there.
    pub async fn hover(&self, x: f64, y: f64) -> Result<()> {
        self.move_to(x, y).await?;
        *self.aim.lock().unwrap() = Some((x, y));
        if self.held.load(Ordering::Relaxed) { Ok(()) } else { self.flush().await }
    }

    /// The user gets their pointer back now, if it is staying somewhere for us.
    pub async fn let_go(&self) {
        if self.held.swap(false, Ordering::Relaxed) {
            self.tell("Rest", &()).await;
        }
    }

    /// What comes next may have an app change the pointer's picture; the user is to go on seeing the one they had.
    pub async fn keep_picture(&self) {
        self.tell("KeepPicture", &()).await;
    }

    pub async fn button(&self, b: &str, down: bool) -> Result<()> {
        if self.held.load(Ordering::Relaxed) && b == "left" {
            let end = Instant::now() + BUSY;
            // The user has moved it away: back to the place first. A button that was down has been let go for them.
            while !self.ask("Press", &(down,)).await?.unwrap_or(false) && down {
                if Instant::now() > end {
                    bail!("the user is using the mouse");
                }
                let (x, y) = *self.at.lock().unwrap();
                self.move_to(x, y).await?;
            }
            return Ok(());
        }
        if self.hold.free().await {
            // They have moved it meanwhile.
            let (x, y) = *self.at.lock().unwrap();
            self.move_to(x, y).await?;
        }
        let code = match b {
            "right" => 0x111,
            "middle" => 0x112,
            _ => 0x110,
        };
        self.send("NotifyPointerButton", &(code, down)).await
    }

    /// What the shell says to it. None without our extension, or with one too old for it.
    async fn ask<B: serde::ser::Serialize + zbus::DynamicType>(&self, method: &'static str, body: &B) -> Result<Option<bool>> {
        if self.lacks.lock().unwrap().contains(method) {
            return Ok(None);
        }
        // For this the session is needed too: with it goes the leave to use the pointer.
        self.session().await?;
        let answer = self.bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), method, body).await;
        self.acted();
        match answer {
            Ok(m) => Ok(Some(m.body().deserialize()?)),
            Err(e) => {
                crate::trace(&format!("the shell can't {method}, so it is done with the real pointer: {e}"));
                // Any other trouble may pass: the extension is off while the screen is locked, for one.
                if e.to_string().contains("UnknownMethod") {
                    self.lacks.lock().unwrap().insert(method);
                }
                Ok(None)
            }
        }
    }

    /// Has the shell do it there and leave the user's pointer where it is. False if it can't.
    async fn by_shell<B: serde::ser::Serialize + zbus::DynamicType>(&self, method: &'static str, body: &B) -> Result<bool> {
        let end = Instant::now() + BUSY;
        loop {
            self.hold.free().await;
            match self.ask(method, body).await? {
                None => return Ok(false),
                Some(true) => return Ok(true),
                Some(false) if Instant::now() < end => tokio::time::sleep(Duration::from_millis(20)).await,
                Some(false) => bail!("the user is using the mouse"),
            }
        }
    }

    /// Where our last click was, if that is not long ago and no key was pressed since.
    pub fn clicked(&self) -> Option<(f64, f64)> {
        self.tapped.lock().unwrap().filter(|t| t.0.elapsed() < Duration::from_secs(5) && !t.2).map(|t| t.1)
    }

    /// Lets the double-click time go by if our last click was here, so that the next one doesn't select a word or a line.
    pub async fn apart(&self, x: f64, y: f64) {
        let last = *self.tapped.lock().unwrap();
        if let Some((t, at, _)) = last && (at.0 - x).hypot(at.1 - y) < 10.0 {
            tokio::time::sleep(Duration::from_millis(450).saturating_sub(t.elapsed())).await;
        }
    }

    pub async fn click(&self, x: f64, y: f64, button: &str, count: u32) -> Result<()> {
        let r = self.click_now(x, y, button, count).await;
        *self.tapped.lock().unwrap() = Some((Instant::now(), (x, y), false));
        r
    }

    async fn click_now(&self, x: f64, y: f64, button: &str, count: u32) -> Result<()> {
        let s = self.size();
        let at = (x.clamp(0.0, s.0 as f64 - 1.0), y.clamp(0.0, s.1 as f64 - 1.0));
        *self.aim.lock().unwrap() = None;
        if self.by_shell("Tap", &(at.0, at.1, button, count)).await? {
            return Ok(());
        }
        self.move_to(x, y).await?;
        for _ in 0..count {
            self.button(button, true).await?;
            self.button(button, false).await?;
        }
        self.flush().await
    }

    /// Ends a long drag under way: the button comes up where it is.
    pub fn cut(self: &Arc<Self>) {
        self.cuts.fetch_add(1, Ordering::SeqCst);
        let me = self.clone();
        tokio::spawn(async move { me.tell("Halt", &()).await });
    }

    pub async fn drag(&self, a: (f64, f64), b: (f64, f64)) -> Result<()> {
        self.stroke((0..=12).map(|i| i as f64 / 12.0).map(|k| (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)).collect()).await
    }

    /// With the button down all along the way, about `STEP_MS` from one place to the next if there are many.
    pub async fn stroke(&self, path: Vec<(f64, f64)>) -> Result<()> {
        let pause = if path.len() > 13 { STEP_MS } else { 4 };
        if self.by_shell("Drag", &(&path,)).await? {
            self.held.store(false, Ordering::Relaxed);
            return Ok(());
        }
        let cuts = self.cuts.load(Ordering::SeqCst);
        self.move_to(path[0].0, path[0].1).await?;
        self.button("left", true).await?;
        let mut went = Ok(());
        for p in &path[1..] {
            if self.cuts.load(Ordering::SeqCst) != cuts || went.is_err() {
                break;
            }
            went = self.move_to(p.0, p.1).await;
            tokio::time::sleep(Duration::from_millis(pause)).await;
        }
        // Whatever happened, it doesn't stay down.
        self.button("left", false).await?;
        went?;
        self.flush().await
    }

    /// The window `id` is the right one for what is typed next.
    pub fn check(&self, id: u64) {
        *self.checked.lock().unwrap() = (id, self.acts.load(Ordering::SeqCst));
    }

    /// Which window the keys that follow are for: all of a chord or of a few letters, as each of them counts as an act of ours.
    async fn keys_for(&self) {
        // Where the user goes meanwhile the shell knows first. After an act of ours it may be that which moved the front.
        let front = |k: &Known| k.all.iter().find(|w| w["focused"] == true).and_then(|w| w["id"].as_u64());
        let acts = self.acts.load(Ordering::SeqCst);
        let (sure, then) = *self.checked.lock().unwrap();
        // The one that was looked at, not one the user has gone to since.
        let id = if sure != 0 && then == acts { sure } else { self.known.lock().unwrap().as_ref().filter(|k| k.acts == acts).and_then(front).unwrap_or(0) };
        if self.meant.swap(id, Ordering::SeqCst) != id {
            self.tell("KeysFor", &(id,)).await;
        }
    }

    /// One key by itself, for whatever has the keyboard.
    pub async fn sym(&self, sym: u32, down: bool) -> Result<()> {
        if down {
            self.keys_for().await;
        }
        self.press(sym, down).await
    }

    async fn press(&self, sym: u32, down: bool) -> Result<()> {
        if down {
            self.hold.free().await;
        }
        if down && sym == ESCAPE {
            // Or the shell would take it for the user's, which means stop.
            self.expect(-1.0, -1.0).await;
        }
        if down {
            self.tapped.lock().unwrap().iter_mut().for_each(|t| t.2 = true);
        }
        *self.keyed.lock().unwrap() = Some(clock());
        self.send("NotifyKeyboardKeysym", &(sym, down)).await
    }

    pub fn lacking(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }

    /// Whether keys of ours went nowhere since this was last asked.
    pub async fn keys_lost(&self) -> bool {
        self.keys_there().await;
        self.lost.swap(false, Ordering::SeqCst)
    }

    /// Until our last key has got to its window. On a busy computer that takes a while, and until then it goes to whatever comes to the front.
    pub async fn keys_there(&self) {
        let Some(at) = self.keyed.lock().unwrap().take() else { return };
        // GNOME says when it last handled a key, ours too.
        while clock() - at < 1000 {
            let asked = self.ask_windows().await;
            let input = self.known.lock().unwrap().as_ref().map(|k| k.input);
            let input = match (asked, input) {
                (Ok(_), Some(t)) => t,
                _ => match self.idle().await { Some(t) => clock() - t.as_millis() as u64, None => return },
            };
            if input >= at {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    pub async fn key(&self, chord: &str) -> Result<()> {
        let k = crate::keys::parse(chord)?;
        let mods: Vec<u32> = [(1, 0xffe9), (2, 0xffe3), (4, 0xffeb), (8, 0xffe1)].iter().filter(|m| k.mods & m.0 != 0).map(|m| m.1).collect();
        self.keys_for().await;
        for m in &mods {
            self.press(*m, true).await?;
        }
        self.press(k.sym, true).await?;
        self.press(k.sym, false).await?;
        for m in mods.iter().rev() {
            self.press(*m, false).await?;
        }
        Ok(())
    }

    /// Whether the keyboard has all of `text` and it is short enough for it.
    pub fn by_keys(text: &str) -> bool {
        text.is_ascii() && text.len() < 200
    }

    /// Types `text`, or pastes it when it is long or has what the keyboard doesn't.
    ///
    /// Pasting returns once the app has asked for the text, but what the user had copied only goes back later, from the side: once `arrived` says that it is
    /// there, or `keep` after the key. An app may be busy for as long as it likes, and would otherwise paste the old content.
    pub async fn write(&self, text: &str, terminal: bool, keep: Duration) -> Result<()> {
        if Self::by_keys(text) {
            return self.type_text(text).await;
        }
        let c = self.clipboard().await.context("this app only takes keyboard characters, and the clipboard is not to be had")?;
        let path = self.session().await?.path.clone();
        let mut owed = c.owed.lock().await;
        // Whoever stops this in the middle must not take what the user had copied along: it stays owed until this paste owes it.
        let before = match &owed.1 {
            Some(p) => {
                // Its key is ahead of this one in the app, and has to get its own text.
                let _ = tokio::time::timeout(PASTE_WAIT, c.taken.subscribe().wait_for(|n| *n > p.since)).await;
                quiet(&c, owed.0).await;
                if still(&self.bus, &path, &c, &p.text).await { p.before.clone() } else { copied(&self.bus, &path, &c).await }
            }
            None => copied(&self.bus, &path, &c).await,
        };
        // Before anything is offered, so that nothing that ends this leaves the text there for good.
        let asked = *c.taken.borrow();
        owed.0 += 1;
        owed.1 = Some(Owed { before, text: text.as_bytes().to_vec(), since: asked });
        let (from, told) = tokio::sync::oneshot::channel();
        tokio::spawn(give_back(self.bus.clone(), path.clone(), c.clone(), owed.0, async move { told.await.unwrap_or(asked) }, keep));
        *c.held.lock().unwrap() = PLAIN.iter().map(|m| (m.to_string(), text.as_bytes().to_vec())).collect();
        offer(&self.bus, &path, &c).await?;
        // Whoever reads a clipboard as soon as it changes, GNOME itself for one, does that now.
        let mut taken = c.taken.subscribe();
        let _ = tokio::time::timeout(Duration::from_millis(40), taken.changed()).await;
        while tokio::time::timeout(Duration::from_millis(10), taken.changed()).await.is_ok_and(|r| r.is_ok()) {}
        let since = *taken.borrow_and_update();
        owed.1.iter_mut().for_each(|o| o.since = since);
        let _ = from.send(since);
        self.key(if terminal { "ctrl+shift+v" } else { "ctrl+v" }).await?;
        let asked = tokio::time::timeout(PASTE_WAIT, taken.wait_for(|n| *n > since)).await.is_ok();
        if !asked {
            bail!("the app has not asked for the text yet; it goes in if it still does, so look before pasting again");
        }
        // Some apps ask twice.
        tokio::time::sleep(Duration::from_millis(60)).await;
        Ok(())
    }

    /// What the user had copied goes back now, not when the last paste is seen or has had its time: something of ours may paste, or we are
    /// `ending`. An app that has yet to ask for the text still gets it, unless we are ending. Gives what tells of its being read.
    pub async fn put_back(&self, ending: bool) -> Option<watch::Receiver<u64>> {
        let c = self.clip.lock().await.clone()?;
        let path = self.session().await.ok()?.path.clone();
        let mut owed = c.owed.lock().await;
        let since = owed.1.as_ref()?.since;
        if ending {
            // It is given a moment to.
            let _ = tokio::time::timeout(Duration::from_secs(2), c.taken.subscribe().wait_for(|n| *n > since)).await;
        } else if *c.taken.borrow() <= since {
            return None;
        }
        quiet(&c, owed.0).await;
        let o = owed.1.as_ref()?;
        if !still(&self.bus, &path, &c, &o.text).await {
            owed.1 = None;
            return None;
        }
        *c.held.lock().unwrap() = kept(o.before.clone());
        let taken = c.taken.subscribe();
        offer(&self.bus, &path, &c).await.ok()?;
        owed.1 = None;
        Some(taken)
    }

    /// It is ours to serve only while we run, so GNOME, which keeps a copy of what is on the clipboard, is given the time to take it.
    pub async fn end_paste(&self) {
        let Some(mut taken) = self.put_back(true).await else { return };
        let _ = tokio::time::timeout(Duration::from_secs(1), taken.changed()).await;
        while tokio::time::timeout(Duration::from_millis(200), taken.changed()).await.is_ok_and(|r| r.is_ok()) {}
    }

    /// The last paste is seen to be where it was to go, so the old content can go back.
    pub async fn arrived(&self) {
        let Some(c) = self.clip.lock().await.clone() else { return };
        let no = c.owed.lock().await.0;
        c.arrived.send_replace(no);
    }

    async fn clipboard(&self) -> Result<Arc<Clip>> {
        // First, as a new session begins with a new clipboard.
        let session = self.session().await?.path.clone();
        let mut g = self.clip.lock().await;
        if let Some(c) = g.as_ref() {
            return Ok(c.clone());
        }
        let p = Proxy::new(&self.bus, RD, session, SESSION).await?;
        let mut owner = p.receive_signal("SelectionOwnerChanged").await?;
        let mut asked = p.receive_signal("SelectionTransfer").await?;
        p.call::<_, _, ()>("EnableClipboard", &(HashMap::<&str, V>::new(),)).await?;
        let c = Arc::new(Clip { held: Default::default(), taken: Default::default(), last: Default::default(), others: Default::default(), arrived: Default::default(), owed: Default::default() });
        // What is there now is told at once, if anything is.
        let first = tokio::time::timeout(Duration::from_millis(50), owner.next()).await.ok().flatten();
        first.into_iter().for_each(|m| owned(&c, &m));
        let me = c.clone();
        tokio::spawn(async move {
            while let Some(m) = owner.next().await {
                owned(&me, &m);
            }
        });
        let (me, p) = (c.clone(), p.to_owned());
        tokio::spawn(async move {
            while let Some(m) = asked.next().await {
                let Ok((kind, serial)) = m.body().deserialize::<(String, u32)>() else { continue };
                let data = me.held.lock().unwrap().iter().find(|h| h.0 == kind).map(|h| h.1.clone());
                let Ok(fd) = p.call::<_, _, zbus::OwnedFd>("SelectionWrite", &(serial,)).await else { continue };
                let ok = match (data, tokio::net::unix::pipe::Sender::from_owned_fd(fd.into())) {
                    (Some(d), Ok(mut f)) => matches!(tokio::time::timeout(Duration::from_secs(3), f.write_all(&d)).await, Ok(Ok(()))),
                    _ => false,
                };
                let _ = p.call::<_, _, ()>("SelectionWriteDone", &(serial, ok)).await;
                *me.last.lock().unwrap() = Some(Instant::now());
                me.taken.send_modify(|n| *n += 1);
            }
        });
        Ok(g.insert(c).clone())
    }

    async fn type_text(&self, text: &str) -> Result<()> {
        self.keys_for().await;
        for (i, c) in text.chars().enumerate() {
            let s = crate::keys::keysym(c);
            self.press(s, true).await?;
            self.press(s, false).await?;
            // Apps read keys in order but some drop them when hundreds land in one frame.
            if i % 24 == 23 {
                self.flush().await?;
                tokio::time::sleep(Duration::from_millis(4)).await;
            }
        }
        Ok(())
    }

    /// Turns the wheel at a place; with an extension too old for that, wherever the pointer is.
    pub async fn wheel(&self, (x, y): (f64, f64), steps: i32, horizontal: bool) -> Result<()> {
        if self.by_shell("Scroll", &(x, y, steps, horizontal)).await? {
            self.held.store(false, Ordering::Relaxed);
            return Ok(());
        }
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

    /// The windows as they are; asked for only after something we did, or where the extension doesn't tell of them by itself.
    pub async fn windows(&self) -> Result<Vec<Value>> {
        self.windows_in(Duration::from_millis(300)).await
    }

    /// The windows, once a busy desktop gets round to saying which there are.
    pub async fn windows_in(&self, wait: Duration) -> Result<Vec<Value>> {
        if let Some(k) = &*self.known.lock().unwrap() && k.acts == self.acts.load(Ordering::SeqCst) && k.at.elapsed() < HOLDS {
            return Ok(k.all.clone());
        }
        tokio::time::timeout(wait, self.ask_windows()).await?
    }

    /// Returns as soon as the windows are told of anew, or after `most`.
    pub async fn news(&self, most: Duration) {
        let _ = tokio::time::timeout(most, self.told.notified()).await;
    }

    /// How long the user has not touched keyboard and mouse. What we do with them counts too.
    pub async fn idle(&self) -> Option<Duration> {
        const IDLE: &str = "org.gnome.Mutter.IdleMonitor";
        let r = self.bus.call_method(Some(IDLE), "/org/gnome/Mutter/IdleMonitor/Core", Some(IDLE), "GetIdletime", &()).await.ok()?;
        r.body().deserialize::<u64>().ok().map(Duration::from_millis)
    }

    pub async fn focus_window(&self, id: u64) -> Result<bool> {
        let r = self.bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), "FocusWindow", &(id,)).await;
        self.acted();
        let r = r?;
        Ok(r.body().deserialize()?)
    }

    /// Opens an app as a click in the dock does. False when our extension isn't there to do it, or is an older one.
    pub async fn open_app(&self, id: &str, another: bool) -> bool {
        let r = self.bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), "OpenApp", &(id, another)).await;
        self.acted();
        r.is_ok_and(|m| m.body().deserialize().unwrap_or(false))
    }

    /// False when our extension isn't there to do it.
    pub async fn window_action(&self, id: u64, what: &str) -> Result<bool> {
        let r = self.bus.call_method(Some(SHELL), "/org/computerdive/Shell", Some(SHELL), "WindowAction", &(id, what)).await;
        self.acted();
        Ok(match r {
            Ok(m) => m.body().deserialize()?,
            Err(_) => false,
        })
    }

    /// Tells the extension the next pointer motion is ours, so it isn't taken for the user grabbing the mouse.
    async fn expect(&self, x: f64, y: f64) {
        self.tell("Expect", &(x, y)).await;
    }

    /// Tells the extension something without waiting for an answer.
    async fn tell<B: serde::ser::Serialize + zbus::DynamicType>(&self, method: &str, body: &B) {
        let m = zbus::message::Message::method_call("/org/computerdive/Shell", method)
            .destination(SHELL)
            .interface(SHELL)
            .with_flags(zbus::message::Flags::NO_REPLY_EXPECTED)
            .build(body);
        if let Ok(m) = m {
            let _ = self.bus.send(&m).await;
        }
    }

    /// The capture, begun if need be. One that won't begin is waited for once and then seen to at the side: every look would wait for it anew.
    pub async fn frames(self: &Arc<Self>) -> Result<Arc<Frames>> {
        if self.unseeing.load(Ordering::SeqCst) {
            bail!("the screen can't be captured just now");
        }
        if let Some(f) = self.frames_now() {
            self.needed();
            self.looked.notify_one();
            return Ok(f);
        }
        // At the side from the start, so that one that takes longer goes on and isn't begun anew.
        let me = self.clone();
        let mut begun = tokio::spawn(async move { me.capture().await });
        let (late, why) = match tokio::time::timeout(Duration::from_secs(3), &mut begun).await {
            Ok(Ok(Ok(f))) => return Ok(f),
            Ok(Ok(Err(e))) => (None, e),
            Ok(Err(e)) => (None, e.into()),
            Err(_) => (Some(begun), anyhow!("screen capture did not start")),
        };
        if !self.unseeing.swap(true, Ordering::SeqCst) {
            crate::trace(&format!("no screen capture: {why:#}"));
            let me = Arc::downgrade(self);
            tokio::spawn(async move {
                let mut up = match late { Some(b) => matches!(b.await, Ok(Ok(_))), None => false };
                while let Some(d) = me.upgrade() {
                    if up || d.capture().await.is_ok() {
                        crate::trace("the screen is captured again");
                        d.unseeing.store(false, Ordering::SeqCst);
                        return;
                    }
                    up = false;
                    drop(d);
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            });
        }
        Err(why)
    }

    async fn capture(&self) -> Result<Arc<Frames>> {
        let mut g = self.frames.lock().await;
        self.needed();
        // The capture ends by itself when the screen changes size.
        if g.open.as_ref().is_none_or(|f| !f.lives()) {
            g.open = None;
            let node = self.session().await?.node;
            let ready = match g.ready.take() {
                Some(mut f) => f.again(node).await.then_some(f),
                None => None,
            };
            g.open = Some(Arc::new(match ready { Some(f) => f, None => Frames::start(node).await? }));
        }
        self.looked.notify_one();
        g.open.clone().ok_or_else(|| anyhow!("no screen capture"))
    }

    /// The frames if they are already coming in; never waits for them.
    pub fn frames_now(&self) -> Option<Arc<Frames>> {
        self.frames.try_lock().ok()?.open.clone().filter(|f| f.lives())
    }

    /// The screen is wanted, now and for a while.
    pub fn needed(&self) {
        *self.used.lock().unwrap() = Some(Instant::now());
    }

    /// How long nobody has needed to see the screen.
    pub fn unneeded(&self) -> Duration {
        self.used.lock().unwrap().map_or(Duration::MAX, |t| t.elapsed())
    }

    /// Ends the capture, unless a reflex program is using it: copying every frame costs a good part of a core while a film plays.
    /// What took the time to start stays at the ready.
    pub async fn rest(&self) {
        let mut g = self.frames.lock().await;
        match g.open.take().map(Arc::try_unwrap) {
            Some(Ok(mut f)) => g.ready = f.shut().await.then_some(f),
            Some(Err(f)) => g.open = Some(f),
            None => {}
        }
    }
}

/// The capture of the screen: going on, or at the ready.
#[derive(Default)]
struct Eyes {
    open: Option<Arc<Frames>>,
    ready: Option<Frames>,
}

/// Says what we have for the clipboard now.
async fn offer(bus: &Connection, session: &OwnedObjectPath, c: &Clip) -> Result<()> {
    let kinds: Vec<String> = c.held.lock().unwrap().iter().map(|h| h.0.clone()).collect();
    let opts: HashMap<&str, V> = HashMap::from([("mime-types", V::from(kinds))]);
    bus.call_method(Some(RD), session, Some(SESSION), "SetSelection", &(opts,)).await?;
    Ok(())
}

fn owned(c: &Clip, m: &zbus::Message) {
    let Ok((mut o,)) = m.body().deserialize::<(HashMap<String, OwnedValue>,)>() else { return };
    let ours = o.get("session-is-owner").and_then(|v| bool::try_from(v).ok()).unwrap_or(false);
    let Some((kinds,)) = o.remove("mime-types").and_then(|v| <(Vec<String>,)>::try_from(v).ok()) else { return };
    let mut others = c.others.lock().unwrap();
    others.1 = ours;
    if !ours {
        others.0 = kinds;
    }
}

async fn read(bus: &Connection, session: &OwnedObjectPath, kind: &str) -> Option<Vec<u8>> {
    let mut asked = 0;
    let m = loop {
        match bus.call_method(Some(RD), session, Some(SESSION), "SelectionRead", &(kind,)).await {
            Ok(m) => break m,
            // Mutter reads one at a time, and may not yet have seen the end of the last.
            Err(e) if asked < 50 && e.to_string().contains("in parallel") => tokio::time::sleep(Duration::from_millis(2)).await,
            Err(_) => return None,
        }
        asked += 1;
    };
    let fd = m.body().deserialize::<zbus::OwnedFd>().ok()?;
    let f = tokio::net::unix::pipe::Receiver::from_owned_fd(fd.into()).ok()?;
    let mut v = vec![];
    tokio::time::timeout(Duration::from_millis(700), f.take(64 << 20).read_to_end(&mut v)).await.ok()?.ok()?;
    Some(v)
}

/// What is on the user's clipboard, in every kind it is there in, to be put back. Our own can't be read, but it is what we last offered.
async fn copied(bus: &Connection, session: &OwnedObjectPath, c: &Clip) -> Kinds {
    let (mut kinds, ours) = c.others.lock().unwrap().clone();
    if ours {
        return c.held.lock().unwrap().clone();
    }
    // Not the names by which X11 asks about a clipboard rather than for what is on it.
    kinds.retain(|k| !["TARGETS", "TIMESTAMP", "MULTIPLE", "SAVE_TARGETS", "DELETE"].contains(&k.as_str()));
    if kinds.is_empty() {
        kinds = [PLAIN[0], "text/html", "image/png", "text/uri-list", "x-special/gnome-copied-files"].map(String::from).into();
    }
    kinds.truncate(24);
    let mut out: Kinds = vec![];
    // An app that hangs is not waited for with each of them.
    let end = tokio::time::Instant::now() + Duration::from_secs(2);
    for k in kinds {
        match tokio::time::timeout_at(end, read(bus, session, &k)).await {
            Ok(v) => out.extend(v.filter(|v| !v.is_empty()).map(|v| (k, v))),
            Err(_) => break,
        }
    }
    if let Some(v) = out.iter().find(|h| h.0 == PLAIN[0]).map(|h| h.1.clone()) {
        for k in &PLAIN[1..] {
            if !out.iter().any(|h| h.0 == *k) {
                out.push((k.to_string(), v.clone()));
            }
        }
    }
    out
}

/// Whether our text is still what is there: not if the user, or a program of theirs, has copied something since.
async fn still(bus: &Connection, session: &OwnedObjectPath, c: &Clip, text: &[u8]) -> bool {
    let ours = c.others.lock().unwrap().1;
    // A clipboard history may take over what it reads, and it is still the same text.
    ours || read(bus, session, PLAIN[0]).await.is_some_and(|v| v == text)
}

/// `since`: once the key is about to be pressed, how much had been taken by then.
async fn give_back(bus: Connection, session: OwnedObjectPath, c: Arc<Clip>, no: u64, since: impl Future<Output = u64>, keep: Duration) {
    let since = since.await;
    let (mut taken, mut arrived, at) = (c.taken.subscribe(), c.arrived.subscribe(), tokio::time::Instant::now());
    let long = async {
        let _ = taken.wait_for(|n| *n > since).await;
        tokio::time::sleep_until(at + keep).await;
    };
    tokio::select! {
        _ = arrived.wait_for(|n| *n >= no) => {}
        _ = long => {}
        _ = tokio::time::sleep(NEVER) => {}
    }
    let mut owed = c.owed.lock().await;
    if owed.0 != no {
        return;
    }
    let Some(o) = owed.1.take() else { return };
    if !still(&bus, &session, &c, &o.text).await {
        return;
    }
    *c.held.lock().unwrap() = kept(o.before);
    if let Err(e) = offer(&bus, &session, &c).await {
        crate::trace(&format!("what was on the clipboard could not be put back: {e:#}"));
    }
}

/// With nothing on offer GNOME would bring back what it last saw, which is our text: an empty one is as good as nothing.
fn kept(before: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    if before.is_empty() { vec![(PLAIN[0].into(), vec![])] } else { before }
}

/// Unless the text of paste `no` is seen to have arrived, waits until nothing has asked for it for a while: what did may have been a
/// clipboard history that was slow about it, as on a busy computer, with the app still to come.
async fn quiet(c: &Clip, no: u64) {
    let (mut taken, end) = (c.taken.subscribe(), Instant::now() + Duration::from_secs(3));
    while *c.arrived.borrow() < no && Instant::now() < end {
        let left = c.last.lock().unwrap().map_or(Duration::ZERO, |t| Duration::from_millis(500).saturating_sub(t.elapsed()));
        if left.is_zero() {
            break;
        }
        let _ = tokio::time::timeout(left, taken.changed()).await;
    }
}

/// Newest screen frame in shared memory, written by `eyes/dive_eyes.py`.
pub struct Frames {
    map: memmap2::MmapRaw,
    /// The number of the newest frame; 0 while it is at rest.
    pub seq: watch::Receiver<u64>,
    say: tokio::process::ChildStdin,
    _child: tokio::process::Child,
}

const HEAD: usize = 64;

impl Frames {
    async fn start(node: u32) -> Result<Frames> {
        let path = crate::paths::runtime().join(format!("frames-{}", std::process::id()));
        let script = crate::paths::repo().join("eyes/dive_eyes.py");
        let mut child = tokio::process::Command::new("/usr/bin/python3")
            .arg(&script)
            .arg(node.to_string())
            .arg(&path)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let (mut lines, say) = (BufReader::new(child.stdout.take().unwrap()).lines(), child.stdin.take().unwrap());
        let first = tokio::time::timeout(Duration::from_secs(8), lines.next_line()).await.context("screen capture did not start")??;
        let Some(first) = first else {
            let how = child.wait().await.map_or_else(|e| e.to_string(), |s| s.to_string());
            bail!("screen capture failed: eyes/dive_eyes.py ended ({how}) before the first frame")
        };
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
        Ok(Frames { map, seq, say, _child: child })
    }

    fn lives(&self) -> bool {
        self.seq.has_changed().is_ok()
    }

    /// Ends the capture; false if it can't be begun again.
    async fn shut(&mut self) -> bool {
        self.lives() && self.say.write_all(b"off\n").await.is_ok() && self.comes(Duration::from_secs(1), |n| n == 0).await
    }

    /// Begins it again, and returns once there is a frame.
    async fn again(&mut self, node: u32) -> bool {
        self.lives() && self.say.write_all(format!("on {node}\n").as_bytes()).await.is_ok() && self.comes(Duration::from_secs(3), |n| n > 0).await
    }

    async fn comes(&mut self, within: Duration, what: impl Fn(u64) -> bool) -> bool {
        matches!(tokio::time::timeout(within, self.seq.wait_for(|n| what(*n))).await, Ok(Ok(_)))
    }

    /// The number of the newest frame.
    pub fn newest(&self) -> u64 {
        // SAFETY: the header is there as long as the map is.
        unsafe { (self.map.as_ptr() as *const AtomicU64).as_ref().unwrap().load(Ordering::Acquire) }
    }

    /// Goes through the newest frame row by row without a copy of all of it: `add` gets what there is so far, which row it is, and its bytes. Gives back the
    /// frame's number with it, and when it was drawn.
    pub fn each_row<T>(&self, new: impl Fn() -> T, mut add: impl FnMut(&mut T, usize, &[u8])) -> (T, u64, Instant) {
        let mut row = vec![];
        loop {
            // SAFETY: as in `rows`.
            unsafe {
                let p = self.map.as_ptr();
                let rd = |i: usize| (p as *const AtomicU64).add(i).as_ref().unwrap().load(Ordering::Acquire);
                let (seq, w, h) = (rd(0), rd(1) as usize, rd(2) as usize);
                let slot = (seq % 3) as usize;
                let (from, drawn) = (HEAD + slot * w * h * 4, rd(4 + slot));
                row.resize(w * 4, 0u8);
                let mut all = new();
                for y in 0..h {
                    std::ptr::copy_nonoverlapping(p.add(from + y * w * 4), row.as_mut_ptr(), w * 4);
                    add(&mut all, y, &row);
                }
                if rd(0) < seq + 2 {
                    let ago = Duration::from_micros(crate::reflex::now_us().saturating_sub(drawn));
                    return (all, seq, Instant::now() - ago);
                }
            }
        }
    }

    /// Copies the newest frame out. Returns (width, height, capture time in µs since boot, BGRx bytes).
    pub fn latest(&self, out: &mut Vec<u8>) -> (usize, usize, u64) {
        self.rows(1, out)
    }

    /// The same with only every so many-th row of it.
    pub fn rows(&self, every: usize, out: &mut Vec<u8>) -> (usize, usize, u64) {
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
                let (row, rows) = if every == 1 { (n, 1) } else { (w * 4, h.div_ceil(every)) };
                out.reserve(row * rows);
                for i in 0..rows {
                    std::ptr::copy_nonoverlapping(p.add(HEAD + slot * n + i * every * row), out.as_mut_ptr().add(i * row), row);
                }
                out.set_len(row * rows);
                if rd(0) < seq + 2 {
                    return (w, h, ts);
                }
            }
        }
    }
}
