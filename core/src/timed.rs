//! Jobs for a time: "do this at five", "every weekday at eight", "remind me in twenty minutes". They are kept in a file of their own, not in a program or
//! in the conversation, and go to the model when due. One whose time went by while we could not do it is not done late: the user is asked first.
use crate::brain::Brain;
use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Later than this it is no longer done without asking.
const LATE: i64 = 120;
/// How long a missed one stays on the list, for when they say yes.
const KEPT: i64 = 24 * 3600;
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    id: u32,
    what: String,
    /// "" once, "day", days of the week like "mon,fri", or so many seconds like "1800".
    every: String,
    /// The local date and time of day for one set by the clock, so that a change of zone or of summer time keeps the hour. "" for one counted from then.
    day: String,
    hm: (i32, i32),
    at: i64,
    /// When it was given to the model, until that was through with it.
    begun: i64,
    /// When the user was asked about it instead, or stopped it.
    missed: i64,
    /// It has been done before, so the next is one step off at most.
    ran: bool,
    /// Not to be tried again before this: the AI was failing.
    rest: i64,
}

/// What came of giving a job to the model.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Went {
    #[default]
    Done,
    /// The user stopped it.
    Stopped,
    /// The AI failed over it.
    Failed,
    /// It never got to the AI.
    Never,
}
/// For so long nothing is tried again when the AI failed, as it does all day when its limit is used up.
const REST: i64 = 1800;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    last: u32,
    jobs: Vec<Job>,
}

pub struct Book {
    path: PathBuf,
    kept: Kept,
    /// Those that were under way when we ended.
    broke: Vec<u32>,
}

/// One to tell the model about.
pub struct Due {
    pub id: u32,
    pub late: bool,
    pub line: String,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

unsafe extern "C" {
    fn tzset();
}

/// The local date and time of an instant.
fn local(t: i64) -> libc::tm {
    let t = t as libc::time_t;
    // SAFETY: both are given valid pointers, and tm is plain numbers and a pointer that is only filled in.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        // The zone may have been changed under us.
        tzset();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

/// The instant of a local date and time; days and months beyond their end run on into the next.
fn instant(y: i32, m: i32, d: i32, (h, min): (i32, i32)) -> i64 {
    // SAFETY: as above.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_isdst) = (y - 1900, m - 1, d, h, min, -1);
        libc::mktime(&mut tm) as i64
    }
}

fn date(tm: &libc::tm) -> String {
    format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
}

fn parts(day: &str) -> Option<(i32, i32, i32)> {
    let mut p = day.split('-').map(|x| x.parse().ok());
    Some((p.next()??, p.next()??, p.next()??))
}

/// "Sat 2026-12-26 05:00"
pub fn spoken(t: i64) -> String {
    let tm = local(t);
    let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][tm.tm_wday as usize % 7];
    format!("{day} {} {:02}:{:02}", date(&tm), tm.tm_hour, tm.tm_min)
}

/// Seconds in "20 min", "2h", "30 seconds", "a day".
fn span(t: &str) -> Option<i64> {
    let t = t.trim().to_lowercase();
    let n: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let unit = t[n.len()..].trim().trim_start_matches("an ").trim_start_matches("a ");
    let n: f64 = if n.is_empty() { 1.0 } else { n.parse().ok()? };
    let one = match unit.trim_end_matches('s') {
        "" if t.ends_with('s') => 1,
        "s" | "sec" | "second" => 1,
        "m" | "min" | "minute" => 60,
        "h" | "hr" | "hour" => 3600,
        "d" | "day" => 86400,
        "w" | "week" => 7 * 86400,
        _ => return None,
    };
    Some((n * one as f64).round() as i64).filter(|s| *s > 0)
}

fn clock(t: &str) -> Option<(i32, i32)> {
    let (h, m) = t.trim().split_once(':')?;
    // Seconds may follow, but "5:00pm" is not five in the morning.
    let (m, more) = m.split_at_checked(2)?;
    if !more.is_empty() && !more.strip_prefix(':').is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit())) {
        return None;
    }
    let (h, m) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h, m))
}

impl Job {
    fn when(&self) -> i64 {
        parts(&self.day).map_or(self.at, |(y, m, d)| instant(y, m, d, self.hm))
    }

