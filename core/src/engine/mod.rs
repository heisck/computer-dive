//! The AI behind it, whichever it is. Every engine reports in Claude Code's stream events, which is what the brain reads.
mod claude;
mod codex;
mod gemini;
mod openai;

use crate::app::Out;
use crate::settings::{Choice, Provider};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot};

pub enum Cmd {
    /// What the user said; also while a turn is running.
    User(String),
    /// The same with a picture of the screen (JPEG). Those that can't take it leave it out.
    Seen(String, Vec<u8>),
    Interrupt,
    /// Forget the conversation. Answered with a `result`, like a turn.
    Clear,
}

pub enum Msg {
    Event(Value),
    /// A tool call for the core to carry out, from engines that don't go through `dive mcp`.
    Call { name: String, args: Value, id: String, reply: oneshot::Sender<Result<Out>> },
    /// The engine can't go on.
    Gone(String),
}

pub struct Spec {
    pub choice: Choice,
    pub system: String,
    /// The token `dive mcp` shows the core. Without one the engine gets no tools.
    pub token: Option<String>,
    /// Set when a program said the job is done, so the model isn't asked again after it.
    pub over: Arc<AtomicBool>,
}

/// A running engine; dropping it ends it.
pub struct Engine(mpsc::UnboundedSender<Cmd>);

impl Engine {
    pub fn send(&self, c: Cmd) -> Result<()> {
        self.0.send(c).map_err(|_| anyhow!("the AI is not running"))
    }
}

type Cmds = mpsc::UnboundedReceiver<Cmd>;
type Msgs = mpsc::UnboundedSender<Msg>;

pub async fn start(spec: Spec) -> Result<(Engine, mpsc::UnboundedReceiver<Msg>)> {
    let ((tx, cmds), (out, rx)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
    let handshake = async {
        match spec.choice.provider {
            Provider::Claude => claude::start(&spec, cmds, out),
            Provider::Codex => codex::start(&spec, cmds, out).await,
            Provider::Gemini => gemini::start(&spec, cmds, out).await,
            Provider::Openai => openai::start(&spec, cmds, out).await,
        }
    };
    let name = spec.choice.provider.name();
    tokio::time::timeout(Duration::from_secs(40), handshake).await.map_err(|_| anyhow!("{name} didn't answer within 40 s while starting"))??;
    Ok((Engine(tx), rx))
}

/// Notes how long the way to the service and back takes, apart from the model: one connection, with nothing sent over it. At most every 10 s.
pub fn way(c: &Choice) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let to = match c.provider {
        Provider::Claude => Some(("api.anthropic.com".to_string(), 443)),
        Provider::Codex => Some(("chatgpt.com".to_string(), 443)),
        Provider::Gemini => None,
        Provider::Openai => c.url.as_deref().and_then(|u| reqwest::Url::parse(u).ok()).and_then(|u| Some((u.host_str()?.to_string(), u.port_or_known_default()?))),
    };
    let Some(to) = to else { return };
    let mut last = LAST.lock().unwrap();
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
        return;
    }
    *last = Some(std::time::Instant::now());
    tokio::spawn(async move {
        let reach = async {
            // Finding the address is not part of it: a connection that is open already has done that.
            let at = tokio::net::lookup_host(to).await?.next().ok_or(std::io::ErrorKind::NotFound)?;
            let t = std::time::Instant::now();
            tokio::net::TcpStream::connect(at).await.map(|_| t)
        };
        match tokio::time::timeout(Duration::from_secs(5), reach).await {
            Ok(Ok(t)) => crate::record::since("network: there and back", t, Value::Null),
            Ok(Err(e)) => crate::record::failed("network", json!({"why": e.to_string()})),
            Err(_) => crate::record::failed("network", json!({"why": "no connection within 5 s"})),
        }
    });
}

/// Asks the web, beside the conversation.
pub async fn look_up(c: &Choice, question: &str) -> Result<String> {
    if c.provider != Provider::Claude {
        bail!("not with this AI; search for it in the browser, in a tab of its own");
    }
    claude::look_up(c.model(), question).await
}

