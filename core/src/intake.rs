//! Shortcuts: whole requests that can only mean one thing ("scroll down", "open youtube") run without waiting for a model.
//! Everything else, and everything that needs judgement, is the model's.
use crate::matching;
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

fn re(p: &str) -> Regex {
    Regex::new(&format!("(?i)^(?:{p})$")).expect("regex")
}

macro_rules! rx {
    ($n:ident, $p:expr) => {
        static $n: LazyLock<Regex> = LazyLock::new(|| re($p));
    };
}

rx!(POLITE, r"(?:(?:ok(?:ay)?|so|and|then|now|please|hey|alright|um+|uh+|just|also|next|can you|could you|would you|will you|i want you to|i need you to|let'?s|go ahead and)[, ]+)+(.+)");
rx!(TAIL, r"(.+?)[, ]+(?:please|for me|now|right now|real quick|quickly|thanks|thank you)");
rx!(YES, r"(?:yes|yeah|yep|confirm|do it|go ahead|approve|send it|yes[, ]+(?:please|do it|send it|go ahead|confirm))");
rx!(NO, r"(?:no|nope|don'?t|cancel|no[, ]+(?:don'?t|thanks|cancel))");
rx!(OPEN, r"(?:open|go to|launch|start|bring up|pull up|take me to|navigate to|visit)(?: up)? (?:the )?(.+?)(?: (?:in|on) (?:the |my )?browser)?");
rx!(SEARCH_ON, r"(?:search|look up|find)(?: for)? (.+?) (?:on|in) (youtube|google|wikipedia|github|amazon|google maps|maps|reddit)");
rx!(SITE_SEARCH, r"(?:search|go to|open) (youtube|google|wikipedia|github|amazon|google maps|maps|reddit)(?: and search)? for (.+)");
rx!(SEARCH, r"(?:search|search for|google) (.+)");
rx!(CLICK, r"(?:click|press|tap|hit|select|choose|push|click on|tap on|press on)(?: on)? (?:the )?(.+)");
rx!(TYPE, r"type (?:in )?(.+?)(?:[, ]+(?:and |then )?(?:press|hit) (enter|return))?");
rx!(KEY, r"(?:press|hit) (?:the )?(enter|return|escape|tab|space|backspace|delete|(?:up|down|left|right)(?: arrow)?|page (?:up|down)|home|end|f\d{1,2}|(?:control|ctrl|alt|shift|super|command)[ +].+?)(?: key)?");
rx!(SCROLL, r"scroll(?: (?:the page|it))?(?: (down|up))?(?: (?:to the )?(top|bottom|end))?(?: (a (?:little bit|tiny bit|little|bit|lot)|more|again|further))?");
rx!(GO_UP, r"go (?:back )?(up|down)(?: (?:the page|again|a (?:little|bit|little bit)))?");
rx!(SHOT, r"(?:take|grab|capture)(?: a| the)? (?:screen ?shot|picture of (?:the|my) screen)");
rx!(BACK, r"(?:go )?(back|forward)(?: (?:a|one) page)?");
rx!(TABS, r"(?:open )?(?:a )?(new|close)(?: the| this| that)? tab|(?:switch|go) to (?:the )?(.+?) tab");
rx!(RELOAD, r"(?:reload|refresh)(?: (?:the|this) page)?");
rx!(WINDOW, r"(minimi[sz]e|maximi[sz]e|restore|cent(?:er|re)|full ?screen)(?: (?:the |this |that |my )?(.*?))?(?: window)?|make (?:the |this |that |my )?(.*?)(?: window)? (full ?screen|bigger|larger|smaller)|(close) (?:the |this |that |my )?(?:(.+?) )?window");
rx!(PLACE, r"(?:put|move|place|bring|snap|send) (?:the |this |that |my )?(.*?)(?: window)?(?: (?:in|on|to|at|into))?(?: the)? (middle|cent(?:er|re)|(?:top|bottom)[ -](?:left|right)|left|right|top|bottom)(?: (?:side|half|corner|part))?(?: (?:of|on) (?:the |my )?(?:screen|desktop|laptop))?");
rx!(SWITCH_ON, r"(?:turn|switch) (?:(on|off) (?:the |my )?(wi-?fi|bluetooth|dark mode|do not disturb|night light|airplane mode)|(?:the |my )?(wi-?fi|bluetooth|dark mode|do not disturb|night light|airplane mode) (on|off))|(?:(enable|disable) (?:the |my )?(wi-?fi|bluetooth|dark mode|do not disturb|night light|airplane mode))");
rx!(LEVEL, r"(?:turn |set |put |make )?(?:the |my )?(volume|sound|brightness|screen)(?: to| at)? (up|down|\d{1,3}) ?(?:%|percent)?|(?:turn )(up|down) (?:the |my )?(volume|sound|brightness|screen)");
rx!(PAGE, r"(?:open|show|go to|take me to|bring up)(?: me)? (?:the |my )?(.+?) (?:settings|section|panel)(?: page)?|(?:open|go to) (?:the )?settings(?: (?:for|of) (?:the |my )?(.+))?");
rx!(LOCK, r"lock (?:the |my )?(?:screen|computer|laptop|pc)");
rx!(PLAY, r"(?:play|watch) (?:the )?((?:first|second|third|fourth|last|top) (?:video|result|one|song|link))");
rx!(MEDIA, r"(play|pause|resume|mute|unmute)(?: (?:the |this )?(?:video|music|song|it|audio))?");
rx!(SEEK, r"(?:skip|jump|go|fast forward|rewind)(?: (ahead|forward|back|backwards?))?(?: by)? (\d+|ten|five|thirty) sec(?:ond)?s?(?: (ahead|forward|back|backwards?))?");
rx!(REPLAYED, r"(?:jump|go|skip|take me|seek)(?: to)? (?:the )?most (?:replayed|watched|viewed)(?: (?:part|moment|section|bit))?");
rx!(ZOOM, r"zoom (in|out)|(?:reset|normal) zoom");
rx!(TABS_ALL, r"close (?:(?:all|every|each)(?: of)? )?(?:(?:the|my|these|those) )?(?:open )?(.+? )?tabs?(?: (?:i have |that are |i've got )?open)?");
rx!(CLEAR, r"(?:clear|erase|remove)(?: (?:the|all|my|all the|your))? (?:drawings?|screen|board|ink|annotations?|highlights?)");

