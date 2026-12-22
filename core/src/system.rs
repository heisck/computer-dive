//! Windows and system settings: done through GNOME's own services, so nothing has to be found and clicked.
use crate::{desk::Desk, matching};
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::time::Duration;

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

/// Places the window called `on` (app or title; empty = the one in use).
pub async fn window(d: &Desk, op: &str, on: &str) -> Result<String> {
    let all = d.windows().await.unwrap_or_default();
    let label = |w: &Value| format!("{} {}", w["app"].as_str().unwrap_or_default(), w["title"].as_str().unwrap_or_default());
    let w = if on.is_empty() {
        all.iter().find(|w| w["focused"] == true)
    } else {
        let q = matching::norm(on);
        let q = q.trim_end_matches(" window").trim_start_matches("the ");
        let s = |w: &Value| ["app", "title"].iter().map(|k| matching::score(q, w[*k].as_str().unwrap_or_default(), "")).fold(0.0, f32::max);
        let best = all.iter().map(s).fold(0.0, f32::max);
        // Of an app's several windows, the front one.
        let near: Vec<&Value> = all.iter().filter(|w| s(w) >= 50.0 && s(w) > best - 8.0).collect();
        let hit = near.iter().copied().max_by_key(|w| w["z"].as_i64());
        if near.iter().any(|w| Some(&w["app"]) != hit.map(|h| &h["app"])) {
            bail!("\"{on}\" could be any of these: {}; name the app", near.iter().map(|w| label(w)).collect::<Vec<_>>().join(" | "));
        }
        Some(hit.ok_or_else(|| anyhow!("no window like \"{on}\"; open: {}", all.iter().map(label).collect::<Vec<_>>().join(" | ")))?)
    };
    let id = w.and_then(|w| w["id"].as_u64()).unwrap_or(0);
    let name = w.and_then(|w| w["app"].as_str()).unwrap_or("window");
    if d.window_action(id, op).await? {
        return Ok(format!("{op} {name}"));
    }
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
    Ok(format!("{op} {name}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_panels() {
        assert_eq!(super::panel("Wi-Fi"), Some("wifi"));
        assert_eq!(super::panel("bluetooth settings"), Some("bluetooth"));
        assert_eq!(super::panel("wallpaper"), Some("background"));
        assert_eq!(super::panel("lunch"), None);
    }
}
