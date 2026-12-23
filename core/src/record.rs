//! What happened, line by line, kept on this computer so that a session that went wrong can be read afterwards: what was heard and how it was
//! judged, what the model was told, thought and wrote, every step and its result, and what the user was shown.
//! `scripts/session.py` makes it readable.
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{OnceLock, mpsc};
use std::time::{Instant, SystemTime};

/// Sessions kept, and how long one may get.
const KEEP: usize = 20;
const MOST: usize = 60 << 20;

struct Log {
    tx: mpsc::Sender<String>,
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
    let open = || -> std::io::Result<(std::fs::File, PathBuf)> {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
        let dir = folder();
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        let mut old: Vec<_> = std::fs::read_dir(&dir)?.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")).collect();
        old.sort();
        for f in old.iter().rev().skip(KEEP - 1) {
            let _ = std::fs::remove_file(f);
        }
        let path = dir.join(format!("{}.jsonl", stamp()));
        Ok((std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(&path)?, path))
    };
    let (mut file, path) = match how.as_str() {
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
    let (tx, rx) = mpsc::channel::<String>();
    // On a thread of its own, so that nothing ever waits for the disk.
    std::thread::spawn(move || {
        let mut size = 0;
        for l in rx {
            size += l.len();
            if size > MOST || file.write_all(l.as_bytes()).is_err() {
                return;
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
    let _ = l.tx.send(format!("{}\n", json!({"ms": l.began.elapsed().as_millis() as u64, "from": from, "what": what})));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_are_cut_and_the_rest_is_kept() {
        let mut v = json!({"a": ["hi <screen>\nInbox\n12 mail from a friend\n13 another\n</screen> then <page>x\ny</page> end"], "p": {"type": "image", "data": "AAAA"}});
        tidy(&mut v, false);
        assert_eq!(v["a"][0], "hi <screen>Inbox … 3 lines</screen> then <page>x … 2 lines</page> end");
        assert_eq!(v["p"], "(picture)");
        assert_eq!(brief("<screen>cut off"), "<screen>cut off … 1 lines");
    }
}
