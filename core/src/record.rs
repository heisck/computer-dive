//! What happened, line by line, kept on this computer so that a session that went wrong can be read afterwards: what was heard and how it was
//! judged, what the model was told, thought and wrote, every step and its result, and what the user was shown.
//! `scripts/session.py` makes it readable. What each step took and what failed is also summed up, in a file per session that is kept for good and
//! holds only numbers and the names of steps.
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{OnceLock, mpsc};
use std::time::{Instant, SystemTime};

/// Sessions kept, and how long one may get.
const KEEP: usize = 20;
const MOST: usize = 60 << 20;
const EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// Shorter steps are only summed up: a program that plays a game takes many a second.
const LINE_FROM: f64 = 5.0;

/// For the sums: how long a step took, that one failed, or what a model read and wrote.
enum Sum {
    Took(String, f64),
    Failed(String),
    Tokens(String, [u64; 4]),
}

#[derive(Default)]
struct Sums {
    took: BTreeMap<String, Vec<f64>>,
    failed: BTreeMap<String, u64>,
    tokens: BTreeMap<String, (u64, [u64; 4])>,
}

/// As many of a kind are kept to tell the middle one; a game can take thousands of steps.
const SAMPLES: usize = 20_000;
/// What a model reads and writes, as Claude's usage has it: new, put in the cache, read from the cache, written.
const USAGE: [&str; 4] = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"];

impl Sums {
    fn add(&mut self, s: Sum) {
        match s {
            Sum::Took(step, ms) => {
                let all = self.took.entry(step).or_default();
                if all.len() < SAMPLES {
                    all.push(ms);
                }
            }
            Sum::Failed(step) => *self.failed.entry(step).or_default() += 1,
            Sum::Tokens(who, n) => {
                let t = self.tokens.entry(who).or_default();
                t.0 += 1;
                t.1.iter_mut().zip(n).for_each(|(a, b)| *a += b);
            }
        }
    }

    fn told(&self) -> Value {
        let took: serde_json::Map<String, Value> = self
            .took
            .iter()
            .map(|(k, v)| {
                let mut v = v.clone();
                v.sort_by(f64::total_cmp);
                let at = |p: f64| tenth(v[((v.len() - 1) as f64 * p).round() as usize]);
                (k.clone(), json!({"n": v.len(), "median": at(0.5), "p95": at(0.95), "most": at(1.0), "total": tenth(v.iter().sum())}))
            })
            .collect();
        let tokens: serde_json::Map<String, Value> = self.tokens.iter().map(|(k, (n, t))| (k.clone(), json!({"calls": n, "new": t[0], "cached": t[1], "read_again": t[2], "wrote": t[3]}))).collect();
        json!({"took_ms": took, "failed": self.failed, "tokens": tokens})
    }
}

fn tenth(ms: f64) -> f64 {
    (ms * 10.0).round() / 10.0
}

struct Log {
    tx: mpsc::Sender<(Option<String>, Option<Sum>)>,
    began: Instant,
    /// Whole screens too, which hold whatever the user had open.
    screens: bool,
}

static LOG: OnceLock<Option<Log>> = OnceLock::new();

pub fn folder() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
    base.join("computer-dive/sessions")
}

/// Local time, as `2026-12-22_22-13-05`.
fn stamp() -> String {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs() as libc::time_t;
    // SAFETY: both point to values of ours that live through the call.
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut t);
        t
    };
    format!("{}-{:02}-{:02}_{:02}-{:02}-{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec)
}