#[derive(Debug, PartialEq)]
pub enum Say {
    Yes,
    No,
    Clear,
    /// Actions that need no model. `check` = only valid if this target is clearly on screen now.
    Do { actions: Vec<Value>, check: Option<String> },
    Ask,
}

/// Strips fillers: "okay so can you open youtube please" → "open youtube".
pub fn tidy(t: &str) -> String {
    let mut t = t.trim().trim_end_matches(['.', '!', '?', ',', ';']).trim().to_string();
    for _ in 0..3 {
        if let Some(c) = POLITE.captures(&t) {
            t = c[1].to_string();
        }
        if let Some(c) = TAIL.captures(&t) {
            t = c[1].to_string();
        }
    }
    t
}

fn search_url(site: &str, q: &str) -> String {
    let e = matching::encode(q);
    match site.to_lowercase().as_str() {
        "youtube" => format!("https://www.youtube.com/results?search_query={e}"),
        "wikipedia" => format!("https://en.wikipedia.org/w/index.php?search={e}"),
        "github" => format!("https://github.com/search?q={e}"),
        "amazon" => format!("https://www.amazon.com/s?k={e}"),
        "google maps" | "maps" => format!("https://www.google.com/maps/search/{e}"),
        "reddit" => format!("https://www.reddit.com/search/?q={e}"),
        _ => format!("https://www.google.com/search?q={e}"),
    }
}

