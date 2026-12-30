//! Key names shared by the browser (DOM codes) and the desktop (X keysyms).
use anyhow::{Result, bail};

pub struct Key {
    /// DevTools modifier bits: alt 1, ctrl 2, meta 4, shift 8.
    pub mods: u32,
    pub key: String,
    pub code: String,
    pub vk: u32,
    pub sym: u32,
    pub text: Option<String>,
}

pub fn keysym(c: char) -> u32 {
    match c {
        '\n' => 0xff0d,
        '\t' => 0xff09,
        c if (c as u32) < 0x100 => c as u32,
        c => 0x0100_0000 + c as u32,
    }
}

/// Plain, with shift, code, virtual key, other names.
const PUNCTUATION: [(&str, &str, &str, u32, &[&str]); 11] = [
    (",", "<", "Comma", 188, &["less"]),
    (".", ">", "Period", 190, &["dot", "greater"]),
    ("/", "?", "Slash", 191, &["question"]),
    (";", ":", "Semicolon", 186, &["colon"]),
    ("'", "\"", "Quote", 222, &["apostrophe", "quotedbl"]),
    ("[", "{", "BracketLeft", 219, &["leftbracket"]),
    ("]", "}", "BracketRight", 221, &["rightbracket"]),
    ("\\", "|", "Backslash", 220, &["bar"]),
    ("-", "_", "Minus", 189, &["underscore", "hyphen"]),
    ("=", "+", "Equal", 187, &["equals", "plus"]),
    ("`", "~", "Backquote", 192, &["grave", "backtick"]),
];