/// Begins the log of this session. `DIVE_LOG=off` keeps none, `DIVE_LOG=full` keeps the text of whole screens as well.
pub fn start() -> Option<PathBuf> {
    let how = std::env::var("DIVE_LOG").unwrap_or_default();
    let open = || -> std::io::Result<(std::fs::File, PathBuf, PathBuf)> {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
        let dir = folder();
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        let mut old: Vec<_> = std::fs::read_dir(&dir)?.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")).collect();
        old.sort();
        for f in old.iter().rev().skip(KEEP - 1) {
            let _ = std::fs::remove_file(f);
        }
        let sums = dir.with_file_name("sums");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&sums)?;
        let name = stamp();
        let path = dir.join(format!("{name}.jsonl"));
        Ok((std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(&path)?, path, sums.join(format!("{name}.json"))))
    };
    let (mut file, path, sums) = match how.as_str() {
        "off" => {
            let _ = LOG.set(None);
            return None;
        }
        _ => match open() {
            Ok(f) => f,
            Err(e) => {
                eprintln!("dive: no session log: {}: {e}", folder().display());
                let _ = LOG.set(None);
                return None;
            }
        },
    };
    let (tx, rx) = mpsc::channel::<(Option<String>, Option<Sum>)>();
    // On a thread of its own, so that nothing ever waits for the disk.
    std::thread::spawn(move || {
        let (mut size, mut all, mut new, mut wrote) = (0, Sums::default(), false, Instant::now());
        loop {
            // The sums are written as it goes, so that a session that is killed has them too.
            match rx.recv_timeout(EVERY) {
                Ok((line, sum)) => {
                    if let Some(l) = line.filter(|l| size + l.len() <= MOST) {
                        size += l.len();
                        let _ = file.write_all(l.as_bytes());
                    }
                    if let Some(s) = sum {
                        all.add(s);
                        new = true;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
            if new && wrote.elapsed() >= EVERY {
                let _ = crate::brain::write_private(&sums, &all.told().to_string());
                (new, wrote) = (false, Instant::now());
            }
        }
    });
    let _ = LOG.set(Some(Log { tx, began: Instant::now(), screens: how == "full" }));
    Some(path)
}

/// Quoted screens and pages, down to their first line and length.
fn brief(t: &str) -> String {
    let (mut out, mut rest) = (String::new(), t);
    while let Some((i, tag)) = ["screen", "page"].iter().filter_map(|k| Some((rest.find(&format!("<{k}>"))?, *k))).min() {
        let inner = i + tag.len() + 2;
        let end = rest[inner..].find(&format!("</{tag}>")).map_or(rest.len(), |e| inner + e);
        let body = rest[inner..end].trim();
        out += &rest[..inner];
        out += &format!("{} … {} lines", body.lines().next().unwrap_or_default().chars().take(160).collect::<String>(), body.lines().count());
        rest = &rest[end..];
    }
    out + rest
}

fn tidy(v: &mut Value, screens: bool) {
    match v {
        Value::String(t) => {
            if !screens && (t.contains("<screen>") || t.contains("<page>")) {
                *t = brief(t);
            }
            if t.len() > 20_000 {
                t.truncate(t.floor_char_boundary(20_000));
                t.push('…');
            }
        }
        // Pictures are of no use here and large.
        Value::Object(o) if o.get("type").is_some_and(|t| t == "image") => *v = json!("(picture)"),
        Value::Object(o) => o.values_mut().for_each(|v| tidy(v, screens)),
        Value::Array(a) => a.iter_mut().for_each(|v| tidy(v, screens)),
        _ => {}
    }
}

/// Notes something that happened. `from` is the part it comes from.
pub fn add(from: &str, mut what: Value) {
    let Some(Some(l)) = LOG.get() else { return };
    tidy(&mut what, l.screens);
    let _ = l.tx.send((Some(l.line(from, &what)), None));
}

impl Log {
    fn line(&self, from: &str, what: &Value) -> String {
        format!("{}\n", json!({"ms": self.began.elapsed().as_millis() as u64, "from": from, "what": what}))
    }
}

/// Notes how long a step took, in ms. `more`: what helps to tell this one from others.
pub fn took(step: &str, ms: f64, mut more: Value) {
    let Some(Some(l)) = LOG.get() else { return };
    let line = (ms >= LINE_FROM).then(|| {
        tidy(&mut more, l.screens);
        let mut what = json!({"step": step, "took": tenth(ms)});
        if let (Some(w), Value::Object(m)) = (what.as_object_mut(), more) {
            w.extend(m);
        }
        l.line("time", &what)
    });
    let _ = l.tx.send((line, Some(Sum::Took(step.into(), ms))));
}

pub fn since(step: &str, at: Instant, more: Value) {
    took(step, at.elapsed().as_secs_f64() * 1000.0, more);
}

/// Notes that a step failed, and why.
pub fn failed(step: &str, mut more: Value) {
    let Some(Some(l)) = LOG.get() else { return };
    tidy(&mut more, l.screens);
    more["step"] = step.into();
    let _ = l.tx.send((Some(l.line("failed", &more)), Some(Sum::Failed(step.into()))));
}

/// Notes what one call of a model cost, by its `usage`.
pub fn tokens(who: &str, usage: &Value) {
    let Some(Some(l)) = LOG.get() else { return };
    if usage.is_object() {
        let _ = l.tx.send((None, Some(Sum::Tokens(who.into(), USAGE.map(|k| usage[k].as_u64().unwrap_or(0))))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_summed_up() {
        let mut s = Sums::default();
        (1..=100).for_each(|i| s.add(Sum::Took("listener".into(), i as f64)));
        s.add(Sum::Failed("click".into()));
        s.add(Sum::Tokens("listener".into(), [1, 2, 3, 4]));
        s.add(Sum::Tokens("listener".into(), [1, 2, 3, 4]));
        let t = s.told();
        assert_eq!(t["took_ms"]["listener"], json!({"n": 100, "median": 51.0, "p95": 95.0, "most": 100.0, "total": 5050.0}));
        assert_eq!((&t["failed"]["click"], &t["tokens"]["listener"]), (&json!(1), &json!({"calls": 2, "new": 2, "cached": 4, "read_again": 6, "wrote": 8})));
    }

    #[test]
    fn screens_are_cut_and_the_rest_is_kept() {
        let mut v = json!({"a": ["hi <screen>\nInbox\n12 mail from a friend\n13 another\n</screen> then <page>x\ny</page> end"], "p": {"type": "image", "data": "AAAA"}});
        tidy(&mut v, false);
        assert_eq!(v["a"][0], "hi <screen>Inbox … 3 lines</screen> then <page>x … 2 lines</page> end");
        assert_eq!(v["p"], "(picture)");
        assert_eq!(brief("<screen>cut off"), "<screen>cut off … 1 lines");
    }
}
