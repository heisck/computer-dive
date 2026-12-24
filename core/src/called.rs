//! Whether they called us by name, anywhere in what they said and however it was misheard; and what they asked about when to listen.
//! A name is the one thing that needs no judging: whoever says it means us, so it must never be lost to a wrong verdict or a slow one.
use anyhow::Result;
use std::sync::Mutex;

/// What it answers to from the start; more come from `called`.
const NAMES: [&str; 4] = ["CK", "Dive", "Computer Dive", "Claude"];

pub struct Names(Mutex<Vec<String>>);

fn at() -> std::path::PathBuf {
    crate::paths::data().join("names.txt")
}

impl Names {
    pub fn load() -> Names {
        let own = std::fs::read_to_string(at()).unwrap_or_default();
        Names(Mutex::new(own.lines().map(str::trim).filter(|l| !l.is_empty()).map(Into::into).collect()))
    }

    pub fn add(&self, name: &str) -> Result<()> {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
        let mut own = self.0.lock().unwrap();
        if !name.is_empty() && !own.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            own.push(name);
            crate::brain::write_private(&at(), &own.join("\n"))?;
        }
        Ok(())
    }

    /// The one they use: their own choice, if they made one.
    pub fn usual(&self) -> String {
        self.0.lock().unwrap().last().cloned().unwrap_or_else(|| NAMES[0].into())
    }

    /// How many words of `text` are not the name, if it holds one.
    pub fn called(&self, text: &str) -> Option<usize> {
        let w = words(text);
        let own = self.0.lock().unwrap();
        NAMES.iter().copied().chain(own.iter().map(String::as_str)).find_map(|n| find(&w, n)).map(|n| w.len().saturating_sub(n))
    }
}

fn words(t: &str) -> Vec<String> {
    t.to_lowercase().replace('.', "").split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(Into::into).collect()
}

/// How many words the name takes up in `w`.
fn find(w: &[String], name: &str) -> Option<usize> {
    let n = words(name);
    let joined = n.concat();
    // Said letter by letter, it sounds like nothing else and counts wherever it stands.
    if (2..=3).contains(&joined.len()) && !joined.contains(['a', 'e', 'i', 'o', 'u', 'y']) {
        return (0..w.len()).find_map(|i| spelt(&w[i..], &joined)).or_else(|| (joined == "ck" && sick(w)).then_some(w.len()));
    }
    (0..w.len()).find(|&i| w[i..].starts_with(&n) && (n.len() > 1 || spoken_to(w, i))).map(|_| n.len())
}

/// How a letter may be written down when it is said.
fn sounds(c: char) -> &'static [&'static str] {
    match c {
        'c' => &["c", "see", "sea", "cee", "si", "sy", "ci", "ce", "sik", "sic", "g"],
        'k' => &["k", "kay", "kaye", "key", "ki", "ky", "kie", "kee", "cay", "skey"],
        't' => &["t", "tee", "tea", "ti"],
        'j' => &["j", "jay", "jai"],
        'd' => &["d", "dee", "di"],
        'b' => &["b", "bee", "be"],
        'p' => &["p", "pee", "pi"],
        'g' => &["g", "gee", "ji"],
        'm' => &["m", "em"],
        'n' => &["n", "en"],
        _ => &[],
    }
}

fn spelt(w: &[String], letters: &str) -> Option<usize> {
    // Written as one word: "siki", "sicky", "seekay", "gk".
    let one = |w: &str| {
        let w = w.replace("cky", "ky").replace("cki", "ki").replace("kk", "k");
        let mut rest = vec![w.as_str()];
        for c in letters.chars() {
            let own = c.to_string();
            rest = rest.iter().flat_map(|r| sounds(c).iter().copied().chain([own.as_str()]).filter_map(|s| r.strip_prefix(s))).collect();
        }
        rest.contains(&"")
    };
    // "seek", "sic" and the like are words of their own.
    let own = |w: &str| matches!(w, "seek" | "cek" | "sick" | "sik" | "seeky");
    if w.first().is_some_and(|w| w.len() >= letters.len() && w != "sikh" && !own(w) && one(w)) {
        return Some(1);
    }
    // Or as one for each letter. Two that are words of their own ("see key points") don't count.
    let n = letters.len();
    let each = w.len() >= n && letters.chars().zip(w).all(|(c, w)| w.len() == 1 && w.starts_with(c) || sounds(c).contains(&w.replace("ck", "k").as_str()));
    let plain = |w: &String| matches!(w.as_str(), "see" | "sea" | "key" | "be" | "bee" | "tea" | "pee" | "pi" | "em" | "en" | "di" | "si");
    (each && !w[..n].iter().all(plain)).then_some(n)
}