pub fn parse(chord: &str) -> Result<Key> {
    let chord = chord.trim();
    // "ctrl++" is ctrl and the plus key.
    let mut parts: Vec<&str> = match chord.strip_suffix('+') {
        Some(rest) => rest.trim_end_matches('+').split('+').filter(|p| !p.is_empty()).chain(["+"]).collect(),
        None => chord.split('+').map(str::trim).collect(),
    };
    let last = parts.pop().unwrap_or_default();
    let mut mods = 0;
    for m in parts {
        mods |= match m.to_lowercase().as_str() {
            "alt" | "option" => 1,
            "ctrl" | "control" => 2,
            "meta" | "super" | "win" | "cmd" | "command" => 4,
            "shift" => 8,
            _ => bail!("unknown modifier \"{m}\" in \"{chord}\""),
        };
    }
    let named = |k: &str, vk: u32, sym: u32, t: Option<&str>| Key { mods, key: k.into(), code: k.into(), vk, sym, text: t.map(Into::into) };
    let mut l = last.to_lowercase();
    let mut last = last;
    if l.chars().count() > 1 {
        // `Page_Down`, `page-down` and `Page Down` are one key.
        l.retain(|c| !matches!(c, '_' | '-' | ' '));
        if let Some(p) = PUNCTUATION.iter().find(|p| p.2.to_lowercase() == l || p.4.contains(&l.as_str())) {
            last = p.0;
        }
    }
    // "Ctrl+C" is the key C, not one with shift: that is written.
    if l.len() == 1 && mods & !8 != 0 {
        last = &l;
    }
    Ok(match l.as_str() {
        "enter" | "return" => named("Enter", 13, 0xff0d, Some("\r")),
        "tab" => named("Tab", 9, 0xff09, None),
        "esc" | "escape" => named("Escape", 27, 0xff1b, None),
        "backspace" => named("Backspace", 8, 0xff08, None),
        "delete" | "del" => named("Delete", 46, 0xffff, None),
        "space" | "" => Key { mods, key: " ".into(), code: "Space".into(), vk: 32, sym: 0x20, text: Some(" ".into()) },
        "up" | "arrowup" => named("ArrowUp", 38, 0xff52, None),
        "down" | "arrowdown" => named("ArrowDown", 40, 0xff54, None),
        "left" | "arrowleft" => named("ArrowLeft", 37, 0xff51, None),
        "right" | "arrowright" => named("ArrowRight", 39, 0xff53, None),
        "insert" | "ins" => named("Insert", 45, 0xff63, None),
        "home" => named("Home", 36, 0xff50, None),
        "end" => named("End", 35, 0xff57, None),
        "pageup" | "pgup" | "prior" => named("PageUp", 33, 0xff55, None),
        "pagedown" | "pgdn" | "pgdown" | "next" => named("PageDown", 34, 0xff56, None),
        "shift" => named("Shift", 16, 0xffe1, None),
        "ctrl" | "control" => named("Control", 17, 0xffe3, None),
        "alt" => named("Alt", 18, 0xffe9, None),
        "super" | "meta" | "win" | "cmd" => named("Meta", 91, 0xffeb, None),
        "print" | "printscreen" | "prtsc" | "prtscn" | "sysrq" => named("PrintScreen", 44, 0xff61, None),
        "menu" | "contextmenu" | "apps" => named("ContextMenu", 93, 0xff67, None),
        "capslock" => named("CapsLock", 20, 0xffe5, None),
        "numlock" => named("NumLock", 144, 0xff7f, None),
        "scrolllock" => named("ScrollLock", 145, 0xff14, None),
        "pause" | "break" => named("Pause", 19, 0xff13, None),
        "plus" => Key { mods, key: "+".into(), code: "Equal".into(), vk: 187, sym: 0x2b, text: Some("+".into()) },
        "minus" => Key { mods, key: "-".into(), code: "Minus".into(), vk: 189, sym: 0x2d, text: Some("-".into()) },
        "playpause" => named("MediaPlayPause", 179, 0x1008_ff14, None),
        "volumeup" => named("AudioVolumeUp", 175, 0x1008_ff13, None),
        "volumedown" => named("AudioVolumeDown", 174, 0x1008_ff11, None),
        "mute" => named("AudioVolumeMute", 173, 0x1008_ff12, None),
        f if f.len() > 1 && f.starts_with('f') && f[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => {
            let n: u32 = f[1..].parse()?;
            named(&f.to_uppercase(), 111 + n, 0xffbd + n, None)
        }
        _ => {
            let mut it = last.chars();
            let (Some(c), None) = (it.next(), it.next()) else { bail!("unknown key \"{last}\"") };
            if let Some((low, high, code, vk, _)) = PUNCTUATION.iter().find(|p| p.0.starts_with(c) || p.1.starts_with(c)) {
                let key = if mods & 8 != 0 || high.starts_with(c) { high } else { low };
                return Ok(Key { mods, key: key.to_string(), code: code.to_string(), vk: *vk, sym: keysym(key.chars().next().unwrap_or(c)), text: Some(key.to_string()) });
            }
            let up = c.to_ascii_uppercase();
            let code = if up.is_ascii_uppercase() { format!("Key{up}") } else if c.is_ascii_digit() { format!("Digit{c}") } else { String::new() };
            let c = if mods & 8 != 0 { up } else { c };
            Key { mods, key: c.to_string(), code, vk: if up.is_ascii_alphanumeric() { up as u32 } else { 0 }, sym: keysym(c), text: Some(c.to_string()) }
        }
    })
}

/// What the browser window itself does with a chord: `reload`, or something only a real key press sets off.
/// Everything else belongs to the page.
pub fn browser(chord: &str) -> Option<&'static str> {
    match chord.to_lowercase().replace("control", "ctrl").replace(' ', "").as_str() {
        "f5" | "ctrl+r" | "ctrl+shift+r" | "ctrl+f5" => Some("reload"),
        "ctrl++" | "ctrl+=" | "ctrl+plus" | "ctrl+-" | "ctrl+minus" | "ctrl+0" | "f11" | "f12" | "ctrl+f" | "ctrl+l" | "ctrl+t" | "ctrl+w" | "ctrl+n" | "ctrl+shift+t" | "ctrl+shift+n" | "ctrl+tab" | "ctrl+shift+tab"
        | "ctrl+h" | "ctrl+j" | "ctrl+d" | "ctrl+p" | "ctrl+u" | "alt+left" | "alt+right" => Some("window"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chords() {
        let k = parse("ctrl+shift+t").unwrap();
        assert_eq!((k.mods, k.key.as_str(), k.code.as_str()), (10, "T", "KeyT"));
        let (a, b) = (parse("Ctrl+C").unwrap(), parse("ctrl+c").unwrap());
        assert_eq!((a.mods, a.key, a.sym), (b.mods, b.key, b.sym));
        assert_eq!((parse("Ctrl+Shift+c").unwrap().key.as_str(), parse("A").unwrap().key.as_str()), ("C", "A"));
        assert_eq!(parse("Enter").unwrap().sym, 0xff0d);
        assert_eq!(parse("ctrl++").unwrap().key, "+");
        assert_eq!(parse("Page_Down").unwrap().vk, 34);
        let k = parse("ctrl+shift+comma").unwrap();
        assert_eq!((k.key.as_str(), k.code.as_str(), k.vk), ("<", "Comma", 188));
        assert_eq!(parse("-").unwrap().code, "Minus");
        assert_eq!(parse("F5").unwrap().vk, 116);
        assert!(parse("hyper+x").is_err());
        assert_eq!(keysym('é'), 0xe9);
        assert_eq!(keysym('€'), 0x0100_20ac);
    }
}
