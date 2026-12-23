//! Remembers how a request was carried out, so the same kind of request runs next time with no model at all.
//! Stored by names and words, never pixels. Anything unexpected during a replay hands the request to the model.
use crate::{matching, paths};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

static BOOK: LazyLock<Mutex<BTreeMap<String, Value>>> = LazyLock::new(|| {
    let t = std::fs::read_to_string(paths::data().join("skills.json")).unwrap_or_default();
    Mutex::new(serde_json::from_str(&t).unwrap_or_default())
});

const SLOT: &str = "{x}";

/// Words that make a request depend on what is on screen that day.
pub const FRESH: &[&str] = &["latest", "newest", "last", "this", "that", "it", "here", "current", "today", "cheapest", "best", "unread", "recent", "same", "again", "them", "his", "her", "other", "next", "first", "one", "ones", "too", "also", "more", "another", "both", "those", "these", "there", "then", "back", "now", "instead", "else", "tomorrow", "tonight"];

/// `page` is where the request began: steps that start on a page only make sense there.
pub fn learn(ask: &str, acts: &[Value], page: &str) {
    if let Some((k, steps)) = distil(ask, acts) {
        let anywhere = matches!(steps[0]["do"].as_str(), Some("open" | "system" | "window" | "screenshot"));
        let mut b = BOOK.lock().unwrap();
        b.insert(k, json!({"on": if anywhere { "" } else { page }, "steps": steps}));
        if let Ok(t) = serde_json::to_string_pretty(&*b) {
            let _ = crate::brain::write_private(&paths::data().join("skills.json"), &t);
        }
    }
}

/// It turned out to go wrong.
pub fn forget(ask: &str, acts: &[Value]) {
    if let Some((k, _)) = distil(ask, acts)
        && let mut b = BOOK.lock().unwrap()
        && b.remove(&k).is_some()
        && let Ok(t) = serde_json::to_string_pretty(&*b)
    {
        let _ = crate::brain::write_private(&paths::data().join("skills.json"), &t);
    }
}

/// The request with its variable part cut out, and the steps by name. None if it wouldn't be safe to repeat.
fn distil(ask: &str, acts: &[Value]) -> Option<(String, Vec<Value>)> {
    let q = matching::norm(&crate::intake::tidy(ask));
    if acts.is_empty() || acts.len() > 12 || q.split(' ').count() < 2 || q.split(' ').any(|w| FRESH.contains(&w)) {
        return None;
    }
    let mut key = q.clone();
    let mut steps = vec![];
    for x in acts {
        let (mut a, r) = (x["a"].clone(), x["r"].as_str().unwrap_or_default());
        let kind = a["do"].as_str().unwrap_or_default().to_string();
        if kind == "say" {
            continue;
        }
        // What was read has to be answered by the model; the rest depends on where the user happened to be, was made up for that one time, or on which
        // of several lookalikes was meant.
        if matches!(kind.as_str(), "read" | "back" | "forward" | "tab" | "wait" | "script" | "paste") || x["vague"] == true {
            return None;
        }
        if let Some(on) = a["on"].as_str().map(str::to_string)
            && (kind == "click" || kind == "type")
        {
            let name = r.split('"').nth(1).unwrap_or_default().to_string();
            // Links to content (a video title, an article) change; controls don't. Coordinates and lookalikes are unsafe.
            if on.contains(',') || r.contains("alike") || name.is_empty() && kind == "click" || r.starts_with("clicked link") && name.len() > 24 || name.len() > 40 {
                return None;
            }
            if on.trim_start_matches('d').parse::<u32>().is_ok() {
                if name.is_empty() {
                    return None;
                }
                a["on"] = name.into();
            }
        }
        // A tick box is remembered by the state it should end in; clicking again would undo it.
        for (end, on) in [("now ticked", true), ("now unticked", false)] {
            if r.ends_with(end) {
                a["set"] = on.into();
            }
        }
        if kind == "drag" || crate::gate::press(a["on"].as_str().unwrap_or_default()).is_some() {
            return None;
        }
        // Text the user dictated becomes the slot.
        if let Some(t) = a["text"].as_str().map(matching::norm).filter(|t| t.len() > 1 && kind == "type") {
            let padded = format!(" {key} ");
            if padded.contains(&format!(" {t} ")) && !key.contains(SLOT) {
                key = padded.replacen(&format!(" {t} "), &format!(" {SLOT} "), 1).trim().to_string();
                a["text"] = SLOT.into();
            } else if a["text"] != SLOT && !q.contains(&t) {
                // The model made this text up, so it may not suit next time.
                return None;
            }
        }
        steps.push(a);
    }
    (!steps.is_empty()).then_some((key, steps))
}