/// "open youtube, search for lofi and play the first video" → one list of actions, if every piece is a plain command.
fn chain(t: &str, media: bool, app: &dyn Fn(&str) -> bool) -> Option<Say> {
    static CUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:,\s*(?:and\s+)?(?:then\s+)?|\s+and\s+(?:then\s+)?|\s+then\s+)").expect("regex"));
    static VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:open|go|launch|visit|search|look up|find|google|click|press|tap|hit|select|choose|type|scroll|play|watch|pause|mute|unmute|skip|jump|zoom|reload|refresh|close|switch)\b").expect("regex")
    });
    let (mut parts, mut from) = (vec![], 0);
    for m in CUT.find_iter(t) {
        if VERB.is_match(&t[m.end()..]) {
            parts.push(&t[from..m.start()]);
            from = m.end();
        }
    }
    parts.push(&t[from..]);
    if !(2..=6).contains(&parts.len()) {
        return None;
    }
    let (mut all, mut first): (Vec<Value>, _) = (vec![], None);
    for (i, p) in parts.iter().enumerate() {
        let p = tidy(p);
        // Searching a site just opened: go straight to its results.
        if let (Some(c), Some(site)) = (SEARCH.captures(&p), all.last().filter(|a| a["do"] == "open").and_then(|a| a["on"].as_str()).map(|o| o.trim_end_matches(".com").to_lowercase()))
            && ["youtube", "google", "wikipedia", "github", "amazon", "google maps", "maps", "reddit"].contains(&site.as_str())
        {
            *all.last_mut()? = json!({"do": "open", "on": search_url(&site, c[1].trim_start_matches("for "))});
            continue;
        }
        let Say::Do { actions, check } = read(&p, media, app) else { return None };
        if i == 0 {
            first = check;
        }
        all.extend(actions);
    }
    Some(Say::Do { actions: all, check: first })
}

