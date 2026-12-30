//! Windows and system settings: done through GNOME's own services, so nothing has to be found and clicked.
use crate::{desk::Desk, matching};
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zbus::Variant as V;

/// Has systemd give a part of ours the processor before other programs get it: what is said while the computer is busy would come late or
/// in pieces. Without systemd it runs like any other.
pub fn first(pid: Option<u32>) {
    let Some(pid) = pid else { return };
    tokio::spawn(async move {
        let bus = zbus::Connection::session().await?;
        let is: Vec<(&str, V)> = vec![("PIDs", V::from(vec![pid])), ("CPUWeight", V::from(1000u64)), ("Description", V::from("Computer Dive, hearing and speaking"))];
        let none: Vec<(&str, Vec<(&str, V)>)> = vec![];
        let (to, at) = ("org.freedesktop.systemd1", "/org/freedesktop/systemd1");
        bus.call_method(Some(to), at, Some("org.freedesktop.systemd1.Manager"), "StartTransientUnit", &(format!("computer-dive-{pid}.scope"), "replace", is, none)).await?;
        anyhow::Ok(())
    });
}

/// Has a thread (0: this one) get the processor within a fraction of a millisecond when it has something to do, however busy the computer is. It asks for
/// short turns, which come sooner; it gets no more of the processor for it. What this thread starts later doesn't inherit it. Older kernels ignore it.
pub fn swift(thread: u32, on: bool) {
    #[repr(C)]
    struct Attr { size: u32, policy: u32, flags: u64, nice: i32, priority: u32, runtime: u64, rest: [u64; 2], clamps: [u32; 2] }
    const RESET_ON_FORK: u64 = 1;
    // SAFETY: plain calls; `a` is ours and lives through them.
    unsafe {
        // Not one that has been given a priority of its own.
        if libc::sched_getscheduler(thread as i32) & !0x4000_0000 != libc::SCHED_OTHER {
            return;
        }
        let nice = libc::getpriority(libc::PRIO_PROCESS, thread);
        let a = Attr { size: size_of::<Attr>() as u32, policy: 0, flags: RESET_ON_FORK, nice, priority: 0, runtime: if on { 100_000 } else { 0 }, rest: [0; 2], clamps: [0; 2] };
        libc::syscall(libc::SYS_sched_setattr, thread, &a, 0);
    }
}

/// The same for what stands between us and the apps: GNOME and the bus our messages go by.
pub async fn swift_way(bus: &zbus::Connection, on: bool) {
    const BUS: &str = "org.freedesktop.DBus";
    for name in ["org.gnome.Shell", BUS] {
        if let Ok(m) = bus.call_method(Some(BUS), "/org/freedesktop/DBus", Some(BUS), "GetConnectionUnixProcessID", &(name,)).await
            && let Ok(pid) = m.body().deserialize::<u32>()
        {
            swift(pid, on);
        }
    }
}

/// Runs a system tool. `DIVE_DRY=1` only says what would run, so tests never touch the real Wi-Fi or Bluetooth.
async fn tool(args: &[&str]) -> Result<String> {
    if std::env::var_os("DIVE_DRY").is_some() {
        return Ok(format!("[dry] {}", args.join(" ")));
    }
    let run = tokio::process::Command::new(args[0]).args(&args[1..]).stdin(std::process::Stdio::null()).kill_on_drop(true).output();
    let out = tokio::time::timeout(Duration::from_secs(20), run).await.map_err(|_| anyhow!("{} took too long", args[0]))??;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || text.contains("Failed to") {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        bail!("{}", if e.is_empty() { text } else { e });
    }
    Ok(text)
}