pub fn recall(ask: &str, page: &str) -> Option<Vec<Value>> {
    let said = crate::intake::tidy(ask);
    let q = matching::norm(&said);
    let b = BOOK.lock().unwrap();
    if let Some(v) = b.get(&q) {
        return here(v, page);
    }
    fit(&b, &said, page)
}

/// The steps, if they can start from this page.
fn here(v: &Value, page: &str) -> Option<Vec<Value>> {
    let on = v["on"].as_str()?;
    (on.is_empty() || on == page).then(|| v["steps"].as_array().cloned())?
}

fn fit(b: &BTreeMap<String, Value>, said: &str, page: &str) -> Option<Vec<Value>> {
    let q = matching::norm(said);
    let words: Vec<&str> = said.split_whitespace().collect();
    // The slot as the user said it, capitals and accents included.
    let raw = |pre: &str, x: &str| {
        (0..words.len()).filter(|&i| matching::norm(&words[..i].join(" ")) == pre.trim()).find_map(|i| (i + 1..=words.len()).map(|j| words[i..j].join(" ")).find(|t| matching::norm(t) == x))
    };
    b.iter().find_map(|(k, v)| {
        let (pre, post) = k.split_once(SLOT)?;
        if pre.len() + post.len() < 6 {
            return None;
        }
        let x = q.strip_prefix(pre)?.strip_suffix(post)?.trim();
        // A long filler usually means a different, bigger request.
        if x.is_empty() || x.split(' ').count() > 8 || x.contains(" and ") {
            return None;
        }
        let filler = raw(pre, x).map_or_else(|| x.to_string(), |t| t.trim_matches([',', '.', '"']).to_string());
        let mut steps = here(v, page)?;
        for s in &mut steps {
            if s["text"] == SLOT {
                s["text"] = filler.clone().into();
            }
        }
        Some(steps)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn step(a: Value, r: &str) -> Value {
        json!({"a": a, "r": r})
    }
    #[test]
    fn learns_a_pattern_with_a_slot() {
        let acts = [step(json!({"do": "open", "on": "wikipedia.org"}), "opened wikipedia.org"), step(json!({"do": "type", "on": "14", "text": "Accra", "enter": true}), "typed into \"Search Wikipedia\" and pressed Enter")];
        let (k, s) = distil("Look up Accra on Wikipedia, please", &acts).unwrap();
        assert_eq!(k, "look up {x} on wikipedia");
        assert_eq!(s[1]["on"], "Search Wikipedia");
        let b = BTreeMap::from([(k, json!({"on": "a.org/", "steps": s}))]);
        let r = fit(&b, "Look up Lake Volta on Wikipedia", "a.org/").unwrap();
        assert_eq!(r[1]["text"], "Lake Volta");
        assert!(fit(&b, "look up lake volta on youtube", "a.org/").is_none());
        assert!(fit(&b, "Look up Lake Volta on Wikipedia", "b.org/").is_none());
    }
    #[test]
    fn refuses_what_should_not_repeat() {
        let c = |a: Value, r: &str| distil("open the settings page", &[step(a, r)]);
        assert!(distil("play the latest video", &[step(json!({"do": "click", "on": "Play"}), "clicked button \"Play\"")]).is_none());
        assert!(c(json!({"do": "click", "on": "9"}), "clicked link \"I tried every phone of 2026 so you don't\"").is_none());
        assert!(c(json!({"do": "click", "on": "Delete"}), "clicked button \"Delete\"").is_none());
        assert!(c(json!({"do": "click", "on": "20,30"}), "clicked 20,30").is_none());
        assert!(c(json!({"do": "type", "on": "Title", "text": "My trip"}), "typed into \"Title\"").is_none());
        assert!(c(json!({"do": "click", "on": "9"}), "clicked button \"Settings\"").is_some());
        assert!(distil("the red one too", &[step(json!({"do": "click", "on": "9"}), "clicked button \"Add to basket\"")]).is_none());
        assert!(distil("add the red kettle", &[json!({"a": {"do": "click", "on": "9"}, "r": "clicked button \"Add to basket\"", "vague": true})]).is_none());
    }
}