/// `media` = a video is on the page, so "play" is about it.
pub fn read(text: &str, media: bool, app: &dyn Fn(&str) -> bool) -> Say {
    let t = tidy(text);
    let one = |a: Value| Say::Do { actions: vec![a], check: None };
    if t.is_empty() {
        return Say::Ask;
    }
    if YES.is_match(&t) {
        return Say::Yes;
    }
    if NO.is_match(&t) {
        return Say::No;
    }
    if CLEAR.is_match(&t) {
        return Say::Clear;
    }
    // Two instructions in one sentence, or a condition: the model plans those.
    let joined = matching::norm(&t);
    let compound = [" and ", " then ", " after ", " when ", " until ", " if ", " but ", " because "].iter().any(|w| format!(" {joined} ").contains(w));
    if let Some(c) = REPLAYED.captures(&t).map(|_| ()) {
        let () = c;
        return one(json!({"do": "media", "op": "most_replayed"}));
    }
    let condition = [" after ", " when ", " until ", " if ", " but ", " because "].iter().any(|w| format!(" {joined} ").contains(w));
    let typed = TYPE.captures(&t);
    if !condition
        && !typed.as_ref().is_some_and(|c| c.get(2).is_some())
        && let Some(c) = chain(&t, media, app)
    {
        // "type fish and open a window": only the model can tell the text from the next command.
        return if typed.is_some() { Say::Ask } else { c };
    }
    // "cats and dogs" is one thing; "cats and tell me which…" is more than a search.
    let pair = !condition && !joined.contains(" then ") && joined.rsplit_once(" and ").is_some_and(|(_, t)| t.split(' ').count() <= 2);
    let compound = compound && !pair;
    if !compound && let Some(c) = SITE_SEARCH.captures(&t) {
        return one(json!({"do": "open", "on": search_url(&c[1], &c[2])}));
    }
    if compound && !TYPE.is_match(&t) {
        return Say::Ask;
    }
    if let Some(c) = SEARCH_ON.captures(&t) {
        return one(json!({"do": "open", "on": search_url(&c[2], &c[1])}));
    }
    if let Some(c) = TABS.captures(&t) {
        return one(json!({"do": "tab", "on": c.get(1).or(c.get(2)).map_or("new", |m| m.as_str()).to_lowercase()}));
    }
    if let Some(c) = TABS_ALL.captures(&t).filter(|_| [" tabs ", " every ", " each "].iter().any(|w| format!(" {joined} ").contains(w))) {
        let which = c.get(1).map_or("", |m| m.as_str().trim()).to_lowercase();
        let all = [" all ", " every ", " each "].iter().any(|w| format!(" {joined} ").contains(w));
        // "close the tabs about my trip": which ones is for the model to say.
        return match which.as_str() {
            "" if all => one(json!({"do": "tab", "op": "close", "on": "all"})),
            "other" | "the other" => one(json!({"do": "tab", "op": "close", "on": "others"})),
            w if !w.is_empty() && w.split(' ').count() <= 2 && !["old", "extra", "first", "last", "two", "three", "few", "unused", "duplicate"].iter().any(|x| w.contains(x)) => one(json!({"do": "tab", "op": "close", "on": w})),
            _ => Say::Ask,
        };
    }
    if RELOAD.is_match(&t) {
        return one(json!({"do": "key", "text": "F5"}));
    }
    if let Some(c) = BACK.captures(&t) {
        return one(json!({"do": c[1].to_lowercase()}));
    }
    if let Some(c) = GO_UP.captures(&t) {
        return one(json!({"do": "scroll", "by": if c[1].eq_ignore_ascii_case("up") { -1.0 } else { 1.0 }}));
    }
    if SHOT.is_match(&t) {
        return one(json!({"do": "screenshot"}));
    }
    if let Some(c) = SCROLL.captures(&t) {
        let to = c.get(2).map(|m| if m.as_str().eq_ignore_ascii_case("top") { "top" } else { "bottom" });
        let mut by = match c.get(3).map(|m| m.as_str().to_lowercase()).as_deref() {
            Some("a little" | "a bit" | "a tiny bit" | "a little bit") => 0.4,
            Some("a lot") => 3.0,
            _ => 1.0,
        };
        if c.get(1).is_some_and(|m| m.as_str().eq_ignore_ascii_case("up")) {
            by = -by;
        }
        return one(match to {
            Some(t) => json!({"do": "scroll", "to": t}),
            None => json!({"do": "scroll", "by": by}),
        });
    }
    if let Some(a) = machine(&t) {
        return one(a);
    }
    if let Some(c) = PLAY.captures(&t) {
        return Say::Do { actions: vec![json!({"do": "click", "on": c[1].to_lowercase()})], check: Some(c[1].to_lowercase()) };
    }
    if media {
        if let Some(c) = MEDIA.captures(&t) {
            let op = c[1].to_lowercase();
            return one(json!({"do": "media", "op": if op == "resume" { "play" } else { op.as_str() }}));
        }
        if let Some(c) = SEEK.captures(&t) {
            let n = match c[2].to_lowercase().as_str() {
                "five" => "5".into(),
                "ten" => "10".into(),
                "thirty" => "30".into(),
                n => n.to_string(),
            };
            let back = t.to_lowercase().contains("back") || t.to_lowercase().starts_with("rewind");
            return one(json!({"do": "media", "op": "seek", "to": format!("{}{n}", if back { "-" } else { "+" })}));
        }
    }
    if let Some(c) = ZOOM.captures(&t) {
        let k = match c.get(1).map(|m| m.as_str().to_lowercase()).as_deref() {
            Some("in") => "ctrl++",
            Some(_) => "ctrl+-",
            None => "ctrl+0",
        };
        return one(json!({"do": "key", "text": k}));
    }
    if let Some(c) = KEY.captures(&t) {
        let k = c[1].to_lowercase().replace(" arrow", "").replace("control", "ctrl").replace("page ", "page");
        let k = k.split([' ', '+']).filter(|x| !x.is_empty() && *x != "plus").collect::<Vec<_>>().join("+");
        if crate::keys::parse(&k).is_ok() {
            return one(json!({"do": "key", "text": k}));
        }
    }
    if let Some(c) = OPEN.captures(&t) {
        let what = c[1].trim();
        let addr = what.replace(" dot ", ".");
        if matching::url(&addr).is_some() || matching::site(what).is_some() || app(what) {
            return one(json!({"do": "open", "on": addr}));
        }
        // "open settings menu", "open the first video": maybe something on this page.
        if what.split(' ').count() <= 5 {
            return Say::Do { actions: vec![json!({"do": "click", "on": what})], check: Some(what.into()) };
        }
    }
    if let Some(c) = CLICK.captures(&t)
        && c[1].split(' ').count() <= 7
    {
        return Say::Do { actions: vec![json!({"do": "click", "on": c[1].to_string()})], check: Some(c[1].to_string()) };
    }
    if let Some(c) = TYPE.captures(&t) {
        let low = c[1].to_lowercase();
        // "type my address", "type a poem about…", "type it in the title": needs thought.
        let vague = ["my ", "a ", "an ", "the ", "some ", "it ", "that ", "this ", "something"].iter().any(|w| low.starts_with(w)) || low.contains(" in the ") || low.contains(" into ");
        if !vague {
            return one(json!({"do": "type", "text": c[1].to_string(), "enter": c.get(2).is_some(), "append": true}));
        }
    }
    if let Some(c) = SEARCH.captures(&t)
        && c[1].split(' ').count() <= 10
        && !for_the_model(&c[1])
    {
        return Say::Do { actions: vec![json!({"do": "type", "on": "search", "text": c[1].trim_start_matches("for ").to_string(), "enter": true})], check: Some("search".into()) };
    }
    Say::Ask
}