/// Someone to think something over on the side, who can look things up where the provider allows it.
pub async fn advisor(c: &Choice, system: &str) -> Result<(Engine, mpsc::UnboundedReceiver<Msg>)> {
    let spec = Spec { choice: c.clone(), system: system.into(), token: None, over: Default::default() };
    if c.provider != Provider::Claude {
        return start(spec).await;
    }
    let ((tx, cmds), (out, rx)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
    // Not WebFetch: it is shown what was on the screen, and a page could talk it into carrying that away in an address.
    claude::begin(&spec, "WebSearch", cmds, out)?;
    Ok((Engine(tx), rx))
}

/// The first of the CLIs that is installed and signed in; Claude if none is, so its error is what is said.
pub async fn detect() -> Provider {
    for p in [Provider::Claude, Provider::Codex, Provider::Gemini] {
        if signed_in(p).await.is_ok() {
            return p;
        }
    }
    eprintln!("dive: no AI CLI is installed and signed in (claude, codex, agy); or use a server with --url and --model");
    Provider::Claude
}

pub async fn has_claude() -> bool {
    signed_in(Provider::Claude).await.is_ok()
}

async fn signed_in(p: Provider) -> Result<()> {
    match p {
        Provider::Claude => claude::signed_in().await,
        Provider::Codex => codex::signed_in().await,
        Provider::Gemini => gemini::models().await.map(drop),
        Provider::Openai => Ok(()),
    }
}

/// A word about the provider's state, and its models with whether each is the account's default.
pub async fn models(c: &Choice) -> Result<(String, Vec<(String, bool)>)> {
    let work = async {
        Ok(match c.provider {
            Provider::Claude => {
                claude::signed_in().await?;
                ("signed in".into(), claude::MODELS.iter().map(|m| (m.to_string(), false)).collect())
            }
            Provider::Codex => {
                codex::signed_in().await?;
                ("signed in".into(), codex::models().await?)
            }
            Provider::Gemini => ("signed in".into(), gemini::models().await?),
            Provider::Openai => openai::models(c).await?,
        })
    };
    tokio::time::timeout(Duration::from_secs(20), work).await.map_err(|_| anyhow!("no answer within 20 s"))?
}

/// Runs a CLI to the end and returns what it printed.
async fn run(name: &str, c: &mut Command) -> Result<std::process::Output> {
    c.stdin(std::process::Stdio::null()).env_remove("DIVE_TOKEN").kill_on_drop(true);
    tokio::time::timeout(Duration::from_secs(15), c.output()).await.map_err(|_| anyhow!("`{name}` didn't answer within 15 s"))?.map_err(|e| missing(name, e))
}

fn missing(name: &str, e: std::io::Error) -> anyhow::Error {
    if e.kind() == std::io::ErrorKind::NotFound { anyhow!("`{name}` isn't installed (not on PATH)") } else { anyhow!("starting `{name}`: {e}") }
}

/// The MCP server entry that leads the CLI's tool calls back to this core.
fn mcp(token: &str) -> Result<(std::path::PathBuf, [(&'static str, String); 3])> {
    Ok((std::env::current_exe()?, [("DIVE_SOCK", crate::paths::socket().to_string_lossy().into_owned()), ("DIVE_TOKEN", token.into()), ("DIVE_WORKER", "lead".into())]))
}

/// A private folder, made if need be.
fn folder(p: std::path::PathBuf) -> Result<std::path::PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&p).with_context(|| format!("making {}", p.display()))?;
    Ok(p)
}

/// Lets a CLI in a private home use the sign-in of the user's own, and keep it up to date there.
fn link(from: &std::path::Path, to: &std::path::Path) -> Result<()> {
    if std::fs::read_link(to).is_ok_and(|t| t != from) {
        std::fs::remove_file(to)?;
    }
    if from.exists() && std::fs::symlink_metadata(to).is_err() {
        std::os::unix::fs::symlink(from, to).with_context(|| format!("linking {}", to.display()))?;
    }
    Ok(())
}

// The events, in the words of Claude Code's stream-json.
fn stream(event: Value) -> Value {
    json!({"type": "stream_event", "event": event})
}
/// A turn begins.
fn init() -> Value {
    json!({"type": "system", "subtype": "init"})
}
/// The model starts a new message; `context` is how long the conversation has become, in tokens.
fn message(context: u64) -> Value {
    stream(json!({"type": "message_start", "message": {"usage": {"input_tokens": context}}}))
}
fn say(text: &str) -> Value {
    stream(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}}))
}
fn tool_start(index: usize, id: &str, name: &str) -> Value {
    stream(json!({"type": "content_block_start", "index": index, "content_block": {"type": "tool_use", "id": id, "name": format!("mcp__pc__{name}")}}))
}
fn tool_input(index: usize, piece: &str) -> Value {
    stream(json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": piece}}))
}
fn tool_stop(index: usize) -> Value {
    stream(json!({"type": "content_block_stop", "index": index}))
}
/// The turn is over; `steps` is how many times the model answered in it.
fn result(steps: u32, error: Option<String>) -> Value {
    json!({"type": "result", "subtype": if error.is_some() { "error" } else { "success" }, "is_error": error.is_some(), "result": error, "num_turns": steps})
}

/// A CLI that talks in JSON lines.
struct Proc {
    _child: Child,
    stdin: ChildStdin,
    out: Lines<BufReader<ChildStdout>>,
    /// The last thing it complained about, for the error message.
    complaint: Arc<Mutex<String>>,
}

impl Proc {
    fn spawn(name: &str, mut c: Command) -> Result<Proc> {
        use std::process::Stdio;
        c.env_remove("DIVE_TOKEN").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        let mut child = c.spawn().map_err(|e| missing(name, e))?;
        let complaint = Arc::new(Mutex::new(String::new()));
        let (seen, mut err) = (complaint.clone(), BufReader::new(child.stderr.take().unwrap()).lines());
        tokio::spawn(async move {
            while let Ok(Some(l)) = err.next_line().await {
                if !l.trim().is_empty() {
                    *seen.lock().unwrap() = l.trim().chars().take(200).collect();
                }
            }
        });
        let (stdin, out) = (child.stdin.take().unwrap(), BufReader::with_capacity(1 << 16, child.stdout.take().unwrap()).lines());
        Ok(Proc { _child: child, stdin, out, complaint })
    }

    async fn write(&mut self, v: &Value) -> Result<()> {
        crate::mcp::line(&mut self.stdin, v).await
    }

    /// The next message; None once it has gone. Safe to drop half-way.
    async fn read(&mut self) -> Option<Value> {
        while let Ok(Some(l)) = self.out.next_line().await {
            if let Ok(v) = serde_json::from_str(&l) {
                return Some(v);
            }
        }
        None
    }

    fn why(&self, name: &str) -> String {
        let c = self.complaint.lock().unwrap();
        format!("{name} stopped{}", if c.is_empty() { String::new() } else { format!(": {c}") })
    }

    /// One request and its answer, for setting up.
    async fn rpc(&mut self, name: &str, method: &str, params: Value) -> Result<Value> {
        self.write(&json!({"jsonrpc": "2.0", "id": method, "method": method, "params": params})).await.ok();
        loop {
            let Some(mut m) = self.read().await else {
                // Its last words may still be on their way.
                tokio::time::sleep(Duration::from_millis(50)).await;
                bail!("{}", self.why(name))
            };
            if m["id"] == method && m["method"].is_null() {
                if !m["error"].is_null() {
                    bail!("{name} refused {method}: {}", m["error"]["message"].as_str().unwrap_or("no reason given"));
                }
                return Ok(m["result"].take());
            }
        }
    }
}

/// What a protocol wants done next.
enum Do {
    Send(Value),
    Emit(Value),
    /// Run a tool in the core and answer request `request` with what it returns.
    Call { request: Value, name: String, args: Value, id: String },
}

/// One CLI's way of talking, as a state machine, so it can be tested on recorded lines.
trait Protocol: Send + 'static {
    fn command(&mut self, c: Cmd) -> Vec<Do>;
    fn message(&mut self, m: Value) -> Vec<Do>;
    fn answer(&mut self, _request: Value, _result: Result<Out>) -> Value {
        Value::Null
    }
}

