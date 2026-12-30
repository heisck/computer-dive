//! A program the model writes that runs while it is being written: each statement starts as soon as it is complete, in an
//! engine that stays alive between calls. What it reads from the screen it can use in the next line, with no model between.
use crate::brain::Brain;
use rquickjs::{CatchResultExt, Context, Ctx, Exception, Function, Promise, Runtime, Value as Js, context::EvalOptions};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, oneshot};

/// Splits the `code` of a tool call into statements while it is still arriving.
#[derive(Default)]
pub struct Code {
    raw: String,
    /// How far `raw` is read; 0 until the text of `code` has begun.
    at: usize,
    ended: bool,
    code: Vec<char>,
    /// Start of the statement being written, and how far it is scanned.
    from: usize,
    scan: usize,
    /// What is open: brackets, quotes, `t` for a template, `/` a pattern, `l` and `b` comments.
    open: Vec<char>,
    /// The last character that is code, for telling a pattern from a division and an unfinished line from a finished one.
    last: char,
    last_at: usize,
    /// Where the outermost brackets last opened and closed, and how many of them the statement has closed so far.
    opened: usize,
    shut: (usize, u32),
    /// The statement being written is a call that is all there, and has been given out as such.
    early: bool,
}

impl Code {
    /// Feeds the next piece of the call's JSON and returns what the program can go on with: the statements it completed, and the last one with its end.
    /// `early`: a call that is all there, though something may still follow it in its statement, which then comes again as a whole.
    pub fn feed(&mut self, piece: &str) -> Vec<Value> {
        self.raw.push_str(piece);
        let before = self.ended;
        self.decode();
        let mut out: Vec<Value> = self.split().into_iter().map(|s| json!({"code": s})).collect();
        if self.ended && !before {
            out.push(json!({"code": self.rest().unwrap_or_default(), "last": true}));
        } else if let Some(s) = self.call() {
            out.push(json!({"code": s, "early": true}));
        }
        out
    }

