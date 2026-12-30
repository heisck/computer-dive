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
    ("textbox", &["textbox"]),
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

use serde_json::Value;

/// Words that say nothing about which one is meant.
const FILLER: [&str; 6] = ["a", "an", "the", "this", "that", "please"];
/// Words that may be left out of a name when enough others are there.
const WEAK: [&str; 6] = ["new", "my", "your", "button", "link", "option"];
/// Words that make a name stand for more than the same without them, or for something else: "Delete all", "Send later".
const BEYOND: [&str; 17] = ["all", "later", "everything", "forever", "permanently", "anyway", "selected", "others", "without", "not", "no", "dont", "and", "as", "never", "always", "out"];
/// What can't be taken back goes only by its whole name.
const FINAL: [&str; 26] = [
    "delete", "remove", "discard", "erase", "clear", "reset", "send", "pay", "buy", "purchase", "order", "submit", "publish", "post", "follow", "unfollow", "block", "report", "merge", "format", "empty", "revoke", "deactivate", "uninstall",
    "transfer", "withdraw",
];
/// What is sent, said after "send", "post" or "submit", which changes nothing about it.
const SENT: [&str; 5] = ["message", "email", "reply", "comment", "form"];

/// Names of this many points may be what was meant; below this two that score alike can't be told apart.
pub const SURE: f32 = 90.0;

/// The words of `n` that tell it from others, at least one.
fn telling(n: &str) -> Vec<&str> {
    let all: Vec<&str> = n.split(' ').collect();
    let some: Vec<&str> = all.iter().copied().filter(|w| !FILLER.contains(w)).collect();
    if some.is_empty() { all } else { some }
}

/// The emojis in a name, each once: two people can be told apart by nothing else ("Team Blue 🌙", "Team Blue 🔥"). Not ticks, stars and arrows, which are the
/// look of a control, nor what only gives another emoji its colour or shape.
pub fn marks(s: &str) -> Vec<char> {
    let mut all = vec![];
    for c in s.chars() {
        let is = match c as u32 {
            0x1F3FB..=0x1F3FF | 0x2605 | 0x2606 | 0x2610..=0x2612 | 0x2630 => false,
            0x1F000..=0x1FAFF | 0x2600..=0x26FF | 0x270A..=0x270D | 0x2728 | 0x2763 | 0x2764 => true,
            _ => false,
        };
        if is && !all.contains(&c) {
            all.push(c);
        }
    }
    all
}

/// What `score` makes of the emojis. They only ever tell names apart: one that has none may have lost them on the way here, so it still goes if its words are the same.
fn marked(s: f32, asked: &[char], name: &str) -> f32 {
    let has = marks(name);
    if s <= 0.0 || asked.is_empty() && has.is_empty() {
        s
    } else if asked.is_empty() {
        // Behind one of just that name.
        if s >= 98.0 { s - 0.5 } else { s }
    } else if asked.iter().all(|m| has.contains(m)) {
        s
    } else if has.is_empty() && s >= 97.0 {
        s - 2.5
    } else {
        0.0
    }
}

/// Things in a list, which may be people.
pub const ROWS: [&str; 7] = ["listitem", "treeitem", "row", "cell", "option", "menuitemradio", "item"];

/// Whom or what a row of a list is about, without the last message and its time: "Ama, Seen, see you there, 11:47 PM".
pub fn heading(row: &str) -> &str {
    row.split([',', '\n']).map(str::trim).find(|p| !p.is_empty()).unwrap_or_default()
}

/// What two names have to share to be the same one.
fn same_name(a: &str, b: &str) -> bool {
    norm(a) == norm(b) && marks(a) == marks(b)
}