/// Carries messages between the brain, the protocol and the process until one of them goes.
fn drive(name: &'static str, mut proc: Proc, mut p: impl Protocol, mut cmds: Cmds, out: Msgs) {
    tokio::spawn(async move {
        let (answer, mut answers) = mpsc::unbounded_channel::<(Value, Result<Out>)>();
        loop {
            let todo = tokio::select! {
                c = cmds.recv() => match c { Some(c) => p.command(c), None => return },
                m = proc.read() => match m { Some(m) => p.message(m), None => break },
                Some((request, result)) = answers.recv() => vec![Do::Send(p.answer(request, result))],
            };
            for d in todo {
                match d {
                    Do::Send(v) => {
                        if proc.write(&v).await.is_err() {
                            break;
                        }
                    }
                    Do::Emit(v) => {
                        let _ = out.send(Msg::Event(v));
                    }
                    Do::Call { request, name, args, id } => {
                        let (reply, result) = oneshot::channel();
                        let _ = out.send(Msg::Call { name, args, id, reply });
                        let answer = answer.clone();
                        tokio::spawn(async move {
                            let _ = answer.send((request, result.await.unwrap_or_else(|_| Err(anyhow!("the tool stopped without an answer")))));
                        });
                    }
                }
            }
        }
        let _ = out.send(Msg::Gone(proc.why(name)));
    });
}