    /// Whether all of the program has been written, and given out.
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// The statement being written, if it is a call and nothing else so far. The next piece may be 0.1 s away and is mostly just the end.
    fn call(&mut self) -> Option<String> {
        if self.early || !self.open.is_empty() || self.last != ')' || self.shut.1 != 1 || self.scan < self.code.len() {
            return None;
        }
        let s: String = self.code[self.from..=self.shut.0].iter().collect();
        static CALL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^(?:\s|//.*\n)*(?:await\s+)?([A-Za-z_$][\w$]*)\(").unwrap());
        self.early = !["if", "for", "while", "with", "switch", "catch", "function", "return", "throw", "typeof", "void", "delete", "async", "await", "import"].contains(&CALL.captures(&s)?.get(1)?.as_str());
        self.early.then_some(s)
    }

    /// The statements of a program that came in one piece.
    pub fn whole(code: &str) -> Vec<String> {
        let mut c = Code { code: code.chars().collect(), ended: true, ..Default::default() };
        let mut all = c.split();
        all.extend(c.rest());
        all
    }

    /// What is left when the call is complete.
    pub fn rest(&mut self) -> Option<String> {
        let s: String = self.code[self.from.min(self.code.len())..].iter().collect();
        self.from = self.code.len();
        Some(s).filter(|s| !s.trim().is_empty())
    }

    fn decode(&mut self) {
        if self.at == 0 {
            let Some(k) = self.raw.find("\"code\"") else { return };
            let after = &self.raw[k + 6..];
            let Some(q) = after.find('"') else { return };
            self.at = k + 6 + q + 1;
        }
        while !self.ended {
            let rest = &self.raw[self.at..];
            let mut c = rest.chars();
            let (ch, n) = match c.next() {
                None => return,
                Some('"') => {
                    self.ended = true;
                    return;
                }
                Some('\\') => match c.next() {
                    None => return,
                    Some('u') => {
                        let unit = |s: &str| s.get(..4).and_then(|h| u32::from_str_radix(h, 16).ok());
                        let Some(a) = unit(&rest[2..]) else { return };
                        if (0xd800..0xdc00).contains(&a) {
                            let Some(b) = rest.get(8..).and_then(unit) else { return };
                            (char::from_u32(0x10000 + ((a - 0xd800) << 10) + (b.wrapping_sub(0xdc00) & 0x3ff)).unwrap_or('\u{fffd}'), 12)
                        } else {
                            (char::from_u32(a).unwrap_or('\u{fffd}'), 6)
                        }
                    }
                    Some(e) => (match e { 'n' => '\n', 't' => '\t', 'r' => '\r', 'b' => '\u{8}', 'f' => '\u{c}', o => o }, 2),
                },
                Some(o) => (o, o.len_utf8()),
            };
            self.code.push(ch);
            self.at += n;
        }
    }

    fn split(&mut self) -> Vec<String> {
        let mut out = vec![];
        while self.scan < self.code.len() {
            let (c, next) = (self.code[self.scan], self.code.get(self.scan + 1).copied());
            match self.open.last() {
                Some(q @ ('"' | '\'' | 't' | '/')) => {
                    let q = *q;
                    if c == '\\' {
                        if next.is_none() {
                            return out;
                        }
                        self.scan += 1;
                    } else if q == 't' && c == '$' {
                        match next {
                            None => return out,
                            Some('{') => {
                                self.open.push('{');
                                self.scan += 1;
                            }
                            _ => {}
                        }
                    } else if q == '/' && c == '[' {
                        self.open.push('c');
                    } else if c == if q == 't' { '`' } else { q } {
                        self.open.pop();
                        (self.last, self.last_at) = ('"', self.scan);
                    }
                }
                Some('c') if c == '\\' => self.scan += 1,
                Some('c') if c == ']' => drop(self.open.pop()),
                Some('c') => {}
                Some('l') if c != '\n' => {}
                Some('b') if c != '*' || next != Some('/') => {
                    if c == '*' && next.is_none() {
                        return out;
                    }
                }
                Some('b') => {
                    self.open.pop();
                    self.scan += 1;
                }
                top => {
                    let top = top.copied();
                    match c {
                        '\n' if top == Some('l') || top.is_none() => {
                            if top == Some('l') {
                                self.open.pop();
                                if !self.open.is_empty() {
                                    self.scan += 1;
                                    continue;
                                }
                            }
                            match self.finished(self.scan + 1) {
                                None => {
                                    if top == Some('l') {
                                        self.open.push('l');
                                    }
                                    return out;
                                }
                                Some(true) => out.extend(self.cut(self.scan + 1)),
                                Some(false) => {}
                            }
                        }
                        // After an `if` an `else` may follow, after a `do` its `while`.
                        ';' if top.is_none() && !self.branches() => out.extend(self.cut(self.scan + 1)),
                        ';' if top.is_none() => match self.joined(self.scan + 1) {
                            None => return out,
                            Some(true) => {}
                            Some(false) => out.extend(self.cut(self.scan + 1)),
                        },
                        '"' | '\'' => self.open.push(c),
                        '`' => self.open.push('t'),
                        '(' | '[' | '{' => {
                            if self.open.is_empty() {
                                self.opened = self.scan;
                            }
                            self.open.push(c);
                            (self.last, self.last_at) = (c, self.scan);
                        }
                        ')' | ']' | '}' => {
                            self.open.pop();
                            if self.open.is_empty() {
                                self.shut = (self.scan, self.shut.1 + 1);
                            }
                            // Back in the template that this was a part of, or after a block or a call.
                            (self.last, self.last_at) = (c, self.scan);
                        }
                        '/' => match next {
                            None => return out,
                            Some('/') => self.open.push('l'),
                            Some('*') => {
                                self.open.push('b');
                                self.scan += 1;
                            }
                            _ if "(,=:[!&|?{};+-*%<>~^".contains(self.last) || self.last == '\0' => self.open.push('/'),
                            _ => (self.last, self.last_at) = (c, self.scan),
                        },
                        c if !c.is_whitespace() => (self.last, self.last_at) = (c, self.scan),
                        _ => {}
                    }
                }
            }
            self.scan += 1;
        }
        out
    }

    fn cut(&mut self, to: usize) -> Option<String> {
        let s: String = self.code[self.from..to].iter().collect();
        self.from = to;
        (self.last, self.shut, self.early) = ('\0', (0, 0), false);
        Some(s).filter(|s| !s.trim().is_empty())
    }

    fn branches(&self) -> bool {
        let s = &self.code[self.from..self.scan];
        s.windows(2).any(|w| matches!(w, ['i', 'f'] | ['d', 'o']))
    }

    /// Whether a line that ends here ends the statement. None: it depends on what comes next.
    fn finished(&self, next: usize) -> Option<bool> {
        if self.last == '\0' {
            return Some(false);
        }
        if "(,=:[!&|?{+-*%<>~^.".contains(self.last) || self.bodiless() {
            return Some(false);
        }
        self.joined(next).map(|j| !j)
    }

    /// Whether what is there so far is only the head of something, like `if (a)` or `else`, whose body is still to come. Cut off from it, the body would
    /// be done whatever the condition says.
    fn bodiless(&self) -> bool {
        let word = |to: usize| {
            let s: String = self.code[self.from..to].iter().collect();
            s.trim_end().rsplit(|c: char| !(c.is_alphanumeric() || "_$.".contains(c))).next().unwrap_or_default().to_string()
        };
        if self.last != ')' {
            return ["else", "do"].contains(&word(self.last_at + 1).as_str());
        }
        match word(self.opened).as_str() {
            "if" | "for" | "with" | "await" => true,
            "while" => !self.code[self.from..self.opened].iter().collect::<String>().trim_start().starts_with("do"),
            _ => false,
        }
    }

    /// Whether what comes next belongs to this statement: `else`, `.then`, an operator.
    fn joined(&self, next: usize) -> Option<bool> {
        let rest = self.code[next..].iter().collect::<String>();
        let rest = rest.trim_start();
        let Some(c) = rest.chars().next() else { return self.ended.then_some(false) };
        if ".?:=+-*/%&|<>)]}(,[`".contains(c) {
            // A comment is not a division.
            return if c == '/' && rest.len() < 2 && !self.ended { None } else { Some(!(rest.starts_with("//") || rest.starts_with("/*"))) };
        }
        let word: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
        let more = ["else", "catch", "finally", "while"];
        if word.len() == rest.len() && !self.ended && more.iter().any(|m| m.starts_with(&word)) {
            return None;
        }
        let head = self.code[self.from..next].iter().collect::<String>();
        Some(more[..3].contains(&word.as_str()) || word == "while" && head.trim_start().starts_with("do"))
    }

    /// The text being written now, when it goes straight to the screen: what is said, or typed into a named field.
    pub fn writing(&self) -> Option<Value> {
        let s: String = self.code[self.from..].iter().collect();
        let s = s.trim_start();
        let s = s.strip_prefix("await ").unwrap_or(s);
        if let Some(a) = s.strip_prefix("say(").or_else(|| s.strip_prefix("done(")) {
            // How it is to look may come first: `say({color: 'red'}, "…")`.
            let (mut v, a) = if a.trim_start().starts_with('{') { value(a).map(|(v, a)| (v, a.trim_start().strip_prefix(',')))? } else { (json!({}), Some(a)) };
            let (text, _, done) = literal(a?)?;
            (v["do"], v["text"]) = ("say".into(), text.as_str().into());
            return (!done && !text.is_empty()).then_some(v);
        }
        let (on, rest, done) = literal(s.strip_prefix("type(")?)?;
        let (text, _, open) = literal(rest.trim_start().strip_prefix(',')?)?;
        (done && !open && !text.is_empty()).then(|| json!({"do": "type", "on": on, "text": text}))
    }
}

/// The plain value `s` begins with, as it is written in a program ({at: [1, 2], color: 'red'}), and what follows it. None if it isn't all there yet or is made of anything else.
fn value(s: &str) -> Option<(Value, &str)> {
    let s = s.trim_start();
    if s.starts_with(['"', '\'', '`']) {
        return literal(s).filter(|l| l.2).map(|l| (l.0.into(), l.1));
    }
    let (open, close) = if let Some(r) = s.strip_prefix('{') { (r, '}') } else if let Some(r) = s.strip_prefix('[') { (r, ']') } else {
        let n = s.find([',', '}', ']'])?;
        return serde_json::from_str(s[..n].trim()).ok().map(|v| (v, &s[n..]));
    };
    let (mut rest, mut map, mut list) = (open.trim_start(), serde_json::Map::new(), vec![]);
    loop {
        if let Some(r) = rest.strip_prefix(close) {
            return Some((if close == '}' { map.into() } else { list.into() }, r));
        }
        let mut key = None;
        if close == '}' {
            let (k, r) = match literal(rest) {
                Some((k, r, true)) => (k, r),
                _ => {
                    let n = rest.find(|c: char| !c.is_alphanumeric())?;
                    (rest[..n].to_string(), &rest[n..])
                }
            };
            (key, rest) = (Some(k), r.trim_start().strip_prefix(':')?);
        }
        let (v, r) = value(rest)?;
        match key {
            Some(k) => { map.insert(k, v); }
            None => list.push(v),
        }
        let r = r.trim_start();
        rest = r.strip_prefix(',').map_or(r, str::trim_start);
    }
}

/// The string literal `s` begins with: its text so far, what follows it, and whether it is closed.
fn literal(s: &str) -> Option<(String, &str, bool)> {
    let s = s.trim_start();
    let q = s.chars().next().filter(|c| "\"'`".contains(*c))?;
    let (mut out, mut it) = (String::new(), s[1..].char_indices());
    while let Some((i, c)) = it.next() {
        match c {
            '\\' => match it.next() {
                Some((_, 'n')) => out.push('\n'),
                Some((_, 't')) => out.push('\t'),
                // Rare ones are left to the finished statement.
                Some((_, 'u' | 'x' | '\n' | 'r' | '0')) => return None,
                Some((_, o)) => out.push(o),
                None => break,
            },
            // What is filled in isn't known yet.
            '$' if q == '`' && !s[1..].get(i + 1..i + 2).is_some_and(|n| n != "{") => return None,
            c if c == q => return Some((out, &s[1 + i + 1..], true)),
            c => out.push(c),
        }
    }
    Some((out, "", false))
}

/// What one call has done so far.
#[derive(Default)]
pub struct Done {
    pub log: Mutex<Vec<String>>,
    /// How much of the text now being written is already in its field.
    pub given: Mutex<usize>,
    /// It asked for a picture: of an area, of everything ([]), or of the last so many seconds (a number).
    pub picture: Mutex<Value>,
    /// It read something, so its steps can't be repeated blindly.
    pub read: AtomicBool,
    /// It said that the job is done.
    pub over: AtomicBool,
    /// It pressed Enter or a button that sends, so what it was at may have gone out even if it failed after that.
    pub sent: AtomicBool,
    /// A later program put an end to it.
    pub quit: Arc<AtomicBool>,
    pub ending: Arc<Notify>,
    /// Done after a sound, not for the user's request: nothing of it belongs to that turn.
    pub aside: bool,
    /// What it did last, if that may take a moment to show.
    pub acted: Mutex<Option<String>>,
    /// How many of the user's messages the model knew of, or has been told of since.
    pub asks: AtomicU32,
}

impl Done {
    pub fn end(&self) {
        self.quit.store(true, Ordering::Relaxed);
        self.ending.notify_waiters();
    }