fn best<T>(name: &str, all: Vec<(String, T)>) -> Option<(String, T)> {
    all.into_iter().map(|x| (matching::score(&matching::norm(name), &x.0, ""), x)).filter(|x| x.0 >= 50.0).max_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// Seconds, from '95', '1:35', '1:02:03' or '95s'.
fn clock(t: &str) -> Option<f64> {
    t.trim().trim_end_matches('s').split(':').try_fold(0.0, |all, part| part.parse::<f64>().ok().map(|p| all * 60.0 + p))
}

/// What a player is asked is answered in this time, or it has stopped answering.
async fn soon<T, E: Into<anyhow::Error>>(f: impl Future<Output = std::result::Result<T, E>>) -> Result<T> {
    tokio::time::timeout(Duration::from_millis(1000), f).await.map_err(|_| anyhow!("the player does not answer"))?.map_err(Into::into)
}

/// The level each player had when it was muted, to go back to.
static MUTED: Mutex<Option<HashMap<String, f64>>> = Mutex::new(None);

/// What unmuting goes back to: what was remembered, else what it is at, else all the way.
fn unmuted(was: Option<f64>, now: f64) -> f64 {
    was.filter(|v| *v > 0.0).unwrap_or(if now > 0.0 { now } else { 1.0 })
}

/// Whether anything on this computer says it is playing.
pub async fn playing(bus: &zbus::Connection) -> bool {
    let Ok(names) = soon(async { zbus::fdo::DBusProxy::new(bus).await?.list_names().await.map_err(zbus::Error::from) }).await else { return false };
    futures_util::future::join_all(names.iter().filter(|n| n.starts_with("org.mpris.MediaPlayer2.")).map(|n| async move {
        let p: zbus::Proxy = zbus::proxy::Builder::new(bus).destination(n.to_string()).path("/org/mpris/MediaPlayer2").interface("org.mpris.MediaPlayer2.Player").cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()?;
        soon(p.get_property::<String>("PlaybackStatus")).await.ok().filter(|s| s == "Playing")
    }))
    .await
    .iter()
    .any(Option::is_some)
}

/// Works whatever plays on this computer through the controls (MPRIS) that players and browsers give the desktop.
pub async fn media(bus: &zbus::Connection, op: &str, to: &str) -> Result<String> {
    const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
    const AT: &str = "/org/mpris/MediaPlayer2";
    let names = soon(async { zbus::fdo::DBusProxy::new(bus).await?.list_names().await.map_err(zbus::Error::from) }).await?;
    // All at once, so that one that hangs holds up none of the others. Its properties are asked for each time: a kept
    // Position would be that of the first look, since players don't say when it moves.
    let all = futures_util::future::join_all(names.iter().filter(|n| n.starts_with("org.mpris.MediaPlayer2.")).map(|n| async move {
        let p: zbus::Proxy = zbus::proxy::Builder::new(bus).destination(n.to_string()).path(AT).interface(PLAYER).cache_properties(zbus::proxy::CacheProperties::No).build().await?;
        let state = soon(p.get_property::<String>("PlaybackStatus")).await;
        anyhow::Ok((state, p))
    }))
    .await;
    let mut silent = false;
    let mut all: Vec<_> = all
        .into_iter()
        .filter_map(Result::ok)
        .filter_map(|(state, p)| {
            silent |= state.as_ref().is_err_and(|e| e.to_string().ends_with("does not answer"));
            let state = state.ok()?;
            Some((["Playing", "Paused"].iter().position(|s| *s == state).unwrap_or(2), p))
        })
        .collect();
    all.sort_by_key(|p| p.0);
    let Some((_, p)) = all.into_iter().next() else {
        if silent {
            bail!("what plays does not answer, so it can't be worked from outside; use its own buttons");
        }
        bail!("nothing that plays can be controlled yet: a page only says so once its video has started; click its play button");
    };
    let meta = soon(p.get_property::<HashMap<String, zbus::OwnedVariant>>("Metadata")).await.unwrap_or_default();
    let title = meta.get("xesam:title").and_then(|v| v.downcast_ref::<String>().ok()).unwrap_or_default();
    let long = meta.get("mpris:length").and_then(|v| v.downcast_ref::<i64>().ok().or_else(|| v.downcast_ref::<u64>().ok().map(|n| n as i64))).unwrap_or(0) as f64 / 1e6;
    let at = async || soon(p.get_property::<i64>("Position")).await.unwrap_or(0) as f64 / 1e6;
    let state = async || soon(p.get_property::<String>("PlaybackStatus")).await.unwrap_or_default();
    let (was, from) = (state().await, at().await);
    let want = match op {
        "play" | "resume" => { soon(p.call_method("Play", &())).await?; Some("Playing") }
        "pause" | "stop" => { soon(p.call_method("Pause", &())).await?; Some("Paused") }
        "toggle" => { soon(p.call_method("PlayPause", &())).await?; Some(if was == "Playing" { "Paused" } else { "Playing" }) }
        "next" | "previous" => {
            if !soon(p.get_property::<bool>(if op == "next" { "CanGoNext" } else { "CanGoPrevious" })).await.unwrap_or(false) {
                bail!("\"{title}\" has no {op} one to go to here");
            }
            soon(p.call_method(if op == "next" { "Next" } else { "Previous" }, &())).await?;
            None
        }
        "seek" => {
            let to = to.trim();
            let goal = if let Some(n) = to.strip_suffix('%').and_then(|n| n.trim().parse::<f64>().ok()) {
                if long <= 0.0 { bail!("it isn't known how long \"{title}\" is; give a time") }
                long * n / 100.0
            } else if let Some(n) = to.strip_prefix('+').and_then(clock) {
                from + n
            } else if let Some(n) = to.strip_prefix('-').and_then(clock) {
                from - n
            } else {
                clock(to).ok_or_else(|| anyhow!("seek takes '1:20', '+10', '-10' or '50%', not \"{to}\""))?
            }.max(0.0);
            soon(p.call_method("Seek", &(((goal - from) * 1e6) as i64))).await?;
            let end = Instant::now() + Duration::from_millis(900);
            while (at().await - goal).abs() > 3.0 {
                if Instant::now() > end { bail!("\"{title}\" stayed at {from:.0}s; it can't be moved this way, so use its own slider or keys") }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            None
        }
        "volume" | "mute" | "unmute" => {
            let player = p.destination().to_string();
            let now = soon(p.get_property::<f64>("Volume")).await.unwrap_or(0.0);
            let v = match op {
                "mute" => {
                    if now > 0.0 {
                        MUTED.lock().unwrap().get_or_insert_default().insert(player, now);
                    }
                    0.0
                }
                "unmute" => unmuted(MUTED.lock().unwrap().get_or_insert_default().remove(&player), now),
                _ => to.trim().trim_end_matches('%').parse::<f64>().map_err(|_| anyhow!("volume takes 0 to 100"))? / 100.0,
            };
            soon(p.set_property("Volume", v.clamp(0.0, 1.0))).await.map_err(|_| anyhow!("\"{title}\" doesn't let its volume be set from outside; system('volume', …) sets the computer's"))?;
            None
        }
        "rate" => {
            let v = to.trim().trim_end_matches('x').parse::<f64>().map_err(|_| anyhow!("rate takes a number such as 1.5"))?;
            soon(p.set_property("Rate", v)).await.map_err(|_| anyhow!("\"{title}\" doesn't let its speed be set from outside; use its own menu"))?;
            if soon(p.get_property::<f64>("Rate")).await.is_ok_and(|r| (r - v).abs() > 0.01) { bail!("the speed of \"{title}\" can't be set from outside; use its own menu") }
            None
        }
        _ => bail!("media has play, pause, toggle, next, previous, seek, volume, mute, unmute and rate here, not \"{op}\""),
    };
    if let Some(w) = want {
        let end = Instant::now() + Duration::from_millis(1200);
        // One that has stopped is as good as paused.
        while { let is = state().await; is != w && !(w == "Paused" && is == "Stopped") } {
            if Instant::now() > end { bail!("\"{title}\" is still {}", state().await.to_lowercase()) }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    Ok(format!("{op}: \"{title}\" at {:.0}s{}, {}", at().await, if long > 0.0 { format!(" of {long:.0}s") } else { String::new() }, state().await.to_lowercase()))
}

const PANELS: &[(&str, &[&str])] = &[
    ("wifi", &["wifi", "wi fi", "wireless", "internet"]),
    ("bluetooth", &["bluetooth"]),
    ("network", &["network", "vpn", "ethernet"]),
    ("sound", &["sound", "audio", "volume", "microphone"]),
    ("display", &["display", "displays", "screen", "monitor", "resolution"]),
    ("background", &["background", "wallpaper", "appearance", "theme"]),
    ("power", &["power", "battery"]),
    ("notifications", &["notifications", "notification"]),
    ("keyboard", &["keyboard", "shortcuts"]),
    ("mouse", &["mouse", "touchpad", "mouse and touchpad"]),
    ("applications", &["applications", "apps", "default apps"]),
    ("privacy", &["privacy", "security"]),
    ("online-accounts", &["online accounts", "accounts"]),
    ("printers", &["printers", "printer"]),
    ("system", &["system", "about", "users", "date and time", "language"]),
    ("universal-access", &["accessibility", "universal access"]),
    ("multitasking", &["multitasking", "workspaces"]),
    ("sharing", &["sharing"]),
    ("search", &["search"]),
];

pub fn panel(name: &str) -> Option<&'static str> {
    let n = matching::norm(name);
    let n = n.trim_end_matches(" settings").trim_end_matches(" section");
    PANELS.iter().find(|p| p.0 == n || p.1.contains(&n)).map(|p| p.0)
}

/// `what` is the setting, `to` its new value; an empty `to` reports how it is now.
pub async fn set(desk: Option<&Desk>, what: &str, to: &str) -> Result<String> {
    let to = to.trim();
    let on = match to.to_lowercase().as_str() {
        "on" | "true" | "enable" | "enabled" => Some(true),
        "off" | "false" | "disable" | "disabled" => Some(false),
        _ => None,
    };
    let onoff = |b: bool| if b { "on" } else { "off" };
    let flag = |b: bool| if b { "true" } else { "false" };
    let need = || on.ok_or_else(|| anyhow!("{what} can be on or off"));
    Ok(match what {
        "settings" => {
            let p = if to.is_empty() { None } else { Some(panel(to).ok_or_else(|| anyhow!("no settings page called \"{to}\""))?) };
            let args: Vec<&str> = ["gnome-control-center"].into_iter().chain(p).collect();
            if std::env::var_os("DIVE_DRY").is_none() {
                std::process::Command::new(args[0]).args(&args[1..]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()?;
            }
            format!("opened {} settings", p.unwrap_or("system"))
        }
        "wifi" => match on {
            Some(b) => tool(&["nmcli", "radio", "wifi", onoff(b)]).await.map(|r| format!("Wi-Fi is {}{r}", onoff(b)))?,
            None if to.is_empty() => {
                let l = tool(&["nmcli", "-t", "-f", "IN-USE,SIGNAL,SSID", "device", "wifi", "list"]).await?;
                format!("networks (* = connected, signal, name):\n{l}")
            }
            None => {
                let l = tool(&["nmcli", "-t", "-f", "SSID", "device", "wifi", "list"]).await?;
                let (name, _) = best(to, l.lines().map(|x| (x.replace("\\:", ":"), ())).filter(|x| !x.0.is_empty()).collect()).ok_or_else(|| anyhow!("no network like \"{to}\" in range"))?;
                tool(&["nmcli", "device", "wifi", "connect", &name]).await?;
                format!("connected to {name}")
            }
        },
        "bluetooth" => {
            let power = async |b: bool| {
                if b {
                    let _ = tool(&["rfkill", "unblock", "bluetooth"]).await;
                }
                tool(&["bluetoothctl", "power", onoff(b)]).await
            };
            match on {
                Some(b) => power(b).await.map(|_| format!("Bluetooth is {}", onoff(b)))?,
                None if to.is_empty() => format!("known devices:\n{}\nconnected:\n{}", tool(&["bluetoothctl", "devices"]).await?, tool(&["bluetoothctl", "devices", "Connected"]).await?),
                None => {
                    let (off, name) = to.strip_prefix("disconnect ").map_or((false, to), |n| (true, n));
                    power(true).await?;
                    let l = tool(&["bluetoothctl", "devices"]).await?;
                    // "Device AA:BB:CC:DD:EE:FF My headphones"
                    let all = l.lines().filter_map(|x| x.strip_prefix("Device ")?.split_once(' ')).map(|(mac, n)| (n.to_string(), mac.to_string())).collect();
                    let (n, mac) = best(name, all).ok_or_else(|| anyhow!("no paired device like \"{name}\"; pair it in Bluetooth settings"))?;
                    tool(&["bluetoothctl", if off { "disconnect" } else { "connect" }, &mac]).await?;
                    format!("{} {n}", if off { "disconnected" } else { "connected to" })
                }
            }
        }
        "volume" | "brightness" => {
            // GNOME's own media keys, so its on-screen level shows too.
            let (up, down, mute) = if what == "volume" { (0x1008_ff13, 0x1008_ff11, 0x1008_ff12) } else { (0x1008_ff02, 0x1008_ff03, 0) };
            let number = to.trim_end_matches(['%', ' ']).parse::<u32>().ok().map(|n| n.min(100));
            match (to, number) {
                (_, Some(n)) if what == "volume" => {
                    tool(&["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{n}%")]).await?;
                    format!("volume {n}%")
                }
                (_, Some(n)) => {
                    let dir = std::fs::read_dir("/sys/class/backlight")?.flatten().next().ok_or_else(|| anyhow!("this screen has no brightness control"))?;
                    let max: u32 = std::fs::read_to_string(dir.path().join("max_brightness"))?.trim().parse()?;
                    let v = (max * n.max(2) / 100).to_string();
                    let name = dir.file_name().to_string_lossy().into_owned();
                    tool(&["busctl", "call", "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session", "SetBrightness", "ssu", "backlight", &name, &v]).await?;
                    format!("brightness {n}%")
                }
                ("up" | "down" | "mute" | "unmute" | "on" | "off", _) => {
                    let d = desk.ok_or_else(|| anyhow!("no desktop control here"))?;
                    let (k, n) = match to {
                        "up" => (up, 3),
                        "down" => (down, 3),
                        _ if mute != 0 => (mute, 1),
                        _ => bail!("brightness goes up, down or to a percentage"),
                    };
                    for _ in 0..n {
                        d.sym(k, true).await?;
                        d.sym(k, false).await?;
                    }
                    format!("{what} {to}")
                }
                _ => bail!("{what} goes up, down or to a percentage"),
            }
        }
        "dark_mode" => {
            let b = need()?;
            tool(&["gsettings", "set", "org.gnome.desktop.interface", "color-scheme", if b { "prefer-dark" } else { "default" }]).await?;
            format!("dark mode {}", onoff(b))
        }
        "do_not_disturb" => {
            let b = need()?;
            tool(&["gsettings", "set", "org.gnome.desktop.notifications", "show-banners", flag(!b)]).await?;
            format!("do not disturb {}", onoff(b))
        }
        "night_light" => {
            let b = need()?;
            tool(&["gsettings", "set", "org.gnome.settings-daemon.plugins.color", "night-light-enabled", flag(b)]).await?;
            format!("night light {}", onoff(b))
        }
        "airplane_mode" => {
            let b = need()?;
            tool(&["rfkill", if b { "block" } else { "unblock" }, "all"]).await?;
            format!("airplane mode {}", onoff(b))
        }
        "lock" => {
            tool(&["loginctl", "lock-session"]).await?;
            "locked".into()
        }
        _ => bail!("no setting called \"{what}\""),
    })
}

/// Places the window called `on` (app or title; empty = the one in use). `also`: what apps call themselves.
pub async fn window(d: &Desk, op: &str, on: &str, front: u64, also: &[(u32, String)]) -> Result<String> {
    // Which there are may take a busy desktop a while, and "there is no such window" would be untrue.
    let all = match d.windows_in(Duration::from_secs(3)).await {
        Ok(all) => all,
        Err(e) if e.is::<tokio::time::error::Elapsed>() => bail!("the desktop is too busy to say which windows there are, so nothing was done"),
        Err(_) => vec![],
    };
    let label = |w: &Value| format!("{} {}", w["app"].as_str().unwrap_or_default(), w["title"].as_str().unwrap_or_default());
    let w = if on.is_empty() {
        all.iter().find(|w| if front > 0 { w["id"] == front } else { w["focused"] == true })
    } else {
        let s = |w: &Value| matching::window(w, on, also);
        let best = all.iter().map(s).fold(0.0, f32::max);
        // Closing takes a surer name.
        let least = if op == "close" { 60.0 } else { 50.0 };
        // Of an app's several windows, the front one.
        let near: Vec<&Value> = all.iter().filter(|w| s(w) >= least && s(w) > best - 8.0).collect();
        let hit = near.iter().copied().max_by_key(|w| w["z"].as_i64());
        if near.iter().any(|w| Some(&w["app"]) != hit.map(|h| &h["app"])) {
            bail!("\"{on}\" could be any of these: {}; name the app", near.iter().map(|w| label(w)).collect::<Vec<_>>().join(" | "));
        }
        Some(hit.ok_or_else(|| anyhow!("no window like \"{on}\"; open: {}", all.iter().map(label).collect::<Vec<_>>().join(" | ")))?)
    };
    // One that is made but not drawn yet gets its place only then: what it was told before that is lost, and its first place would pass for the new one.
    let mut w = w.cloned();
    let end = Instant::now() + Duration::from_secs(3);
    while w.as_ref().is_some_and(|w| w["coming"] == true) && op != "close" && Instant::now() < end {
        d.news(Duration::from_millis(20)).await;
        let now = d.windows().await.unwrap_or_default();
        w = now.into_iter().find(|n| w.as_ref().is_some_and(|w| w["id"] == n["id"])).or(w);
    }
    let w = w.as_ref();
    let id = w.and_then(|w| w["id"].as_u64()).unwrap_or(0);
    if !d.window_action(id, op).await? {
        // Without our extension GNOME's shortcuts still cover the common ones, for the window in use.
        let key = match op {
            "minimize" => "super+h",
            "maximize" => "super+Up",
            "restore" => "super+Down",
            "left" => "super+Left",
            "right" => "super+Right",
            "close" => "alt+F4",
            _ => bail!("\"{op}\" needs the Computer Dive GNOME extension"),
        };
        if !on.is_empty() && w.is_none_or(|w| w["focused"] != true) {
            bail!("only the window in use can be moved without the Computer Dive GNOME extension");
        }
        d.key(key).await?;
    }
    match w {
        Some(w) => took(d, op, w).await,
        None => Ok(format!("{op} the window in use")),
    }
}

/// What came of it. GNOME says yes before a window has moved, and some windows won't.
async fn took(d: &Desk, op: &str, was: &Value) -> Result<String> {
    let title: String = was["title"].as_str().unwrap_or_default().chars().take(50).collect();
    let which = format!("{} (\"{title}\")", was["app"].as_str().unwrap_or("the window"));
    let shape = |w: &Value| ["x", "y", "w", "h", "workspace", "minimized"].map(|k| w[k].clone());
    // A new window is not taken to the front before it is drawn, which takes a busy computer a while.
    let end = Instant::now() + Duration::from_millis(if matches!(op, "close" | "raise") { 3000 } else { 800 });
    while Instant::now() < end {
        // Without our extension there is nothing to go by.
        let Ok(all) = d.windows().await else { return Ok(format!("{op} {which}; whether it did can't be told here")) };
        let done = match (op, all.iter().find(|w| w["id"] == was["id"])) {
            ("close", now) => now.is_none(),
            (_, None) => bail!("{which} is gone"),
            // Another one gets the keyboard a moment later.
            ("minimize", Some(w)) => w["minimized"] == true && (w["focused"] != true || end - Instant::now() < Duration::from_millis(600)),
            ("raise", Some(w)) => w["focused"] == true,
            (_, Some(w)) => shape(w) != shape(was),
        };
        if done {
            return Ok(format!("{op} {which}"));
        }
        d.news(Duration::from_millis(20)).await;
    }
    match op {
        "close" => bail!("{which} is still open; it may be asking about something"),
        "minimize" | "raise" => bail!("{op} did nothing to {which}"),
        _ => Ok(format!("{op} changed nothing about {which}: it was so already, or it can't be")),
    }
}

/// An extra that is switched on in this desktop: its id, its name, what it says it does, and where its settings are.
struct Extra {
    id: String,
    name: String,
    does: String,
    schema: String,
    at: std::path::PathBuf,
}

async fn said(cmd: &[&str]) -> String {
    let out = tokio::process::Command::new(cmd[0]).args(&cmd[1..]).stdin(std::process::Stdio::null()).kill_on_drop(true).output();
    tokio::time::timeout(Duration::from_secs(3), out).await.ok().and_then(Result::ok).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

async fn extras() -> Vec<Extra> {
    let on = said(&["gsettings", "get", "org.gnome.shell", "enabled-extensions"]).await;
    let mine = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).or_else(|| Some(std::path::Path::new(&std::env::var_os("HOME")?).join(".local/share")));
    let all: Vec<_> = mine.into_iter().chain(["/usr/local/share".into(), "/usr/share".into()]).map(|d: std::path::PathBuf| d.join("gnome-shell/extensions")).collect();
    on.split('\'').skip(1).step_by(2).filter(|id| !id.starts_with("computer-dive@") && !id.contains('/')).filter_map(|id| {
        let at = all.iter().map(|d| d.join(id)).find(|d| d.join("metadata.json").exists())?;
        let m: Value = serde_json::from_slice(&std::fs::read(at.join("metadata.json")).ok()?).ok()?;
        let s = |k: &str, most: usize| m[k].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect::<String>();
        Some(Extra { id: id.into(), name: s("name", 40), does: s("description", 200), schema: s("settings-schema", 200), at })
    }).collect()
}

static IS: tokio::sync::OnceCell<String> = tokio::sync::OnceCell::const_new();

/// What `computer` has found.
pub fn known() -> &'static str {
    IS.get().map_or("", |s| s)
}

/// This computer in a line: what it runs, and what has been added to its desktop. Read once.
pub async fn computer() -> &'static str {
    IS.get_or_init(|| async {
        let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let os = os.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"').to_string();
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().replace(':', " ");
        let extras: Vec<_> = extras().await.into_iter().map(|e| e.name).collect();
        format!("{os}{}{}", if desktop.is_empty() { String::new() } else { format!(", desktop {desktop}") }, if extras.is_empty() { String::new() } else { format!(", with these added to it: {}", extras.join(", ")) })
    }).await
}

/// The shortcuts in a setting as `key` takes them: `<Primary><Shift>Left` is ctrl+shift+Left.
fn chords(value: &str) -> Vec<String> {
    static KEYS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"'((?:<\w+>)+\w+|Print)'").expect("regex"));
    // A list of them or one; anything else only quotes some.
    if !value.starts_with(['[', '\'']) {
        return vec![];
    }
    KEYS.captures_iter(value).map(|c| {
        let k = c[1].replace('>', "+").replace('<', "");
        let (mods, key) = k.rsplit_once('+').unwrap_or(("", &k));
        let mods = mods.to_lowercase().replace("primary", "ctrl").replace("control", "ctrl");
        // The key above Tab goes by its place, whatever is on it.
        let key = if key == "Above_Tab" { "grave" } else { key };
        if mods.is_empty() { key.into() } else { format!("{mods}+{key}") }
    }).collect()
}

