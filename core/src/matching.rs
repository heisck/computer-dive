//! Name matching for things outside the browser: apps, desktop controls, sites. Same scoring idea as agent.js.

pub fn norm(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            o.push(c)
        } else if !o.is_empty() && !o.ends_with(' ') && c != '\'' && c != '’' {
            o.push(' ')
        }
    }
    o.trim_end().to_string()
}

const KINDS: &[(&str, &[&str])] = &[
    ("button", &["button", "toggle", "menu"]),
    ("box", &["textbox"]),
    ("field", &["textbox"]),
    ("bar", &["textbox"]),
    ("input", &["textbox"]),
    ("tab", &["tab"]),
    ("checkbox", &["checkbox"]),
    ("switch", &["switch", "toggle"]),
    ("menu", &["menu", "button"]),
    ("item", &["listitem", "menuitem", "treeitem"]),
    ("link", &["link"]),
    ("slider", &["slider"]),
];

/// 0 = no match, 100 = the same name.
pub fn score(query: &str, name: &str, role: &str) -> f32 {
    let (q, n) = (norm(query), norm(name));
    let q = q.strip_prefix("the ").unwrap_or(&q);
    let whole = raw(q, &n);
    let split = q.rsplit_once(' ').and_then(|(a, k)| KINDS.iter().find(|x| x.0 == k).map(|x| (a, x.1)));
    match split {
        Some((a, roles)) => {
            let s = raw(a, &n);
            whole.max(if s > 0.0 { s + if roles.contains(&role) { 8.0 } else { -8.0 } } else { 0.0 })
        }
        None => whole,
    }
}

fn raw(q: &str, n: &str) -> f32 {
    if q.is_empty() || n.is_empty() {
        return 0.0;
    }
    let extra = ((n.len() as f32 - q.len() as f32) / 12.0).clamp(0.0, 10.0);
    if q == n {
        100.0
    } else if n.starts_with(&format!("{q} ")) {
        84.0 - extra
    } else if format!(" {n} ").contains(&format!(" {q} ")) {
        74.0 - extra
    } else {
        let nw: Vec<&str> = n.split(' ').collect();
        let qw: Vec<&str> = q.split(' ').collect();
        let hit = qw.iter().filter(|a| nw.iter().any(|b| a == &b || (a.len() > 3 && b.starts_with(**a)) || (b.len() > 4 && a.starts_with(b)))).count();
        if hit == qw.len() {
            64.0 - extra
        } else if qw.len() > 2 && hit * 10 >= qw.len() * 7 {
            50.0 - extra
        } else {
            0.0
        }
    }
}

pub fn site(name: &str) -> Option<&'static str> {
    let n = norm(name);
    let n = n.trim_end_matches(" website").trim_end_matches(" com");
    Some(match n {
        "youtube" | "you tube" | "your tube" | "u tube" => "https://www.youtube.com/",
        "google" => "https://www.google.com/",
        "gmail" | "g mail" | "email" | "my email" | "mail" => "https://mail.google.com/",
        "github" | "git hub" => "https://github.com/",
        "wikipedia" => "https://en.wikipedia.org/",
        "twitter" | "x" => "https://x.com/",
        "reddit" => "https://www.reddit.com/",
        "whatsapp" | "whatsapp web" => "https://web.whatsapp.com/",
        "facebook" => "https://www.facebook.com/",
        "instagram" => "https://www.instagram.com/",
        "linkedin" | "linked in" => "https://www.linkedin.com/",
        "netflix" => "https://www.netflix.com/",
        "amazon" => "https://www.amazon.com/",
        "google maps" | "maps" => "https://www.google.com/maps",
        "google drive" | "drive" => "https://drive.google.com/",
        "google docs" | "docs" => "https://docs.google.com/document/",
        "google calendar" | "calendar" | "my calendar" => "https://calendar.google.com/",
        "chatgpt" | "chat gpt" => "https://chatgpt.com/",
        "claude" => "https://claude.ai/",
        "hacker news" => "https://news.ycombinator.com/",
        "spotify" => "https://open.spotify.com/",
        "twitch" => "https://www.twitch.tv/",
        "tiktok" | "tik tok" => "https://www.tiktok.com/",
        "translate" | "google translate" => "https://translate.google.com/",
        _ => return None,
    })
}

/// Turns what the user or model wrote into a web address, if it is one.
pub fn url(s: &str) -> Option<String> {
    let s = s.trim();
    if s.starts_with("http://") || s.starts_with("https://") || s.starts_with("about:") || s.starts_with("data:text/html") {
        return Some(s.into());
    }
    if s.starts_with("file://") {
        return Some(s.into());
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or("");
    let bare = host.split(':').next().unwrap_or("");
    let tld = bare.rsplit('.').next().unwrap_or("");
    let ok = !s.contains(' ') && (bare == "localhost" || (bare.contains('.') && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic())));
    ok.then(|| if bare == "localhost" { format!("http://{s}") } else { format!("https://{s}") })
}

/// A file or folder that is there, from its path.
pub fn file(s: &str) -> Option<std::path::PathBuf> {
    let s = s.trim();
    let p = match s.strip_prefix("~/") {
        Some(rest) => std::path::Path::new(&std::env::var_os("HOME")?).join(rest),
        None => s.into(),
    };
    (p.is_absolute() && p.exists()).then_some(p)
}

/// Whether the browser shows this kind of file itself.
pub fn shows(p: &std::path::Path) -> bool {
    let e = p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    ["html", "htm", "pdf", "svg", "png", "jpg", "jpeg", "gif", "webp", "avif", "webm", "mp4", "m4v", "mp3", "ogg", "wav", "flac", "m4a", "txt", "json", "xml"].contains(&e.as_str())
}

pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert_eq!(norm("  MKBHD's Channel! "), "mkbhds channel");
        assert_eq!(score("save", "Save", "button"), 100.0);
        assert!(score("save button", "Save", "button") > 100.0);
        assert!(score("dark mode", "Dark Mode Style", "toggle") > score("dark mode", "Style", "toggle"));
        assert_eq!(score("subscribe", "Settings", "button"), 0.0);
    }
    #[test]
    fn addresses() {
        assert_eq!(url("youtube.com/@mkbhd").as_deref(), Some("https://youtube.com/@mkbhd"));
        assert_eq!(url("localhost:3000").as_deref(), Some("http://localhost:3000"));
        assert_eq!(url("hello world"), None);
        assert_eq!(url("notes"), None);
        assert_eq!(file("/nothing/here"), None);
        assert_eq!(url("version 2.5"), None);
        assert_eq!(site("Gmail"), Some("https://mail.google.com/"));
        assert_eq!(encode("a b&c"), "a+b%26c");
    }
}
