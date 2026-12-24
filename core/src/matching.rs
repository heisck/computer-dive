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

/// Whether all words of `what` are in `text`. A short one, like X, has to be a word by itself. A dash or dot between them is no word: "Weaving - Wikipedia".
pub fn about(text: &str, what: &str) -> bool {
    let (has, what) = (text.to_lowercase(), what.to_lowercase());
    let words: Vec<&str> = has.split(|c: char| !c.is_alphanumeric()).collect();
    let mut asked = what.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).peekable();
    asked.peek().is_some() && asked.all(|x| words.contains(&x) || x.chars().count() > 3 && has.contains(x))
}

/// Whether a window called `title` is of the file `name`: programs write it out, "sales.ods — LibreOffice Calc", some after a mark for changes.
pub fn holds_file(title: &str, name: &str) -> bool {
    let (title, name) = (title.to_lowercase(), name.trim().to_lowercase());
    let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "-_./".contains(c));
    name.contains('.') && title.match_indices(&name).any(|(i, m)| !part(title[..i].chars().next_back()) && !part(title[i + m.len()..].chars().next()))
}

/// What a name ends in when it is a file's and never an address.
const FILES: [&str; 34] = [
    "txt", "odt", "ods", "odp", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "csv", "tsv", "rtf", "pdf", "epub", "png", "jpg", "jpeg", "gif", "webp", "svg", "mp3", "wav", "ogg", "flac", "webm", "mkv", "html", "htm", "css", "js", "json", "xml", "log",
];

/// As much text as is given whole when something in it is asked about. What an excerpt leaves out is taken for not being there.
pub const WHOLE: usize = 2000;
/// Said below an excerpt.
pub const MORE: &str = "(only the lines about that; there is more here, which read() gives)";

/// The lines that fit `q` best with what follows them, or the text from its start without a `q`, and all of it when it is short; like `read` in agent.js.
pub fn pick(lines: &[String], q: &str) -> String {
    let short = |l: &str, n: usize| if l.chars().count() > n { l.chars().take(n - 1).chain(['…']).collect() } else { l.to_string() };
    let q = norm(q);
    let words: Vec<&str> = q.split(' ').filter(|w| w.chars().count() > 2 || w.chars().any(|c| c.is_ascii_digit())).collect();
    if words.is_empty() {
        return lines.join("\n").chars().take(6000).collect();
    }
    let mut hits: Vec<(f32, usize)> = vec![];
    for (i, l) in lines.iter().enumerate() {
        let n = format!(" {}", norm(l));
        let hit = words.iter().filter(|w| n.contains(&format!(" {w}"))).count() as f32 / words.len() as f32;
        if hit > 0.0 {
            hits.push((hit + if l.chars().any(|c| c.is_ascii_digit()) { 0.1 } else { 0.0 } + if l.chars().count() < 60 { 0.1 } else { 0.0 }, i));
        }
    }
    if !hits.is_empty() && lines.iter().map(|l| l.chars().count() + 1).sum::<usize>() <= WHOLE {
        return lines.join("\n");
    }
    hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let (mut take, mut size) = (std::collections::BTreeSet::new(), 0);
    for (_, i) in hits {
        if size > 1800 {
            break;
        }
        let more = if lines[i].chars().count() < 60 { 3 } else { 0 };
        for (j, line) in lines.iter().enumerate().skip(i).take(more + 1) {
            if take.insert(j) {
                size += line.len().min(400);
            }
        }
    }
    let (mut out, mut was) = (String::new(), None);
    for i in take {
        out += if was.is_some_and(|w| w + 1 != i) { "\n…\n" } else if was.is_some() { "\n" } else { "" };
        out += &short(&lines[i], 400);
        was = Some(i);
    }
    if out.is_empty() { out } else { format!("{out}\n{MORE}") }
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
    let ok = !s.contains(' ') && !FILES.contains(&tld.to_lowercase().as_str()) && (bare == "localhost" || (bare.contains('.') && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic())));
    ok.then(|| if bare == "localhost" { format!("http://{s}") } else { format!("https://{s}") })
}

/// Year, month and day of a date written like 2027-03-14.
pub fn date(s: &str) -> Option<[u32; 3]> {
    let p: Vec<u32> = s.trim().split('-').map(str::parse).collect::<Result<_, _>>().ok()?;
    let d: [u32; 3] = p.try_into().ok()?;
    ((1000..10000).contains(&d[0]) && (1..13).contains(&d[1]) && (1..32).contains(&d[2])).then_some(d)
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
    fn reading() {
        let l: Vec<String> = ["Shop", "Red shoes", "In stock", "GHS 40", "Free returns", "About us", "Blue hats", "Sold out"].map(Into::into).to_vec();
        assert_eq!(pick(&l, "red shoes"), l.join("\n"), "a short text whole");
        let long: Vec<String> = l.iter().cloned().chain((0..99).map(|i| format!("Something else entirely, line {i}"))).collect();
        assert_eq!(pick(&long, "red shoes"), format!("Red shoes\nIn stock\nGHS 40\nFree returns\n{MORE}"));
        assert_eq!(pick(&l, ""), l.join("\n"));
        assert_eq!(pick(&l, "green"), "");
        assert!(about("A song - YouTube", "youtube song") && !about("Example", "x") && about("Home / X", "x"));
        assert!(about("Weaving - Wikipedia — Mozilla Firefox", "Weaving - Wikipedia") && about("notes.txt (~/Documents) - Text Editor", "notes.txt") && !about("Inbox", "-"));
        assert!(holds_file("notes.md - Visual Studio Code", "notes.md") && holds_file("*Notes.md (~/x) - Text Editor", "notes.md") && holds_file("● a.py - code", "a.py"));
        assert!(!holds_file("old-notes.md - code", "notes.md") && !holds_file("notes.md.bak", "notes.md") && !holds_file("www.chess.com", "chess.com") && !holds_file("Notes", "notes"));
    }
    #[test]
    fn addresses() {
        assert_eq!(url("youtube.com/@mkbhd").as_deref(), Some("https://youtube.com/@mkbhd"));
        assert_eq!(url("localhost:3000").as_deref(), Some("http://localhost:3000"));
        assert_eq!(url("hello world"), None);
        assert_eq!(url("notes"), None);
        assert_eq!((url("sales.ods"), url("Letter.TXT")), (None, None));
        assert_eq!(url("example.com/a.pdf").as_deref(), Some("https://example.com/a.pdf"));
        assert_eq!(file("/nothing/here"), None);
        assert_eq!(url("version 2.5"), None);
        assert_eq!((date(" 2027-03-14"), date("14-03-2027"), date("2027-13-01"), date("12")), (Some([2027, 3, 14]), None, None, None));
        assert_eq!(site("Gmail"), Some("https://mail.google.com/"));
        assert_eq!(encode("a b&c"), "a+b%26c");
    }
}