/// The shortcuts in what `gsettings list-recursively` says, by where they belong. Of a numbered row only the first, and none that only goes the other way round.
fn shortcuts(list: &str, wanted: impl Fn(&str) -> bool) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for l in list.lines() {
        let mut p = l.splitn(3, ' ');
        let (Some(schema), Some(name), Some(value)) = (p.next(), p.next(), p.next()) else { continue };
        let number = name.rsplit('-').next().and_then(|n| n.parse::<u32>().ok());
        if !wanted(schema) || number.is_some_and(|n| n > 1) || name.ends_with("-backward") {
            continue;
        }
        let Some(keys) = chords(value).into_iter().next() else { continue };
        let line = format!("{name}{} {keys}", if number.is_some() { " (and so on)" } else { "" });
        match out.iter_mut().find(|(s, _)| s == schema) {
            Some((_, l)) => l.push(line),
            None => out.push((schema.into(), vec![line])),
        }
    }
    out
}

/// Everything that has a shortcut, as `gsettings list-recursively` says it, those included that the user or an extra has set up.
async fn settings(extras: &[Extra]) -> String {
    let mut all = said(&["gsettings", "list-recursively"]).await;
    // It gave no answer in time: a part of them would pass for all there are.
    if all.is_empty() {
        return all;
    }
    let mut more = vec![];
    for e in extras.iter().filter(|e| !e.schema.is_empty() && !all.contains(&format!("{} ", e.schema))) {
        more.push(async { said(&["gsettings", "--schemadir", &e.at.join("schemas").to_string_lossy(), "list-recursively", &e.schema]).await });
    }
    let more = futures_util::future::join_all(more).await;
    let own = said(&["gsettings", "get", "org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings"]).await;
    let own = futures_util::future::join_all(own.split('\'').skip(1).step_by(2).map(|path| async move {
        let at = format!("org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{path}");
        let (name, binding) = (["gsettings", "get", &at, "name"], ["gsettings", "get", &at, "binding"]);
        let (name, binding) = tokio::join!(said(&name), said(&binding));
        format!("their-own {} {binding}", name.trim().trim_matches('\'').replace(' ', "-"))
    })).await;
    // Those that apps have asked the desktop for, each kept at a place of its own.
    let theirs = said(&["dconf", "dump", "/org/gnome/settings-daemon/global-shortcuts/"]).await;
    let theirs: Vec<String> = theirs.lines().filter_map(|l| l.split_once('=')).flat_map(|(_, v)| v.split("('").skip(1)).filter_map(|one| {
        let (name, rest) = one.split_once('\'')?;
        let keys: Vec<_> = rest.split('\'').filter(|k| k.starts_with('<')).map(|k| format!("'{k}'")).collect();
        (!keys.is_empty()).then(|| format!("an-app's {} [{}]", name.replace(' ', "-"), keys.join(", ")))
    }).collect();
    for t in more.iter().chain(&own).chain(&theirs) {
        all += "\n";
        all += t;
    }
    all
}