/// Windows, settings and levels.
fn machine(t: &str) -> Option<Value> {
    let at = |c: &regex::Captures, i: &[usize]| i.iter().find_map(|&i| c.get(i)).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
    // "it", "this": the window in use.
    let which = |n: String| if ["", "it", "this", "that", "window", "this one", "everything here"].contains(&n.trim()) { String::new() } else { n };
    if let Some(c) = WINDOW.captures(t) {
        let op = at(&c, &[1, 4, 5]);
        let op = match op.as_str() {
            o if o.starts_with("min") => "minimize",
            o if o.starts_with("max") => "maximize",
            o if o.starts_with("cent") => "center",
            o if o.starts_with("full") => "fullscreen",
            "bigger" | "larger" => "larger",
            "smaller" => "smaller",
            "restore" => "restore",
            _ => "close",
        };
        // "minimize my spending" is not about a window; a name is checked against the open ones when it runs.
        return Some(json!({"do": "window", "op": op, "on": which(at(&c, &[2, 3, 6]))}));
    }
    if let Some(c) = PLACE.captures(t) {
        let to = at(&c, &[2]).replace(' ', "-");
        let to = if to == "middle" || to.starts_with("cent") { "center".into() } else { to };
        return Some(json!({"do": "window", "op": to, "on": which(at(&c, &[1]))}));
    }
    if let Some(c) = SWITCH_ON.captures(t) {
        let to = match at(&c, &[1, 4, 5]).as_str() {
            "on" | "enable" => "on",
            _ => "off",
        };
        let what = at(&c, &[2, 3, 6]).replace("wi-fi", "wifi").replace(' ', "_");
        return Some(json!({"do": "system", "op": what, "to": to}));
    }
    if let Some(c) = LEVEL.captures(t) {
        let what = if matches!(at(&c, &[1, 4]).as_str(), "volume" | "sound") { "volume" } else { "brightness" };
        return Some(json!({"do": "system", "op": what, "to": at(&c, &[2, 3])}));
    }
    if let Some(c) = PAGE.captures(t) {
        let p = at(&c, &[1, 2]);
        if p.is_empty() || crate::system::panel(&p).is_some() {
            return Some(json!({"do": "system", "op": "settings", "to": p}));
        }
    }
    LOCK.is_match(t).then(|| json!({"do": "system", "op": "lock"}))
}