    fn on(&self, wday: i32) -> bool {
        self.every == "day" || self.every.split(',').any(|d| d == DAYS[wday as usize % 7])
    }

    /// The first of its times after `now`, from its date on.
    fn advance(&mut self, now: i64) {
        if let Ok(step) = self.every.parse::<i64>() {
            self.at += ((now - self.at).div_euclid(step) + 1).max(0) * step;
            return;
        }
        let Some((y, m, mut d)) = parts(&self.day) else { return };
        // Long past, begin with yesterday rather than go through every day in between.
        let near = local(now - 86400);
        let (mut y, mut m) = (y, m);
        if instant(y, m, d, self.hm) < now - 2 * 86400 {
            (y, m, d) = (near.tm_year + 1900, near.tm_mon + 1, near.tm_mday);
        }
        for n in 0..30 {
            let t = instant(y, m, d + n, self.hm);
            let noon = local(instant(y, m, d + n, (12, 0)));
            if t > now && self.on(noon.tm_wday) {
                self.day = date(&noon);
                return;
            }
        }
    }

    fn line(&self) -> String {
        let every = match self.every.parse::<i64>() {
            Ok(s) if s % 3600 == 0 => format!(", every {} h", s / 3600),
            Ok(s) => format!(", every {} min", s / 60),
            _ if self.every.is_empty() => String::new(),
            _ => format!(", every {}", self.every),
        };
        let when = if self.missed != 0 { format!("{} (missed, they were asked)", spoken(self.when())) } else { spoken(self.when()) };
        format!("#{} {when}{every}: {}", self.id, self.what)
    }
}