/// The different ones of a list that all begin with what was asked for: "Nadia" where there is a Nadia Stone and a Nadia🌵. Empty if it is clear which is meant.
pub fn namesakes<'a>(query: &str, rows: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let q = norm(query);
    let mut all: Vec<&str> = vec![];
    for r in rows {
        let h = heading(r);
        if norm(h) == q && marks(h) == marks(query) {
            return vec![];
        }
        if !q.is_empty() && format!("{} ", norm(h)).starts_with(&format!("{q} ")) && marked(if norm(h) == q { 100.0 } else { 84.0 }, &marks(query), h) > 0.0 && !all.iter().any(|a| same_name(a, h)) {
            all.push(h);
        }
    }
    if all.len() > 1 { all.into_iter().take(5).map(Into::into).collect() } else { vec![] }
}

/// Which other of `rows` is open instead of `wanted`, going by what the window and its field are called. None unless one of them is named there.
pub fn open_instead(there: &[&str], wanted: &str, rows: &[String]) -> Option<String> {
    let fit = |t: &str, name: &str| {
        let (n, m, has) = (norm(name), marks(name), marks(t));
        let shared = m.iter().filter(|x| has.contains(x)).count();
        let held = !n.is_empty() && format!(" {} ", norm(t)).contains(&format!(" {n} ")) && (has.is_empty() || shared == m.len());
        if held { n.len() * 10 + shared } else { 0 }
    };
    let most = |name: &str| there.iter().map(|t| fit(t, name)).max().unwrap_or(0);
    let (ours, other) = (most(wanted), rows.iter().filter(|r| !same_name(r, wanted)).map(|r| (most(r), r)).max_by_key(|r| r.0)?);
    (other.0 > ours).then(|| other.1.clone())
}

/// The same word, or one of it and one more of them.
fn word(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short == long || short.len() > 3 && long.strip_prefix(short).is_some_and(|more| matches!(more, "s" | "es"))
}

/// A name without what stands in brackets at its end, which is a key or a count: "Send (Ctrl+Enter)".
fn unhinted(name: &str) -> Option<&str> {
    let rest = name.trim_end_matches(|c: char| c.is_whitespace() || ('\u{200e}'..='\u{202f}').contains(&c));
    let (bare, hint) = rest.strip_suffix(')')?.rsplit_once('(')?;
    (!bare.trim().is_empty() && !norm(hint).split(' ').any(|w| BEYOND.contains(&w))).then(|| bare.trim_end_matches(|c: char| c.is_whitespace() || ('\u{200e}'..='\u{202f}').contains(&c)))
}

/// How well a control called `name` fits `query`: 0 not at all, 100 the same name. Wait, click, type and hover all go by this, and agent.js
/// does the same for pages.
pub fn score(query: &str, name: &str, role: &str) -> f32 {
    let q = norm(query);
    let q = q.strip_prefix("the ").unwrap_or(&q);
    let of = |name: &str| {
        let n = norm(name);
        let whole = raw(q, &n);
        match q.rsplit_once(' ').and_then(|(a, k)| KINDS.iter().find(|x| x.0 == k).map(|x| (a, x.1))) {
            Some((a, roles)) => {
                let s = raw(a, &n);
                // Being of the kind that was named makes nobody sure of a name that says more or less.
                whole.max(if s <= 0.0 { 0.0 } else if !roles.contains(&role) { s - 8.0 } else if s < 98.0 { (s + 8.0).min(SURE - 1.0) } else { s + 8.0 })
            }
            None => whole,
        }
    };
    // A chat stays that person's whatever the message shown with it says: "Ama, Not seen, stop it".
    let head = if ROWS.contains(&role) { heading(name) } else { name };
    let s = of(name).max(if head != name && raw(q, &norm(head)) >= 98.0 { 84.0 - ((norm(name).chars().count() as f32 - q.chars().count() as f32) / 12.0).clamp(0.0, 10.0) } else { 0.0 });
    marked(unhinted(name).map_or(s, |bare| s.max(of(bare) - 1.0)), &marks(query), name)
}