    /// Returns once it has been put an end to.
    pub async fn ended(&self) {
        loop {
            // Asked for before looking, so that an end between the two isn't missed.
            let end = self.ending.notified();
            if self.quit.load(Ordering::Relaxed) {
                return;
            }
            end.await;
        }
    }

    /// The last line, there however much has been logged.
    pub fn end_with(&self, s: String) {
        self.log.lock().unwrap().push(s);
    }

    pub fn add(&self, s: String) {
        let mut l = self.log.lock().unwrap();
        if l.iter().map(String::len).sum::<usize>() < 12_000 {
            l.push(s);
        } else if l.last().is_some_and(|x| x != "…") {
            l.push("…".into());
        }
    }
}

struct Job {
    code: String,
    last: bool,
    epoch: u64,
    brain: Arc<Brain>,
    done: Arc<Done>,
    reply: oneshot::Sender<Result<bool, String>>,
}

/// The engine, on a thread of its own since a program may wait for the screen in the middle of an expression.
pub struct Live(mpsc::Sender<Job>);

const PRELUDE: &str = include_str!("live.js");
/// The longest it may compute without touching the screen.
const THINK: Duration = Duration::from_secs(3);

impl Live {
    pub fn start() -> Live {
        let (tx, rx) = mpsc::channel::<Job>();
        let tokio = tokio::runtime::Handle::current();
        std::thread::Builder::new().name("live".into()).stack_size(8 << 20).spawn(move || {
            crate::system::swift(0, true);
            if let Err(e) = work(rx, tokio) {
                eprintln!("dive: the program engine stopped: {e}");
            }
        }).expect("thread");
        Live(tx)
    }