fn for_the_model(q: &str) -> bool {
    let q = q.to_lowercase();
    ["his ", "her ", "their ", "its ", "that ", "this ", "it", "cheapest", "best"].iter().any(|w| q.starts_with(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(t: &str) -> Say {
        read(t, false, &|a| a.eq_ignore_ascii_case("text editor"))
    }
    fn act(t: &str) -> Value {
        match r(t) {
            Say::Do { actions, .. } => actions[0].clone(),
            x => panic!("{t}: {x:?}"),
        }
    }
    #[test]
    fn instant_commands() {
        assert_eq!(act("Okay, so can you open YouTube please?"), json!({"do": "open", "on": "YouTube"}));
        assert_eq!(act("open text editor")["on"], "text editor");
        assert_eq!(act("search for lofi beats on youtube")["on"], "https://www.youtube.com/results?search_query=lofi+beats");
        assert_eq!(act("search youtube for cats")["on"], "https://www.youtube.com/results?search_query=cats");
        assert_eq!(act("scroll down a bit"), json!({"do": "scroll", "by": 0.4}));
        assert_eq!(act("Scroll down a little bit"), json!({"do": "scroll", "by": 0.4}));
        assert_eq!(act("Search for cats and dogs"), json!({"do": "type", "on": "search", "text": "cats and dogs", "enter": true}));
        assert_eq!(act("go back up"), json!({"do": "scroll", "by": -1.0}));
        assert_eq!(act("take a screenshot"), json!({"do": "screenshot"}));
        assert_eq!(act("scroll up"), json!({"do": "scroll", "by": -1.0}));
        assert_eq!(act("scroll to the bottom"), json!({"do": "scroll", "to": "bottom"}));
        assert_eq!(act("click the subscribe button")["on"], "subscribe button");
        assert_eq!(act("press enter")["text"], "enter");
        assert_eq!(act("press control shift t")["text"], "ctrl+shift+t");
        assert_eq!(act("type hello world and press enter"), json!({"do": "type", "text": "hello world", "enter": true, "append": true}));
        assert_eq!(act("jump to the most replayed part")["op"], "most_replayed");
        assert_eq!(act("go back"), json!({"do": "back"}));
        assert_eq!(act("close this tab"), json!({"do": "tab", "on": "close"}));
    }
    #[test]
    fn windows_and_settings() {
        let w = |op: &str, on: &str| json!({"do": "window", "op": op, "on": on});
        let s = |op: &str, to: &str| json!({"do": "system", "op": op, "to": to});
        for (t, a) in [
            ("minimize this window", w("minimize", "")),
            ("Minimise Chrome", w("minimize", "chrome")),
            ("maximize it", w("maximize", "")),
            ("put this window in the middle of the screen", w("center", "")),
            ("move the text editor window to the left half", w("left", "text editor")),
            ("put it in the top right corner", w("top-right", "")),
            ("center it", w("center", "")),
            ("make this window full screen", w("fullscreen", "")),
            ("close this window", w("close", "")),
            ("close the text editor window", w("close", "text editor")),
            ("turn on bluetooth", s("bluetooth", "on")),
            ("turn my wi-fi off", s("wifi", "off")),
            ("enable dark mode", s("dark_mode", "on")),
            ("volume up", s("volume", "up")),
            ("set the volume to 40 percent", s("volume", "40")),
            ("turn down the brightness", s("brightness", "down")),
            ("open my wifi section", s("settings", "wifi")),
            ("open bluetooth settings", s("settings", "bluetooth")),
            ("open settings", s("settings", "")),
        ] {
            assert_eq!(act(t), a, "{t}");
        }
        for t in ["put a circle around the send button", "move the file to the downloads folder", "open the account settings"] {
            assert!(!matches!(r(t), Say::Do { actions, .. } if ["window", "system"].contains(&actions[0]["do"].as_str().unwrap())), "{t}");
        }
    }
    #[test]
    fn plain_chains_need_no_model() {
        let all = |t: &str| match r(t) {
            Say::Do { actions, .. } => actions,
            x => panic!("{t}: {x:?}"),
        };
        let lofi = json!({"do": "open", "on": "https://www.youtube.com/results?search_query=lofi+beats"});
        assert_eq!(all("open youtube, search for lofi beats and play the first video"), [lofi.clone(), json!({"do": "click", "on": "first video"})]);
        assert_eq!(all("Go to YouTube and then search for lofi beats"), [lofi]);
        assert_eq!(all("open wikipedia and scroll down").len(), 2);
        assert_eq!(all("search youtube for salt and pepper").len(), 1);
        for t in ["open youtube and find the video my brother sent", "type hello and click send", "search youtube for cats and tell me the best one", "open youtube and if it is slow close it"] {
            assert_eq!(r(t), Say::Ask, "{t}");
        }
    }
    #[test]
    fn many_tabs_close_at_once() {
        let close = |t: &str| match read(t, false, &|_| false) {
            Say::Do { actions, .. } if actions.len() == 1 && actions[0]["op"] == "close" => actions[0]["on"].as_str().map(str::to_string),
            _ => None,
        };
        for (t, on) in [("close all my YouTube tabs", "youtube"), ("Close the youtube tabs.", "youtube"), ("can you close every tab", "all"), ("close all the tabs", "all"), ("close all other tabs", "others"), ("close the other tabs", "others")] {
            assert_eq!(close(t).as_deref(), Some(on), "{t}");
        }
        for t in ["close the tabs", "close this tab", "close the old tabs", "close all tabs except gmail", "close the two tabs about my trip"] {
            assert_eq!(close(t), None, "{t}");
        }
    }

    #[test]
    fn pause_is_for_the_video() {
        assert_eq!(read("pause", true, &|_| false), Say::Do { actions: vec![json!({"do": "media", "op": "pause"})], check: None });
    }
    #[test]
    fn harder_things_go_to_the_model() {
        for t in ["open gmail and reply to the last email from Ama", "find the cheapest flight to Accra", "type a poem about rain", "draw a blue circle around the subscribe button", "write hi in green", "what does this error mean", "no, the other channel", "stop", "no no no", "hold on", "I was at the market yesterday"] {
            assert_eq!(r(t), Say::Ask, "{t}");
        }
    }
}