fn raw(q: &str, n: &str) -> f32 {
    if q.is_empty() || n.is_empty() {
        return 0.0;
    }
    if q == n {
        return 100.0;
    }
    let (qw, nw) = (telling(q), telling(n));
    if qw == nw {
        return 99.0;
    }
    if q.replace(' ', "") == n.replace(' ', "") {
        return 98.0;
    }
    let extra = ((n.len() as f32 - q.len() as f32) / 12.0).clamp(0.0, 10.0);
    let beyond: Vec<&str> = nw.iter().copied().filter(|b| !qw.iter().any(|a| word(a, b))).collect();
    // It says more than was asked, in a way that matters.
    if beyond.iter().any(|b| BEYOND.contains(b)) {
        return 0.0;
    }
    if qw.len() == 1 && FINAL.contains(&qw[0]) && !beyond.iter().all(|b| *b == "now" || ["send", "post", "submit"].contains(&qw[0]) && SENT.contains(b)) {
        return 0.0;
    }
    if n.starts_with(&format!("{q} ")) {
        return 84.0 - extra;
    }
    if format!(" {n} ").contains(&format!(" {q} ")) {
        return 74.0 - extra;
    }
    let missing: Vec<&str> = qw.iter().copied().filter(|a| !nw.iter().any(|b| word(a, b))).collect();
    let hit = qw.len() - missing.len();
    if missing.is_empty() {
        64.0 - extra
    } else if hit >= 2 && missing.iter().all(|w| WEAK.contains(w)) {
        50.0 - extra
    } else {
        0.0
    }
}

/// The only one of `all` that has this number in its title, as a word.
pub fn sole<T>(number: usize, all: impl IntoIterator<Item = (impl AsRef<str>, T)>) -> Option<T> {
    let n = number.to_string();
    let mut all = all.into_iter().filter(|t| t.0.as_ref().split(|c: char| !c.is_alphanumeric()).any(|w| w == n));
    all.next().filter(|_| all.next().is_none()).map(|t| t.1)
}

/// What browsers put after a tab's title to make their window's.
const BROWSERS: [&str; 8] = ["Google Chrome", "Chromium", "Mozilla Firefox", "Firefox", "Brave", "Microsoft Edge", "Vivaldi", "Opera"];

/// Whether a window called so is a browser's, by the name at the end.
pub fn browsed(title: &str) -> bool {
    unbrowsed(title).len() < title.len()
}

fn unbrowsed(title: &str) -> &str {
    BROWSERS.iter().flat_map(|b| [" - ", " — ", " – "].map(|d| title.find(&format!("{d}{b}")))).flatten().min().map_or(title, |end| &title[..end])
}

/// How well a window goes by `name`: its title, its app as the desktop calls it or as what reads it does (`also`, by process), or the title
/// and app as they are shown together.
pub fn window(w: &Value, name: &str, also: &[(u32, String)]) -> f32 {
    let (app, t) = (w["app"].as_str().unwrap_or_default(), w["title"].as_str().unwrap_or_default());
    let other = also.iter().filter(|a| w["pid"] == a.0).map(|a| title(name, &a.1.replace(['-', '_'], " ")));
    [title(name, app), title(name, t), title(name, &format!("{t} {app}")), title(name, &format!("{app} {t}"))].into_iter().chain(other).fold(0.0, f32::max)
}