/// Whether keys are the desktop's business and no app's: with the super key, or Print.
pub fn for_the_desktop(chord: &str) -> bool {
    crate::keys::parse(chord).is_ok_and(|k| k.mods & 4 != 0 || k.sym == 0xff61)
}

/// When the shortcuts were read, and what each has: modifiers, key, where it is set, name.
type Read = (Option<Instant>, Vec<(u32, u32, String, String)>);
static SHORTCUTS: Mutex<Read> = Mutex::new((None, vec![]));

/// Modifiers and key, however it is written.
fn pressed(chord: &str) -> Option<(u32, u32)> {
    let k = crate::keys::parse(chord).ok()?;
    Some((k.mods, char::from_u32(k.sym).filter(char::is_ascii_uppercase).map_or(k.sym, |c| c.to_ascii_lowercase() as u32)))
}

/// Reads which shortcuts this desktop has. It takes some tenths of a second.
pub async fn read_shortcuts() {
    let all = settings(&extras().await).await;
    let now = all.lines().filter_map(|l| {
        let mut p = l.splitn(3, ' ');
        let (schema, name, value) = (p.next()?, p.next()?, p.next()?);
        Some(chords(value).into_iter().filter_map(|c| pressed(&c)).map(|(m, k)| (m, k, schema.to_string(), name.to_string())).collect::<Vec<_>>())
    }).flatten().collect::<Vec<_>>();
    if !now.is_empty() {
        *SHORTCUTS.lock().unwrap() = (Some(Instant::now()), now);
    }
}