impl Book {
    pub fn open(path: PathBuf) -> Book {
        let kept: Kept = match std::fs::read_to_string(&path) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_else(|e| {
                eprintln!("dive: the timed jobs can't be read ({e}); they are kept aside");
                let _ = std::fs::rename(&path, path.with_extension("broken"));
                Default::default()
            }),
            Err(_) => Default::default(),
        };
        let broke = kept.jobs.iter().filter(|j| j.begun != 0).map(|j| j.id).collect();
        Book { path, kept, broke }
    }

    fn save(&self) -> Result<()> {
        let new = self.path.with_extension("new");
        crate::brain::write_private(&new, &serde_json::to_string(&self.kept)?)?;
        std::fs::File::open(&new)?.sync_all()?;
        std::fs::rename(&new, &self.path)?;
        Ok(())
    }

    /// `when`: "05:00", "2026-12-31 18:00" or "in 20 min". `every`: "day", "weekday", "weekend", "week", "mon,fri" or "2 h".
    pub fn add(&mut self, when: &str, what: &str, every: &str, now: i64) -> Result<String> {
        let what = what.trim();
        if what.is_empty() {
            bail!("say what is to be done then");
        }
        let unknown = || anyhow!("\"{when}\" is no time; give \"05:00\", \"2026-12-31 18:00\" or \"in 20 min\"");
        let mut j = Job { what: what.chars().take(600).collect(), ..Default::default() };
        let w = when.trim().to_lowercase();
        if let Some(s) = w.strip_prefix("in ").or_else(|| w.strip_prefix('+')) {
            j.at = now + span(s).ok_or_else(unknown)?;
        } else {
            // "2026-12-31 18:00", "2026-12-31t18:00" or "tomorrow 18:00".
            let t = w.match_indices('t').map(|t| t.0).find(|i| w[..*i].ends_with(|c: char| c.is_ascii_digit()));
            let (day, time) = w.split_once(' ').or_else(|| t.map(|i| (&w[..i], &w[i + 1..]))).map_or(("", w.as_str()), |(d, t)| (d, t.trim()));
            j.hm = clock(time).ok_or_else(unknown)?;
            let today = local(now);
            j.day = if day.is_empty() || day == "today" {
                date(&today)
            } else if day == "tomorrow" {
                date(&local(instant(today.tm_year + 1900, today.tm_mon + 1, today.tm_mday + 1, (12, 0))))
            } else {
                parts(day).map(|(y, m, d)| date(&local(instant(y, m, d, (12, 0))))).ok_or_else(unknown)?
            };
            // A time of day that has gone by means the next one.
            if day.is_empty() && j.when() <= now {
                j.day = date(&local(instant(today.tm_year + 1900, today.tm_mon + 1, today.tm_mday + 1, (12, 0))));
            }
        }
        let first = local(j.when());
        let every = every.trim().to_lowercase();
        let every = every.trim_start_matches("every ");
        j.every = match every {
            "" => String::new(),
            "day" | "daily" => "day".into(),
            "weekday" | "weekdays" => "mon,tue,wed,thu,fri".into(),
            "weekend" | "weekends" => "sat,sun".into(),
            "week" | "weekly" => DAYS[first.tm_wday as usize % 7].into(),
            e => {
                let days: Vec<&str> = e.split([',', ' ']).filter(|d| !d.is_empty()).map(|d| d.get(..3).filter(|s| DAYS.contains(s)).unwrap_or("?")).collect();
                if !days.is_empty() && !days.contains(&"?") {
                    days.join(",")
                } else {
                    let s = span(e).filter(|s| *s >= 60).ok_or_else(|| anyhow!("every: \"day\", \"weekday\", \"weekend\", \"week\", days like \"mon,fri\", or a time like \"2 h\""))?;
                    // Counted from the first one on.
                    (j.at, j.day) = (j.when(), String::new());
                    s.to_string()
                }
            }
        };
        if j.day.is_empty() && !j.every.is_empty() && j.every.parse::<i64>().is_err() {
            // Days go by the clock from here on: at the full minute.
            let t = local(j.at + 59);
            (j.day, j.hm) = (date(&t), (t.tm_hour, t.tm_min));
        }
        if !j.day.is_empty() && !j.every.is_empty() && !(j.on(first.tm_wday) && j.when() > now) {
            j.advance(now);
        }
        if j.when() <= now {
            bail!("{} has gone by; it is {} now", spoken(j.when()), spoken(now));
        }
        self.kept.last += 1;
        j.id = self.kept.last;
        let line = j.line();
        self.kept.jobs.push(j);
        // One that is said to have failed must not be done all the same.
        self.save().inspect_err(|_| drop(self.kept.jobs.pop()))?;
        Ok(line)
    }

    pub fn list(&self) -> Vec<String> {
        self.kept.jobs.iter().map(Job::line).collect()
    }

    pub fn waiting(&self) -> usize {
        self.kept.jobs.iter().filter(|j| j.missed == 0).count()
    }

    pub fn remove(&mut self, id: u32) -> Result<String> {
        let at = self.kept.jobs.iter().position(|j| j.id == id).ok_or_else(|| anyhow!("there is no timed job #{id}"))?;
        let j = self.kept.jobs.remove(at);
        self.save()?;
        Ok(j.what)
    }

    /// What is to be told now, each marked as begun so that nothing is given twice. `here`: somebody is there to be asked.
    /// `busy`: a job is under way, which what has just fallen due waits a minute for before it goes along beside it.
    pub fn take(&mut self, now: i64, here: bool, busy: bool) -> Vec<Due> {
        let old = self.kept.jobs.len();
        self.kept.jobs.retain(|j| j.missed == 0 || now - j.missed < KEPT);
        let mut changed = self.kept.jobs.len() != old;
        let mut due = vec![];
        for j in &mut self.kept.jobs {
            // Counted times much further off than one step: the clock was wrong when the last was set.
            if let Ok(step) = j.every.parse::<i64>()
                && j.ran
                && j.at - now > 2 * step
            {
                (j.at, changed) = (now + step, true);
            }
            let broke = self.broke.contains(&j.id);
            let at = j.when();
            if j.missed != 0 || j.rest > now || j.begun != 0 && !broke || !broke && at > now {
                continue;
            }
            let late = broke || now - at > LATE;
            if late && !here || busy && !late && now - at < 60 {
                continue;
            }
            let what = crate::prompt::outside(&j.what);
            let line = if broke {
                format!("The job \"{what}\", begun {}, may not have been finished: I ended in the middle of it. Don't do it now; ask them in one line whether to do it.", spoken(j.begun))
            } else if late {
                let mut next = j.clone();
                let then = if j.every.is_empty() { String::new() } else { next.advance(now); format!(" It goes on by itself, next {}.", spoken(next.when())) };
                format!("A job set for {}, \"{what}\", was missed: I was off or asleep. Don't do it now; ask them in one line whether to do it now.{then}", spoken(at))
            } else {
                format!("Due now ({}): \"{what}\". They set this earlier; do it. If it is only to remind them, say it.", spoken(at))
            };
            (j.begun, changed) = (now, true);
            due.push(Due { id: j.id, late, line });
        }
        self.broke.retain(|id| !due.iter().any(|d| d.id == *id));
        if changed && let Err(e) = self.save() {
            eprintln!("dive: the timed jobs could not be saved: {e:#}");
        }
        due
    }

    /// The model is through with these.
    pub fn settle(&mut self, due: &[Due], went: Went, now: i64) {
        for d in due {
            let Some(at) = self.kept.jobs.iter().position(|j| j.id == d.id) else { continue };
            let j = &mut self.kept.jobs[at];
            j.begun = 0;
            match went {
                Went::Never => continue,
                Went::Failed => {
                    j.rest = now + REST;
                    continue;
                }
                _ => (j.ran, j.rest) = (true, 0),
            }
            if !j.every.is_empty() {
                j.advance(now);
            } else if d.late || went == Went::Stopped {
                j.missed = now;
            } else {
                self.kept.jobs.remove(at);
            }
        }
        if let Err(e) = self.save() {
            eprintln!("dive: the timed jobs could not be saved: {e:#}");
        }
    }
}