/// "Sick, sick, sick": nobody says only that.
fn sick(w: &[String]) -> bool {
    let bare: Vec<_> = w.iter().filter(|w| !HAIL.contains(&w.as_str())).collect();
    !bare.is_empty() && bare.iter().all(|w| matches!(w.as_str(), "sick" | "sik" | "sikh" | "seek"))
}

const HAIL: [&str; 20] = ["hey", "hi", "hello", "yo", "ok", "okay", "oh", "so", "please", "no", "yes", "wait", "stop", "said", "say", "listen", "you", "and", "but", "thanks"];

/// A name that is also a word, or that people talk about, counts where one is spoken to by it: at the start, after "hey", or last.
fn spoken_to(w: &[String], i: usize) -> bool {
    let before = i.checked_sub(1).map(|p| w[p].as_str());
    let after = w.get(i + 1).map(String::as_str);
    let about = matches!(after, Some("is" | "was" | "has" | "said" | "says" | "does" | "did" | "code" | "in" | "into" | "will" | "would" | "bar" | "and" | "or"));
    let hailed = before.is_none_or(|b| HAIL.contains(&b) || b == w[i]);
    let last = after.is_none() && !matches!(before, Some("to" | "a" | "the" | "with" | "from" | "about" | "for" | "of" | "by" | "in" | "on" | "use" | "using" | "open" | "and" | "or" | "than" | "deep" | "can" | "will"));
    // "Hey Dive", whatever follows; at the very start only if it isn't told about.
    hailed && (!about || before.is_some_and(|b| b == "hey")) || last
}

/// What they asked about when to listen. It was asked for a situation, so it ends with it unless they want it for good:
/// one that outlived its video once left them talking to nobody for two sessions.
#[derive(Default)]
pub struct Rule {
    pub text: String,
    /// Ends when nothing plays on the computer any more.
    pub quiet: bool,
}

fn kept() -> std::path::PathBuf {
    crate::paths::data().join("rule.txt")
}

impl Rule {
    pub fn load() -> Rule {
        // From when every rule was kept for good.
        let _ = std::fs::remove_file(crate::paths::data().join("listen.txt"));
        Rule { text: std::fs::read_to_string(kept()).unwrap_or_default().trim().into(), quiet: false }
    }

    pub fn new(text: &str, until: &str) -> Result<Rule> {
        crate::brain::write_private(&kept(), if until == "always" { text } else { "" })?;
        Ok(Rule { text: text.into(), quiet: until == "quiet" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(text: &str) -> bool {
        Names(Mutex::new(vec!["Jarvis".into()])).called(text).is_some()
    }

    #[test]
    fn called_by_name() {
        // As the recogniser really wrote them.
        for t in ["Hey Siki I am out wanted to minimize", "yo siki", "Siki", "Hey GK I'm talking to you", "sick skey", "I'm turning to you CK", "Jesus this speech to text model SACS CK open paint", "Hey I'm going to call you CK from now onwards", "C K open the door", "C.K. what time is it", "Hey Sicky", "see kay open YouTube", "Hey you CK is you I'm talking to", "seekay minimize this", "sick sick sick", "Hey sick", "Sikki", "last ten messages I sent to you Siki"] {
            assert!(is(t), "{t}");
        }
        for t in ["Claude I said I wanted to update T3 code", "I said Claude I want you to update", "Claude Claude can you hear me", "Hey Dive what's up", "Dive open YouTube", "computer dive stop", "Jarvis lights off", "open the door Claude"] {
            assert!(is(t), "{t}");
        }
    }

    #[test]
    fn not_called() {
        for t in ["I feel sick today", "he is sick of it", "can you see key points", "let's seek the truth", "Sidney came home", "open the socket", "Claude is down again", "I was talking to Claude", "they use Claude Code for it", "let's dive into it", "Dive in", "a deep dive", "the sky is blue", "I like basic things", "see you", "okay", "quickly", "Nicky and Vicky", "kick the ball", "the sick man", "sea kayak", "Can you investigate why my Wi Fi is slow", "skiing", "he said key"] {
            assert!(!is(t), "{t}");
        }
    }

    #[test]
    fn what_is_left() {
        let n = Names(Mutex::new(vec![]));
        assert_eq!(n.called("Hey CK"), Some(1));
        assert_eq!(n.called("C K open YouTube"), Some(2));
        assert_eq!(n.usual(), "CK");
    }
}