/// How well a window, app or tab called `name` fits what was asked for. Coming to the wrong one does no harm, so this takes more: a count before
/// a title, a name written in one word ("t3code" for "T3 Code (Beta)"), and one that was cut short where it was shown.
pub fn title(query: &str, name: &str) -> f32 {
    let (query, name) = (unbrowsed(query), unbrowsed(name));
    let (q, n) = (norm(uncounted(query.trim_end_matches('…'))), norm(uncounted(name)));
    let q = q.strip_prefix("the ").unwrap_or(&q);
    let q = q.strip_suffix(" window").or_else(|| q.strip_suffix(" app")).unwrap_or(q);
    if q.is_empty() || n.is_empty() {
        return 0.0;
    }
    let bare = norm(uncounted(unhinted(name).unwrap_or(name)));
    let (qs, ns) = (q.replace(' ', ""), n.replace(' ', ""));
    let extra = ((n.len() as f32 - q.len() as f32) / 12.0).clamp(0.0, 10.0);
    if q == n {
        100.0
    } else if qs == ns || q == bare || qs == bare.replace(' ', "") || unhinted(query).is_some_and(|x| norm(x) == n) {
        98.0
    } else if n.starts_with(&format!("{q} ")) {
        84.0 - extra
    } else if query.trim().ends_with('…') && n.starts_with(q) {
        82.0 - extra
    } else if format!(" {n} ").contains(&format!(" {q} ")) {
        74.0 - extra
    } else {
        let nw: Vec<&str> = n.split(' ').collect();
        let qw = telling(q);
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

/// "(3) WhatsApp": how much is new, which changes all the time.
pub fn uncounted(title: &str) -> &str {
    let t = title.trim_start();
    match t.strip_prefix('(').and_then(|r| r.split_once(')')) {
        Some((n, rest)) if !n.is_empty() && n.trim_end_matches('+').chars().all(|c| c.is_ascii_digit()) => rest.trim_start(),
        _ => t,
    }
}

/// A name without how many there are of something, which changes by itself: "Inbox (3)", "2 new messages".
pub fn countless(name: &str) -> String {
    static COUNT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\(\d+\+?\)|\b\d+\+? (new|unread|more|notifications?|messages?)\b").expect("regex"));
    norm(&COUNT.replace_all(&name.to_lowercase(), "$1"))
}

/// The one of `all` that fits best, by its score and name. Two that fit about equally and are called differently can't be told apart, and
/// pressing either could be wrong: then their names are what comes back. So with two that only differ in what stands in brackets.
pub fn best<T>(least: f32, all: impl IntoIterator<Item = (f32, String, T)>) -> Result<Option<T>, Vec<String>> {
    let mut all: Vec<_> = all.into_iter().filter(|x| x.0 >= least).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let Some((top, first)) = all.first().map(|x| (x.0, x.1.clone())) else { return Ok(None) };
    if top < 100.0 {
        let mut names = vec![];
        for x in all.iter().take_while(|x| if top < SURE { x.0 > top - 3.0 } else { x.0 == top }) {
            if !names.iter().any(|n: &String| same_name(n, &x.1)) && (names.is_empty() || !same_name(&x.1, &first)) {
                names.push(x.1.clone());
            }
        }
        if names.len() > 1 {
            names.truncate(5);
            return Err(names);
        }
    }
    Ok(all.into_iter().next().map(|x| x.2))
}

/// The names that are nearest to what was asked for, for saying what there is instead: those that share the start of a word with it, else the first there are.
pub fn nearest<'a>(query: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let q = norm(query);
    let stems: Vec<String> = telling(&q).iter().map(|w| w.chars().take(4).collect()).collect();
    let mut all: Vec<(usize, &str)> = vec![];
    for n in names {
        if !n.is_empty() && !all.iter().any(|x| x.1 == n) {
            let has = norm(n);
            all.push((stems.iter().filter(|w| !w.is_empty() && has.contains(w.as_str())).count(), n));
        }
    }
    let some = all.iter().any(|x| x.0 > 0);
    all.retain(|x| !some || x.0 > 0);
    all.sort_by_key(|x| std::cmp::Reverse(x.0));
    all.into_iter().take(if some { 4 } else { 8 }).map(|x| x.1.chars().take(50).collect()).collect()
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
    let long = match d[1] { 2 if d[0].is_multiple_of(4) && (!d[0].is_multiple_of(100) || d[0].is_multiple_of(400)) => 29, 2 => 28, 4 | 6 | 9 | 11 => 30, _ => 31 };
    ((1000..10000).contains(&d[0]) && (1..13).contains(&d[1]) && (1..=long).contains(&d[2])).then_some(d)
}

/// Hours, minutes, and seconds if any are given.
pub type Clock = (u32, u32, Option<u32>);

/// A date, a time of the day or both: `2027-01-31`, `14:30`, `14:30:45`, `2:30 pm`, `2027-01-31T14:30`.
pub fn moment(s: &str) -> Option<(Option<[u32; 3]>, Option<Clock>)> {
    let s = s.trim().to_lowercase();
    if let Some(d) = date(&s) {
        return Some((Some(d), None));
    }
    let (day, clock) = match s.split_once(['t', ' ']).and_then(|(d, c)| Some((date(d)?, c))) { Some((d, c)) => (Some(d), c), None => (None, s.as_str()) };
    let (bare, late) = match (clock.strip_suffix("am"), clock.strip_suffix("pm")) { (Some(c), _) => (c, Some(false)), (_, Some(c)) => (c, Some(true)), _ => (clock, None) };
    let mut p = bare.trim().split(':').map(str::parse::<u32>);
    let (h, m) = (p.next()?.ok()?, match p.next() { Some(m) => m.ok()?, None if late.is_some() => 0, None => return None });
    let sec = p.next().transpose().ok()?;
    let h = match late { Some(l) if (1..13).contains(&h) => h % 12 + if l { 12 } else { 0 }, Some(_) => return None, None => h };
    (h < 24 && m < 60 && sec.is_none_or(|s| s < 60) && p.next().is_none()).then_some((day, Some((h, m, sec))))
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
    #[test]
    fn dates_and_times_as_they_are_given() {
        let m = super::moment;
        assert_eq!(m("2027-01-31"), Some((Some([2027, 1, 31]), None)));
        assert_eq!(m("14:30"), Some((None, Some((14, 30, None)))));
        assert_eq!(m("2:30 PM"), Some((None, Some((14, 30, None)))));
        assert_eq!(m("12 am"), Some((None, Some((0, 0, None)))));
        assert_eq!(m("2027-01-31T09:05"), Some((Some([2027, 1, 31]), Some((9, 5, None)))));
        assert_eq!(m("2027-01-31 9:05pm"), Some((Some([2027, 1, 31]), Some((21, 5, None)))));
        assert_eq!(m("14:30:45"), Some((None, Some((14, 30, Some(45))))));
        assert_eq!(m("2028-02-29"), Some((Some([2028, 2, 29]), None)));
        for no in ["31.1.2027", "4", "25:00", "13 pm", "at noon", "", "14:30:99", "14:30:45:1", "14:30:x", "2027-02-29", "2027-04-31"] {
            assert_eq!(m(no), None, "{no}");
        }
    }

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
    fn names_nearly_right() {
        for (q, n) in [("Generate a new key", "Generate key"), ("Generate a new SMTP key", "Generate SMTP key"), ("the Save button", "Save"), ("Send", "Send (Ctrl+Enter)"), ("Send", "Send message"), ("Pay", "Pay now"), ("Buy", "Buy now"), ("Setting", "Settings"), ("Play", "Play (k)"), ("Search", "Search mail"), ("Delete all", "Delete all messages"), ("Sign in", "Sign in with Google")] {
            assert!(score(q, n, "button") >= 45.0, "{q} / {n}: {}", score(q, n, "button"));
        }
        // What must never be pressed instead.
        for (q, n) in [("Delete", "Delete all"), ("Send", "Send later"), ("Reply", "Reply all"), ("Delete", "Delete account"), ("Delete", "Deleted items"), ("Send", "Sender"), ("Follow", "Following"), ("Follow", "Unfollow"), ("Save", "Save as…"), ("Accept", "Accept all"), ("Delete all completed items", "Delete all items"), ("Delete the old draft", "Delete draft"), ("Send email now", "Send now"), ("Delete all", "Delete"), ("Save", "Don't save"), ("Sign", "Sign out")] {
            assert!(score(q, n, "button") < 45.0, "{q} / {n}: {}", score(q, n, "button"));
        }
        let of = |q: &str, names: &[&str]| best(45.0, names.iter().map(|n| (score(q, n, "button"), n.to_string(), n.to_string())));
        assert_eq!(of("Add", &["Add to cart", "Add to list"]), Err(vec!["Add to cart".into(), "Add to list".into()]));
        assert_eq!(of("Add", &["Add", "Add to list"]), Ok(Some("Add".into())));
        assert_eq!(of("Add to", &["Add to cart", "Add to cart"]), Ok(Some("Add to cart".into())));
        assert_eq!(of("Nothing", &["Add"]), Ok(None));
        assert_eq!(nearest("Generate a key", ["Save", "Keys", "Generate"]), ["Keys", "Generate"]);
    }
    /// matching.js has these rules too, for pages: the same table is put to both.
    #[test]
    fn both_sides() {
        let text = include_str!("../../tests/matching.json");
        let t: Value = serde_json::from_str(text).unwrap();
        let js = rquickjs::Runtime::new().unwrap();
        let cx = rquickjs::Context::full(&js).unwrap();
        let theirs: String = cx.with(|ctx| {
            ctx.eval::<(), _>(include_str!("matching.js")).unwrap();
            ctx.globals().set("text", text).unwrap();
            ctx.eval(r#"const t = JSON.parse(text), m = __match; JSON.stringify({
                score: t.score.map(([q, n, r]) => m.score(q, n, r)),
                best: t.best.map(([q, names]) => { const b = m.best(45, names.map((n) => [m.score(q, n, "button"), n, n])); return b.ties ?? b.item ?? null; }),
                nearest: t.nearest.map(([q, names]) => m.nearest(q, names)),
                countless: t.countless.map(([a, b]) => m.countless(a) === m.countless(b)) })"#).unwrap()
        });
        let theirs: Value = serde_json::from_str(&theirs).unwrap();
        let rows = |k: &str| t[k].as_array().unwrap().iter().enumerate();
        let text = |v: &Value| v.as_str().unwrap().to_string();
        let list = |v: &Value| v.as_array().unwrap().iter().map(text).collect::<Vec<_>>();
        for (i, r) in rows("score") {
            let s = score(&text(&r[0]), &text(&r[1]), &text(&r[2]));
            assert_eq!(s >= 45.0, r[3] == true, "{r}: {s}");
            assert!((theirs["score"][i].as_f64().unwrap() - s as f64).abs() < 0.01, "{r}: {s} here, {} in pages", theirs["score"][i]);
        }
        for (i, r) in rows("best") {
            let q = text(&r[0]);
            let got = match best(45.0, list(&r[1]).into_iter().map(|n| (score(&q, &n, "button"), n.clone(), n))) {
                Ok(n) => serde_json::json!(n),
                Err(names) => serde_json::json!(names),
            };
            assert_eq!((&got, &theirs["best"][i]), (&r[2], &r[2]), "{r}");
        }
        for (i, r) in rows("nearest") {
            let names = list(&r[1]);
            let got = serde_json::json!(nearest(&text(&r[0]), names.iter().map(String::as_str)));
            assert_eq!((&got, &theirs["nearest"][i]), (&r[2], &r[2]), "{r}");
        }
        for (i, r) in rows("countless") {
            let same = countless(&text(&r[0])) == countless(&text(&r[1]));
            assert_eq!((same, &theirs["countless"][i]), (r[2] == true, &r[2]), "{r}");
        }
    }
    #[test]
    fn the_right_person() {
        let rows = ["Nadia Stone, Seen, ok, 9:12 PM", "Nadia🌵🎈☀️, Not seen, Stop it, at 11:47 PM"];
        let of = |q: &str| best(45.0, rows.iter().map(|n| (score(q, n, "listitem"), n.to_string(), *n)));
        assert_eq!(of("Nadia🌵🎈☀️"), Ok(Some(rows[1])));
        assert_eq!(of("Nadia Stone"), Ok(Some(rows[0])));
        assert_eq!(namesakes("Nadia", rows), ["Nadia Stone", "Nadia🌵🎈☀️"]);
        assert!(namesakes("Nadia Stone", rows).is_empty() && namesakes("Nadia🌵", rows).is_empty() && namesakes("Nadia", ["Nadia, a", "Nadia Stone"]).is_empty());
        // Two messages of one chat are no two people.
        assert!(namesakes("Nadia", ["Nadia🌵, Seen, one", "Nadia🌵, Seen, two"]).is_empty());
        let all: Vec<String> = ["Nadia Stone", "Nadia🌵🎈☀️", "Omar"].map(Into::into).to_vec();
        assert_eq!(open_instead(&["Nadia Stone – (1)", "Write a message..."], &all[1], &all).as_deref(), Some("Nadia Stone"));
        assert_eq!(open_instead(&["Omar – (1)"], &all[1], &all).as_deref(), Some("Omar"));
        for there in [["Nadia🌵🎈☀️ – (1)", "Write a message..."], ["Telegram", "Write a message..."], ["WhatsApp", "Type a message to Nadia🌵🎈☀️"], ["Nadia", ""]] {
            assert_eq!(open_instead(&there, &all[1], &all), None, "{there:?}");
        }
        assert_eq!(open_instead(&["Nadia Stone"], &all[0], &all), None);
    }
    #[test]
    fn numbers_in_titles() {
        let tabs = |t: &[&str]| t.iter().enumerate().map(|(i, t)| (t.to_string(), i)).collect::<Vec<_>>();
        assert_eq!(sole(2048, tabs(&["Mail", "2048 • Play"])), Some(1));
        assert_eq!(sole(7, tabs(&["Page 7", "Chapter 7"])), None);
        assert_eq!(sole(7, tabs(&["Mail (17)"])), None);
        assert!(browsed("Booking.com - Google Chrome") && !browsed("booking.com.txt - Text Editor"));
    }
    #[test]
    fn counts() {
        assert_eq!(countless("Inbox (3)"), countless("Inbox (41)"));
        assert_eq!(countless("2 new messages"), countless("5 new messages"));
        assert!(countless("Page 2") != countless("Page 3") && countless("Delete 1 file") != countless("Delete 20 files"));
    }
    #[test]
    fn titles() {
        for (q, n) in [("t3code", "T3 Code (Beta)"), ("T3 Code (Beta)", "T3 Code"), ("Home / X", "(5) Home / X"), ("(5) Home / X", "(6) Home / X"), ("2048 • Play the Free On…", "2048 • Play the Free Online Game"), ("Human Bench", "Human Benchmark - Chimp Test")] {
            assert!(title(q, n) >= 50.0, "{q} / {n}: {}", title(q, n));
        }
        assert!(title("Terminal", "Text Editor") < 50.0 && title("t3code", "Code") < 50.0);
        assert!(title("SMTP - Brevo - Google Chrome", "SMTP - Brevo") >= 98.0 && title("SMTP - Brevo - Firefox", "SMTP - Brevo") >= 98.0 && title("Google Chrome", "Inbox - Google Chrome") < 50.0);
        // The browser by the name it is told by, which isn't how it signs its windows.
        assert!(title("Inbox - Firefox", "Inbox") == 100.0 && title("Inbox — Mozilla Firefox", "Inbox") == 100.0);
        let w = serde_json::json!({"app": "Terminal", "title": "~/code", "pid": 7});
        assert!(window(&w, "Terminal", &[]) >= 98.0 && window(&w, "ptyxis", &[]) == 0.0 && window(&w, "ptyxis", &[(7, "ptyxis".into())]) >= 98.0);
        assert_eq!((uncounted("(12+) Inbox"), uncounted("(x) Inbox")), ("Inbox", "(x) Inbox"));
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