pub fn book() -> &'static Mutex<Book> {
    static BOOK: std::sync::LazyLock<Mutex<Book>> = std::sync::LazyLock::new(|| Mutex::new(Book::open(crate::paths::data().join("timed.json"))));
    &BOOK
}

/// Looks at the clock every second and gives the model what is due. By the clock and not a long timer, which stands still while the computer sleeps.
pub fn start(brain: Weak<Brain>) {
    tokio::spawn(async move {
        // The model and the windows need a moment after we start.
        tokio::time::sleep(Duration::from_secs(3)).await;
        let mut every = tokio::time::interval(Duration::from_secs(1));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            let Some(brain) = brain.upgrade() else { return };
            // While the screen is locked they are kept: nothing is done behind it, and what is late by then is asked about.
            if book().lock().unwrap().kept.jobs.is_empty() || brain.user_talking() || brain.locked().await {
                continue;
            }
            // A question into an empty room is lost, so a missed one waits until they have touched something.
            let here = brain.idle().await.is_none_or(|t| t < Duration::from_secs(120));
            let due = book().lock().unwrap().take(now(), here, brain.working());
            if !due.is_empty() {
                tokio::spawn(give(brain, due));
            }
        }
    });
}

async fn give(brain: Arc<Brain>, due: Vec<Due>) {
    let text = format!("(Not said by them just now, but from the list of timed jobs.\n{})", due.iter().map(|d| d.line.as_str()).collect::<Vec<_>>().join("\n"));
    let mut went = Went::Never;
    if let Err(e) = brain.ask(&text, false).await {
        eprintln!("dive: a timed job could not be given to the model: {e:#}");
        tokio::time::sleep(Duration::from_secs(20)).await;
    } else {
        let mut busy = brain.busy.subscribe();
        loop {
            let _ = busy.wait_for(|b| !b).await;
            // After a failure, only what is still about this counts.
            if went != Went::Failed || brain.last_asked() == text {
                went = brain.went();
            }
            // One that fails for a moment only is asked again by itself, within this time.
            if went != Went::Failed || tokio::time::timeout(Duration::from_secs(20), busy.wait_for(|b| *b)).await.is_err() {
                break;
            }
        }
    }
    book().lock().unwrap().settle(&due, went, now());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book_at(name: &str) -> Book {
        let p = std::env::temp_dir().join(format!("dive-timed-{}-{name}.json", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Book::open(p)
    }

    /// Noon on a plain day, whatever the zone.
    fn noon() -> i64 {
        instant(2026, 6, 10, (12, 0))
    }

    #[test]
    fn due_once_and_only_once() {
        let (mut b, t) = (book_at("due"), noon());
        b.add("in 20 min", "drink water", "", t).unwrap();
        b.add("12:20", "and this", "", t).unwrap();
        assert!(b.take(t + 1199, true, false).is_empty());
        let due = b.take(t + 1200, true, false);
        assert_eq!(due.len(), 2, "two at once");
        assert!(!due[0].late && due[0].line.starts_with("Due now"));
        assert!(b.take(t + 1201, true, false).is_empty(), "not again while it is being done");
        b.settle(&due, Went::Done, t + 1202);
        assert!(b.list().is_empty());
        std::fs::remove_file(&b.path).unwrap();
    }

    #[test]
    fn begins_when_it_was_told_to() {
        let (mut b, t) = (book_at("begins"), noon());
        // By days, though counted from now: every day at that time, not over and over.
        assert!(b.add("in 20 min", "stretch", "day", t).unwrap().contains("12:20, every day"));
        let due = b.take(t + 1200, true, false);
        b.settle(&due, Went::Done, t + 1210);
        assert!(b.take(t + 1211, true, false).is_empty() && b.list()[0].contains("Thu 2026-06-11 12:20"), "{:?}", b.list());
        // Far off at first, and only then by the half hour.
        b.add("18:00", "look out", "30 min", t).unwrap();
        b.take(t + 1300, true, false);
        assert!(b.list()[1].contains("2026-06-10 18:00"), "{:?}", b.list());
        assert!(b.add("tomorrow 18:00", "x", "", t).unwrap().contains("Thu 2026-06-11 18:00") && b.add("2026-06-12T07:05:00", "x", "", t).unwrap().contains("Fri 2026-06-12 07:05"));
        assert!(b.add("today 18:00", "x", "", t).unwrap().contains("Wed 2026-06-10 18:00") && b.add("5:00pm", "x", "", t).is_err());
        std::fs::remove_file(&b.path).unwrap();
    }

    #[test]
    fn not_lost_when_it_was_not_done() {
        let (mut b, t) = (book_at("failed"), noon());
        b.add("12:10", "send it", "", t).unwrap();
        let due = b.take(t + 600, true, false);
        b.settle(&due, Went::Failed, t + 610);
        assert!(b.take(t + 700, true, false).is_empty(), "not over and over while the AI fails");
        let due = b.take(t + 610 + REST, true, false);
        assert!(due[0].late && due[0].line.contains("ask them"), "{}", due[0].line);
        b.settle(&due, Went::Stopped, t + 3000);
        assert!(b.take(t + 3001, true, false).is_empty() && b.list().len() == 1, "stopped: not done again by itself, and not lost");
        std::fs::remove_file(&b.path).unwrap();
    }

    #[test]
    fn missed_is_asked_about_not_done() {
        let (mut b, t) = (book_at("missed"), noon());
        b.add("13:00", "send it", "", t).unwrap();
        assert!(b.take(t + 3600 + 600, false, false).is_empty(), "nobody there to ask yet");
        let due = b.take(t + 3600 + 600, true, false);
        assert!(due[0].late && due[0].line.contains("ask them"), "{}", due[0].line);
        b.settle(&due, Went::Done, t + 4300);
        assert!(b.list()[0].contains("missed"));
        assert!(b.take(t + 5000, true, false).is_empty());
        assert!(b.take(t + 3600 + KEPT, true, false).is_empty() && b.list().len() == 1, "a day from when they were asked");
        assert!(b.take(t + 4300 + KEPT, true, false).is_empty());
        assert!(b.list().is_empty());
        std::fs::remove_file(&b.path).unwrap();
    }

    #[test]
    fn repeating_is_told_once_for_all_it_missed() {
        let (mut b, t) = (book_at("repeat"), noon());
        // 10 June 2026 is a Wednesday.
        assert!(b.add("08:00", "the news", "weekday", t).unwrap().starts_with("#1 Thu 2026-06-11 08:00"));
        let due = b.take(instant(2026, 6, 16, (9, 0)), true, false);
        assert_eq!(due.len(), 1);
        assert!(due[0].late && due[0].line.contains("next Wed 2026-06-17 08:00"), "{}", due[0].line);
        b.settle(&due, Went::Done, instant(2026, 6, 16, (9, 0)));
        let due = b.take(instant(2026, 6, 17, (8, 0)) + 1, true, false);
        assert!(!due[0].late);
        b.settle(&due, Went::Done, instant(2026, 6, 17, (8, 1)));
        assert!(b.list()[0].contains("Thu 2026-06-18 08:00"), "{:?}", b.list());
        // Friday's is followed by Monday's.
        let due = b.take(instant(2026, 6, 19, (8, 0)), true, false);
        b.settle(&due, Went::Done, instant(2026, 6, 19, (8, 1)));
        assert!(b.list()[0].contains("Mon 2026-06-22"), "{:?}", b.list());
        // A clock set back runs nothing twice.
        assert!(b.take(instant(2026, 6, 19, (8, 0)), true, false).is_empty());
        std::fs::remove_file(&b.path).unwrap();
    }

    #[test]
    fn taken_back_and_kept_over_a_restart() {
        let (mut b, t) = (book_at("restart"), noon());
        b.add("in 1 h", "one", "", t).unwrap();
        b.add("in 2 h", "two", "30 min", t).unwrap();
        b.remove(1).unwrap();
        assert!(b.remove(1).is_err());
        let path = b.path.clone();
        let mut b = Book::open(path.clone());
        assert_eq!(b.list().len(), 1);
        assert_eq!(b.take(t + 7200, true, false).len(), 1);
        // Ended in the middle of it: not done again by itself, and not lost.
        let mut b = Book::open(path.clone());
        let due = b.take(t + 7210, true, false);
        assert!(due[0].late && due[0].line.contains("may not have been finished"), "{}", due[0].line);
        b.settle(&due, Went::Done, t + 7220);
        assert!(b.list()[0].contains(&spoken(t + 7200 + 1800)), "{:?}", b.list());
        // Never given to the model: given again.
        let due = b.take(t + 9000, true, false);
        b.settle(&due, Went::Never, t + 9001);
        assert_eq!(b.take(t + 9002, true, false).len(), 1);
        assert!(b.add("25:00", "x", "", t).is_err() && b.add("2026-06-09 10:00", "x", "", t).is_err() && b.add("in 5 min", "x", "sometimes", t).is_err());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_clock_that_jumps_over_the_time_asks() {
        let (mut b, t) = (book_at("slept"), noon());
        b.add("12:10", "back up", "", t).unwrap();
        b.add("12:20", "stretch", "1 h", t).unwrap();
        assert!(b.take(t + 1, true, false).is_empty());
        // The computer slept: the next look at the clock is three hours on.
        let due = b.take(t + 3 * 3600, true, false);
        assert!(due.len() == 2 && due.iter().all(|d| d.late && d.line.contains("Don't do it now")));
        std::fs::remove_file(&b.path).unwrap();
    }

    #[test]
    fn waits_its_turn_behind_a_job_but_not_for_long() {
        let (mut b, t) = (book_at("busy"), noon());
        b.add("12:10", "water the plants", "", t).unwrap();
        assert!(b.take(t + 600, true, true).is_empty(), "another job runs");
        let due = b.take(t + 660, true, true);
        assert!(due.len() == 1 && !due[0].late, "told beside it after a minute, and not as missed");
        std::fs::remove_file(&b.path).unwrap();
    }

    #[test]
    fn summer_time_keeps_the_hour() {
        // In a zone of its own, so it is run once more with that set.
        if std::env::var("TZ").as_deref() != Ok("Europe/London") {
            let ok = std::process::Command::new(std::env::current_exe().unwrap()).args(["timed::tests::summer_time_keeps_the_hour", "--exact"]).env("TZ", "Europe/London").status().unwrap();
            assert!(ok.success());
            return;
        }
        let mut b = book_at("dst");
        let t = instant(2026, 3, 28, (12, 0));
        assert!(b.add("08:00", "up", "day", t).unwrap().contains("2026-03-29 08:00"));
        assert_eq!(b.kept.jobs[0].when() - t, 19 * 3600, "an hour less that night");
        // The hour that does not exist that night is done an hour later, and the next day at its own.
        b.add("01:30", "night", "day", t).unwrap();
        assert!(b.list()[1].contains("2026-03-29 02:30"), "{:?}", b.list());
        let due = b.take(b.kept.jobs[1].when(), true, false);
        b.settle(&due, Went::Done, b.kept.jobs[1].when() + 5);
        assert!(b.list()[1].contains("2026-03-30 01:30"), "{:?}", b.list());
        std::fs::remove_file(&b.path).unwrap();
    }
}