    /// Runs one statement. Ok(false): it isn't complete, and comes again with what follows.
    pub async fn run(&self, code: String, last: bool, epoch: u64, brain: Arc<Brain>, done: Arc<Done>) -> Result<bool, String> {
        let (reply, rx) = oneshot::channel();
        self.0.send(Job { code, last, epoch, brain, done, reply }).map_err(|_| "the program engine isn't running".to_string())?;
        rx.await.map_err(|_| "the program engine stopped".to_string())?
    }
}

type Now = Rc<RefCell<Option<(u64, Arc<Brain>, Arc<Done>)>>>;

fn work(rx: mpsc::Receiver<Job>, tokio: tokio::runtime::Handle) -> anyhow::Result<()> {
    let js = Runtime::new()?;
    js.set_memory_limit(128 << 20);
    js.set_max_stack_size(2 << 20);
    let (now, limit): (Now, _) = (Default::default(), Rc::new(RefCell::new(Instant::now() + THINK)));
    let (n2, l2) = (now.clone(), limit.clone());
    js.set_interrupt_handler(Some(Box::new(move || Instant::now() > *l2.borrow() || n2.borrow().as_ref().is_some_and(|n| n.1.moved_on(n.0) || n.2.quit.load(Ordering::Relaxed)))));
    let cx = Context::full(&js)?;
    cx.with(|ctx| -> anyhow::Result<()> {
        // Every call out goes through here: `what` with its JSON, answered with JSON.
        let (n2, l2) = (now.clone(), limit.clone());
        let host = Function::new(ctx.clone(), move |ctx: Ctx<'_>, what: String, args: String| -> rquickjs::Result<String> {
            let Some((epoch, brain, done)) = n2.borrow().clone() else { return Err(Exception::throw_message(&ctx, "nothing is running")) };
            let args: Value = serde_json::from_str(&args).unwrap_or_default();
            // The clock is for its own thinking only.
            *l2.borrow_mut() = Instant::now() + Duration::from_secs(3600);
            let mut work = Box::pin(brain.host(&what, args, epoch, &done));
            let r = loop {
                // While it only waits, or right after anything else it does, a sound can be seen to.
                let r = tokio.block_on(async {
                    tokio::select! {
                        biased;
                        r = &mut work => Some(r),
                        _ = brain.snap.notified(), if matches!(what.as_str(), "sleep" | "run") && !done.aside => None,
                    }
                });
                while !done.aside && let Some(sound) = brain.next_sound() {
                    // What a sound sets off here goes with the program it is in the middle of, when that one is ended.
                    let d = Arc::new(Done { aside: true, quit: done.quit.clone(), ending: done.ending.clone(), ..Default::default() });
                    *n2.borrow_mut() = Some((epoch, brain.clone(), d.clone()));
                    *l2.borrow_mut() = Instant::now() + THINK;
                    let r = ctx.globals().get::<_, Function>("__heard").and_then(|f| f.call::<_, ()>((sound.as_str(),))).catch(&ctx);
                    if let Err(e) = &r {
                        d.end_with(format!("FAILED {}", why(e)));
                    }
                    let log = d.log.lock().unwrap().join("\n");
                    brain.seen_to(&sound, &log, r.is_err());
                    *n2.borrow_mut() = Some((epoch, brain.clone(), done.clone()));
                    *l2.borrow_mut() = Instant::now() + Duration::from_secs(3600);
                }
                if let Some(r) = r {
                    break r;
                }
            };
            *l2.borrow_mut() = Instant::now() + THINK;
            match r {
                Ok(v) => Ok(v.to_string()),
                Err(e) => Err(Exception::throw_message(&ctx, &format!("{e:#}"))),
            }
        })?;
        ctx.globals().set("__host", host)?;
        ctx.eval::<(), _>(PRELUDE).catch(&ctx).map_err(|e| anyhow::anyhow!("{e}"))
    })?;
    while let Ok(j) = rx.recv() {
        *now.borrow_mut() = Some((j.epoch, j.brain.clone(), j.done.clone()));
        *limit.borrow_mut() = Instant::now() + THINK;
        let r = cx.with(|ctx| one(&ctx, &j));
        let _ = j.reply.send(r);
        *now.borrow_mut() = None;
    }
    Ok(())
}