/// What a shortcut of the desktop does here; an error with those there are if it has none for it. None for one that is the app's own business.
///
/// What it is elsewhere says little: they may have set it otherwise, and what is added to a desktop takes some over.
pub async fn bound(chord: &str) -> Option<Result<String>> {
    let (mods, sym) = pressed(chord)?;
    // The super key alone has no setting that says so.
    if !for_the_desktop(chord) || (0xffe1..=0xffee).contains(&sym) {
        return None;
    }
    let find = || SHORTCUTS.lock().unwrap().1.iter().find(|a| (a.0, a.1) == (mods, sym)).map(|a| (a.2.clone(), a.3.clone()));
    // It may have been set otherwise since. Nothing is said by those that are kept elsewhere.
    let still = async |schema: &str, name: &str| {
        let now = said(&["gsettings", "get", schema, name]).await;
        now.is_empty() || chords(&now).iter().any(|c| pressed(c) == Some((mods, sym)))
    };
    if let Some((schema, what)) = find() && still(&schema, &what).await {
        if SHORTCUTS.lock().unwrap().0.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            tokio::spawn(read_shortcuts());
        }
        return Some(Ok(what));
    }
    let asked = Instant::now();
    read_shortcuts().await;
    if let Some((_, what)) = find() {
        return Some(Ok(what));
    }
    if SHORTCUTS.lock().unwrap().0.is_none_or(|t| t < asked) {
        return None;
    }
    let ways = ways().await.unwrap_or_default();
    // Those of the ways to write are not what was meant.
    let ways: Vec<_> = ways.lines().filter(|l| l.starts_with('[') && !l.to_lowercase().contains("ibus")).collect();
    Some(Err(anyhow!("{chord} is no shortcut of this desktop, so nothing came of it. What it has:\n{}", ways.join("\n"))))
}