fn one(ctx: &Ctx<'_>, j: &Job) -> Result<bool, String> {
    let code = globals(&j.code);
    let ready: bool = ctx.globals().get::<_, Function>("__whole").and_then(|f| f.call((code.as_str(),))).unwrap_or(true);
    if !ready && !j.last {
        return Ok(false);
    }
    let _ = ctx.globals().get::<_, Function>("__source").and_then(|f| f.call::<_, ()>((code.as_str(),)));
    let mut o = EvalOptions::default();
    o.promise = true;
    o.strict = false;
    let r = ctx.eval_with_options::<Promise, _>(code.as_str(), o).and_then(|p| p.finish::<Js>()).catch(ctx);
    match r {
        Ok(v) => {
            if j.last {
                // What the program comes to is worth knowing without being asked for.
                let _ = ctx.globals().get::<_, Function>("__last").and_then(|f| f.call::<_, ()>((v,)));
            }
            Ok(true)
        }
        Err(e) => {
            let why = why(&e);
            let line: String = j.code.trim().chars().take(100).collect();
            Err(if why == "interrupted" { format!("`{line}` ran for over 3 s without touching the screen, so it was ended") } else { format!("`{line}`: {why}") })
        }
    }
}

fn why(e: &rquickjs::CaughtError) -> String {
    match e {
        rquickjs::CaughtError::Exception(e) => e.message().unwrap_or_default(),
        rquickjs::CaughtError::Value(v) => v.as_string().and_then(|s| s.to_string().ok()).unwrap_or_else(|| "it threw something".into()),
        e => e.to_string(),
    }
}

/// Whether this is JavaScript at all, tried in an engine of its own that has nothing to work with.
pub fn reads(code: &str) -> Result<(), String> {
    let js = Runtime::new().map_err(|e| e.to_string())?;
    js.set_memory_limit(16 << 20);
    let cx = Context::full(&js).map_err(|e| e.to_string())?;
    cx.with(|ctx| ctx.eval::<(), _>(format!("void ({code}\n)")).catch(&ctx).map_err(|e| why(&e)))
}

/// Names it defines stay for later calls, where they may be defined again; `return` gives a result as it would in a function.
fn globals(code: &str) -> String {
    let mut t = code.trim_start();
    while let Some(r) = t.strip_prefix("//").map(|r| r.split_once('\n').map_or("", |x| x.1)).or_else(|| t.strip_prefix("/*").and_then(|r| r.split_once("*/")).map(|x| x.1)) {
        t = r.trim_start();
    }
    for k in ["const ", "let "] {
        if let Some(r) = t.strip_prefix(k) {
            return format!("var {r}");
        }
    }
    match t.strip_prefix("return") {
        Some(r) if r.starts_with([' ', '\n', '(', '[', '{', '`', '"', ';']) || r.is_empty() => format!("log({})", r.trim().trim_end_matches(';')),
        _ => t.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cut(code: &str, n: usize) -> Vec<String> {
        let raw = json!({ "code": code }).to_string();
        let (mut c, mut out) = (Code::default(), vec![]);
        for p in raw.chars().collect::<Vec<_>>().chunks(n) {
            out.extend(c.feed(&p.iter().collect::<String>()));
        }
        assert_eq!((out.last().unwrap()["last"] == true, c.rest()), (true, None));
        out.iter().filter(|v| v["early"] != true).map(|v| v["code"].as_str().unwrap().trim().to_string()).filter(|s| !s.is_empty()).collect()
    }
    /// What taking a program apart costs, by the piece as it comes: cargo test --release carrier -- --ignored --nocapture
    #[test]
    #[ignore]
    fn carrier() {
        for lines in [3, 10, 40] {
            let code = "click('Go \"on\"');\nconst p = see('price').map((x) => x.name)\n".repeat(lines);
            let raw = json!({ "code": code }).to_string();
            let pieces: Vec<String> = raw.chars().collect::<Vec<_>>().chunks(12).map(|c| c.iter().collect()).collect();
            let time = |f: &dyn Fn()| {
                let t = std::time::Instant::now();
                (0..200).for_each(|_| f());
                t.elapsed().as_secs_f64() * 1e6 / 200.0
            };
            let all = time(&|| {
                let mut c = Code::default();
                pieces.iter().for_each(|p| drop(std::hint::black_box(c.feed(p))));
            });
            let json = time(&|| drop(std::hint::black_box(serde_json::from_str::<Value>(&raw))));
            println!("{} letters in {} pieces: taken apart {all:.1} us in all, {:.2} a piece; JSON alone, at once {json:.1} us", raw.len(), pieces.len(), all / pieces.len() as f64);
        }
    }
    #[test]
    fn statements_at_any_split() {
        let code = "open(\"youtube.com\"); click('a; b')\nconst p = see(\"price\") // the first; one\n  .map(x => x.name);\nfor (const x of p) {\n  if (/;\\/[/;]/.test(x)) click(x);\n  else say(`it's ${p.map(q => { return `${q};` })} \\` ok`)\n}\nif (a) b();\nelse c()\ntry { d() }\ncatch (e) { log(e) }\n/* a; b */ say(\"é \\\"😀\\\"\")\nlet y = 4 / 2; do { z() } while (y--)\nreturn y";
        let want = ["open(\"youtube.com\");", "click('a; b')", "const p = see(\"price\") // the first; one\n  .map(x => x.name);", "for (const x of p) {\n  if (/;\\/[/;]/.test(x)) click(x);\n  else say(`it's ${p.map(q => { return `${q};` })} \\` ok`)\n}", "if (a) b();\nelse c()", "try { d() }\ncatch (e) { log(e) }", "/* a; b */ say(\"é \\\"😀\\\"\")", "let y = 4 / 2;", "do { z() } while (y--)", "return y"];
        for n in 1..14 {
            assert_eq!(cut(code, n), want, "in pieces of {n}");
        }
    }
    #[test]
    fn a_head_keeps_its_body() {
        let code = "if (a)\nclick('x')\nif (b) // so\n  c();\nelse\n  d();\nif (e)\n  f()\nelse if (g)\n  h()\nfor (const x of y)\n  z(x);\nwhile (k())\n  l()\ndo\n  m()\nwhile (n)\no.else\np()";
        let want = ["if (a)\nclick('x')", "if (b) // so\n  c();\nelse\n  d();", "if (e)\n  f()\nelse if (g)\n  h()", "for (const x of y)\n  z(x);", "while (k())\n  l()", "do\n  m()\nwhile (n)", "o.else", "p()"];
        for n in 1..14 {
            assert_eq!(cut(code, n), want, "in pieces of {n}");
        }
        assert_eq!(Code::whole(code).iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>(), want);
        // Nor does the body begin before the rest of it has come.
        let mut c = Code::default();
        assert!(c.feed("{\"code\":\"if (a)\\nclick('Delete')").is_empty());
        assert_eq!(c.feed("\"}"), [json!({"code": "if (a)\nclick('Delete')", "last": true})]);
    }
    #[test]
    fn starts_before_the_end() {
        let mut c = Code::default();
        assert_eq!(c.feed("{\"code\":\"open('x.com')\\ncl").len(), 1);
        assert!(c.feed("ick('Go').").is_empty());
        // After a semicolon nothing can follow, unless there was an `if`.
        let first = |s: &str| Code::default().feed(json!({ "code": s }).to_string().trim_end_matches("\"}")).first().cloned().unwrap_or_default();
        assert_eq!(first("click('Go');"), json!({"code": "click('Go');"}));
        assert_eq!(first("if (a) click('Go');"), Value::Null);
        // A call that is all there begins at once.
        assert_eq!(first("click('a) b', {double: true})"), json!({"code": "click('a) b', {double: true})", "early": true}));
        assert_eq!(first("// (it)\nawait see('x')"), json!({"code": "// (it)\nawait see('x')", "early": true}));
        for s in ["if (a)", "while (a)", "function a()", "const a = b()", "a().b()", "click('Go').", "async (a)", "(a)(b)", "click('Go'"] {
            assert_eq!(first(s), Value::Null, "{s}");
        }
        // With what follows it the statement comes once more, and only once the call itself.
        assert_eq!(c.feed("x()").len() + c.feed("  ").len(), 0);
        assert_eq!(c.feed(";").len(), 1);
        assert_eq!(c.feed("see('x')"), [json!({"code": "see('x')", "early": true})]);
        assert_eq!(c.feed("\\n .map(y)").len(), 0);
        assert_eq!(c.feed("\"}"), [json!({"code": "see('x')\n .map(y)", "last": true})]);
    }
    #[test]
    fn text_on_its_way() {
        let at = |s: &str| {
            let mut c = Code::default();
            c.feed(json!({ "code": s }).to_string().trim_end_matches("\"}"));
            c.writing().map(|v| v["text"].as_str().unwrap().to_string())
        };
        assert_eq!(at("say(\"hello th").as_deref(), Some("hello th"));
        assert_eq!(at("open('x')\ntype(\"Notes\", `dear a").as_deref(), Some("dear a"));
        assert_eq!(at("say(`it is ${x} and"), None);
        assert_eq!(at("say(\"done\")"), None);
        assert_eq!(at("if (x) say(\"hel"), None);
        assert_eq!(at("say({color: 'red', at: [60, 420, 1400, 120], box: false}, \"hel").as_deref(), Some("hel"));
        assert_eq!(at("say({color: c}, \"hel"), None);
        assert_eq!(at("say({color: 'red', at: [60"), None);
        assert_eq!(value("{at: [60, 4.5], 'box': false,} x").unwrap(), (json!({"at": [60, 4.5], "box": false}), " x"));
    }
}