/// What this desktop can do by itself: what has been added to it, and the shortcuts that work in it now.
pub async fn ways() -> Result<String> {
    let extras = extras().await;
    let found = shortcuts(&settings(&extras).await, |s| !s.starts_with("org.gnome.shell.extensions.") || extras.iter().any(|e| e.schema == s));
    if found.is_empty() {
        bail!("the ways of this desktop ({}) can't be listed; lookup how it is done there", computer().await);
    }
    let mut out = format!("{}\n", computer().await);
    for e in &extras {
        out += &format!("\n{} ({}): {}", e.name, e.id, e.does);
    }
    for (schema, keys) in found {
        let whose = extras.iter().find(|e| e.schema == schema).map_or(schema, |e| e.name.clone());
        out += &format!("\n[{whose}] {}", keys.join(" | "));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    /// Only to look at: `cargo test this_desktop -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn this_desktop() {
        let t = std::time::Instant::now();
        let w = super::ways().await.unwrap();
        println!("{w}\n{} letters, {} ms", w.len(), t.elapsed().as_millis());
    }

    #[test]
    fn reads_the_shortcuts_of_any_desktop() {
        let list = "org.gnome.desktop.wm.keybindings minimize ['<Super>h']\norg.gnome.desktop.wm.keybindings switch-to-workspace-1 ['<Super>Home']\norg.gnome.desktop.wm.keybindings switch-to-workspace-2 ['<Super>2']\n\
org.gnome.desktop.wm.keybindings unset ['']\norg.gnome.desktop.wm.keybindings none @as []\na.b switch-group-backward ['<Shift><Super>Tab']\na.b move ['<Primary><Alt>Left', '<Super>Left']\na.b shot ['Print']\n\
a.b old \"{\\\"x\\\":\\\"['<Super>Right']\\\"}\"\na.b one '<Control>F1'\nc.d off ['<Super>z']";
        assert_eq!(super::shortcuts(list, |s| s != "c.d"), [
            ("org.gnome.desktop.wm.keybindings".to_string(), vec!["minimize super+h".to_string(), "switch-to-workspace-1 (and so on) super+Home".into()]),
            ("a.b".into(), vec!["move ctrl+alt+Left".into(), "shot Print".into(), "one ctrl+F1".into()]),
        ]);
    }

    #[test]
    fn finds_panels() {
        assert_eq!(super::panel("Wi-Fi"), Some("wifi"));
        assert_eq!(super::panel("bluetooth settings"), Some("bluetooth"));
        assert_eq!(super::panel("wallpaper"), Some("background"));
        assert_eq!(super::panel("lunch"), None);
    }

    #[test]
    fn unmuting_goes_back_to_the_level_there_was() {
        assert_eq!(super::unmuted(Some(0.3), 0.0), 0.3);
        assert_eq!(super::unmuted(None, 0.6), 0.6);
        assert_eq!(super::unmuted(None, 0.0), 1.0);
    }
}
