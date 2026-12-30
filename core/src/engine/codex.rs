//! ChatGPT through `codex app-server`: one warm process, one thread kept in memory, our tools as its "dynamic tools".
use super::{Cmd, Cmds, Do, Msgs, Proc, Protocol, Spec, drive, folder, init, link, message, result, run, say, tool_input, tool_start, tool_stop};
use crate::app::Out;
use crate::paths;
use crate::settings::text;
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::process::Command;
use tokio::sync::OnceCell;

/// Everything of its own that could act, read the user's files or add to the prompt.
const OFF: &[&str] = &["shell_tool", "unified_exec", "browser_use", "in_app_browser", "computer_use", "apps", "hooks", "plugins", "remote_plugin", "memories", "goals", "multi_agent", "image_generation", "skill_search", "tool_suggest", "view_image", "sleep_tool"];
const SETTINGS: &[&str] = &["web_search=\"disabled\"", "include_permissions_instructions=false", "include_environment_context=false", "include_apps_instructions=false", "include_collaboration_mode_instructions=false", "skills.include_instructions=false", "project_doc_max_bytes=0"];

pub async fn signed_in() -> Result<()> {
    let o = run("codex", Command::new("codex").args(["login", "status"])).await?;
    if !o.status.success() {
        bail!("Codex isn't signed in: run `codex login`");
    }
    Ok(())
}

fn users_home() -> PathBuf {
    std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".codex"))
}

/// Our own Codex folder, so the user's instructions, plugins, hooks and MCP servers stay out; only the sign-in is
/// shared. None when the sign-in is kept in the keyring, which is tied to the user's folder.
fn private_home() -> Result<Option<PathBuf>> {
    let auth = users_home().join("auth.json");
    if !auth.exists() {
        return Ok(None);
    }
    let home = folder(paths::data().join("codex"))?;
    link(&auth, &home.join("auth.json"))?;
    Ok(Some(home))
}

fn codex(home: Option<&PathBuf>) -> Command {
    let mut c = Command::new("codex");
    if let Some(h) = home {
        c.env("CODEX_HOME", h);
    }
    c.current_dir(paths::runtime());
    c
}

/// Codex's model list, with each model set to call tools directly (most are set to write scripts that call them,
/// which is slower and lets a slip lose the call) and without sub-agents, patching or search.
fn plain(mut catalog: Value) -> Option<Value> {
    for m in catalog["models"].as_array_mut()? {
        for k in ["tool_mode", "multi_agent_version", "apply_patch_tool_type"] {
            m[k] = Value::Null;
        }
        for k in ["supports_search_tool", "include_skills_usage_instructions", "include_apps_usage_instructions", "include_plugin_usage_instructions"] {
            m[k] = false.into();
        }
        m["shell_type"] = "disabled".into();
        m["experimental_supported_tools"] = json!([]);
    }
    Some(catalog)
}

/// Written once a run: the brain and the listeners start side by side, and none may read it half-written.
async fn catalog(home: Option<&PathBuf>) -> Result<Option<&'static PathBuf>> {
    static PATH: OnceCell<Option<PathBuf>> = OnceCell::const_new();
    let write = async {
        let o = run("codex", codex(home).args(["debug", "models"])).await?;
        let Some(catalog) = serde_json::from_slice(&o.stdout).ok().and_then(plain) else {
            eprintln!("dive: this Codex can't list its models (`codex debug models`); its own tools stay as they are");
            return Ok::<_, anyhow::Error>(None);
        };
        let path = paths::runtime().join("codex-models.json");
        crate::brain::write_private(&path, &catalog.to_string())?;
        Ok(Some(path))
    };
    Ok(PATH.get_or_try_init(|| write).await?.as_ref())
}

async fn server() -> Result<Proc> {
    let home = private_home()?;
    let mut c = codex(home.as_ref());
    c.args(["app-server", "--stdio"]);
    for f in OFF {
        c.args(["-c", &format!("features.{f}=false")]);
    }
    for s in SETTINGS {
        c.args(["-c", s]);
    }
    if home.is_none() {
        // The user's own folder: at least their MCP servers are turned off.
        let o = run("codex", codex(None).args(["mcp", "list", "--json"])).await?;
        for s in serde_json::from_slice::<Vec<Value>>(&o.stdout).unwrap_or_default() {
            let name = text(&s["name"]);
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c)) {
                c.args(["-c", &format!("mcp_servers.{name}.enabled=false")]);
            }
        }
    }
    if let Some(path) = catalog(home.as_ref()).await? {
        c.args(["-c", &format!("model_catalog_json={}", json!(path))]);
    }
    let mut p = Proc::spawn("codex", c)?;
    p.rpc("Codex", "initialize", json!({"clientInfo": {"name": "computer-dive", "version": env!("CARGO_PKG_VERSION")}, "capabilities": {"experimentalApi": true}})).await?;
    p.write(&json!({"jsonrpc": "2.0", "method": "initialized"})).await?;
    let a = p.rpc("Codex", "account/read", json!({})).await?;
    if a["account"].is_null() && a["requiresOpenaiAuth"] != false {
        bail!("Codex isn't signed in: run `codex login`");
    }
    Ok(p)
}

async fn list(p: &mut Proc) -> Result<Vec<(String, bool)>> {
    let r = p.rpc("Codex", "model/list", json!({})).await?;
    Ok(r["data"].as_array().into_iter().flatten().map(|m| (text(&m["id"]).to_string(), m["isDefault"] == true)).collect())
}

pub async fn models() -> Result<Vec<(String, bool)>> {
    list(&mut server().await?).await
}

/// The model to use, given what the account has. Only an unasked-for default may be swapped for another.
fn pick(wanted: &str, asked: bool, have: &[(String, bool)]) -> Result<String> {
    if have.iter().any(|m| m.0 == wanted) {
        return Ok(wanted.into());
    }
    let names = have.iter().map(|m| m.0.as_str()).collect::<Vec<_>>().join(", ");
    if asked {
        bail!("this Codex account has no model {wanted:?}; it has: {names}");
    }
    let other = have.iter().find(|m| m.1).or(have.first()).context("this Codex account lists no models")?;
    Ok(other.0.clone())
}

fn thread_params(model: &str, system: &str, tools: bool) -> Value {
    let mut p = json!({"model": model, "cwd": paths::runtime(), "ephemeral": true, "approvalPolicy": "never", "sandbox": "read-only", "environments": [], "baseInstructions": system});
    if tools {
        let list = crate::prompt::tools();
        p["dynamicTools"] = list.as_array().into_iter().flatten().map(|t| json!({"type": "function", "name": t["name"], "description": t["description"], "inputSchema": t["inputSchema"]})).collect();
    }
    p
}

pub async fn start(spec: &Spec, cmds: Cmds, out: Msgs) -> Result<()> {
    let mut p = server().await?;
    let c = &spec.choice;
    let model = pick(c.model(), c.model.is_some(), &list(&mut p).await?)?;
    if model != c.model() {
        eprintln!("dive: this Codex account has no {}; using {model} ({})", c.model(), c.effort());
    }
    let params = thread_params(&model, &spec.system, spec.token.is_some());
    let thread = p.rpc("Codex", "thread/start", params.clone()).await?;
    let thread = thread["thread"]["id"].as_str().context("Codex gave no thread")?.to_string();
    drive("Codex", p, Codex::new(thread, c.effort(), params), cmds, out);
    Ok(())
}

#[derive(PartialEq)]
enum Turn {
    Idle,
    /// Asked for, and its id not known yet.
    Starting,
    Running(String),
}

struct Codex {
    thread: String,
    effort: String,
    /// Tool calls not answered yet.
    open: u32,
    params: Value,
    turn: Turn,
    /// Said while a turn was starting or ending, not yet handed over.
    queue: Vec<String>,
    /// What was handed to a running turn, until it is known to have got there.
    steered: HashMap<String, String>,
    stop: bool,
    context: u64,
    /// All tokens of the thread so far, and as many as there were when the turn began.
    used: [u64; 3],
    before: [u64; 3],
    steps: u32,
    n: u64,
    /// A thread started ahead for the next `Clear`: a new one takes seconds to be ready.
    spare: Option<String>,
    clearing: bool,
}

impl Codex {
    fn new(thread: String, effort: &str, params: Value) -> Codex {
        Codex { thread, open: 0, effort: effort.into(), params, turn: Turn::Idle, queue: vec![], steered: Default::default(), stop: false, context: 0, used: [0; 3], before: [0; 3], steps: 0, n: 0, spare: None, clearing: false }
    }

    fn request(&mut self, kind: &str, method: &str, params: Value) -> (String, Do) {
        self.n += 1;
        let id = format!("{kind}-{}", self.n);
        (id.clone(), Do::Send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})))
    }

    fn input(text: &str) -> Value {
        json!([{"type": "text", "text": text}])
    }

    fn begin(&mut self, text: &str) -> Vec<Do> {
        self.turn = Turn::Starting;
        self.steps = 0;
        self.before = self.used;
        let params = json!({"threadId": self.thread, "effort": self.effort, "input": Codex::input(text)});
        vec![Do::Emit(init()), self.request("turn", "turn/start", params).1]
    }

    fn steer(&mut self, turn: &str, text: String) -> Do {
        let params = json!({"threadId": self.thread, "expectedTurnId": turn, "input": Codex::input(&text)});
        let (id, send) = self.request("steer", "turn/steer", params);
        self.steered.insert(id, text);
        send
    }

    fn interrupt(&mut self, turn: &str) -> Do {
        let params = json!({"threadId": self.thread, "turnId": turn});
        self.request("interrupt", "turn/interrupt", params).1
    }

    fn end(&mut self, error: Option<String>) -> Vec<Do> {
        self.turn = Turn::Idle;
        self.stop = false;
        let mut over = result(self.steps, error);
        let [read, again, wrote] = [0, 1, 2].map(|i| self.used[i].saturating_sub(self.before[i]));
        over["usage"] = json!({"input_tokens": read.saturating_sub(again), "cache_read_input_tokens": again, "output_tokens": wrote});
        let mut todo = vec![Do::Emit(over)];
        if !self.queue.is_empty() {
            let next = std::mem::take(&mut self.queue).join("\n");
            todo.extend(self.begin(&next));
        }
        todo
    }

    fn spare_thread(&mut self) -> Do {
        let p = self.params.clone();
        self.request("spare", "thread/start", p).1
    }

    /// The answer to a request of ours.
    fn response(&mut self, id: &str, m: &Value) -> Vec<Do> {
        let error = (!m["error"].is_null()).then(|| m["error"]["message"].as_str().unwrap_or("no reason given").to_string());
        match id.split('-').next().unwrap_or_default() {
            "turn" => match error {
                Some(e) => self.end(Some(e)),
                None => {
                    let turn = text(&m["result"]["turn"]["id"]).to_string();
                    self.turn = Turn::Running(turn.clone());
                    if self.stop {
                        return vec![self.interrupt(&turn)];
                    }
                    std::mem::take(&mut self.queue).into_iter().map(|t| self.steer(&turn, t)).collect()
                }
            },
            // Refused when the turn had just ended: then it gets a turn of its own.
            "steer" => match (self.steered.remove(id), error) {
                (Some(t), Some(_)) if self.turn == Turn::Idle => self.begin(&t),
                (Some(t), Some(_)) => {
                    self.queue.push(t);
                    vec![]
                }
                _ => vec![],
            },
            "spare" => {
                self.spare = m["result"]["thread"]["id"].as_str().map(Into::into);
                if !std::mem::take(&mut self.clearing) {
                    return vec![];
                }
                match self.spare.take() {
                    Some(t) => {
                        self.thread = t;
                        vec![Do::Emit(result(0, None)), self.spare_thread()]
                    }
                    None => vec![Do::Emit(result(0, error.or(Some("Codex gave no thread".into()))))],
                }
            }
            _ => vec![],
        }
    }

    /// Something Codex asks of us. Nothing may wait on a person.
    fn asked(&mut self, request: Value, method: &str, p: &Value) -> Vec<Do> {
        let answer = |r: Value| vec![Do::Send(json!({"jsonrpc": "2.0", "id": request, "result": r}))];
        match method {
            "item/tool/call" => {
                self.steps += 1;
                let (name, id, args) = (text(&p["tool"]).to_string(), text(&p["callId"]).to_string(), p["arguments"].clone());
                // Arguments arrive whole; shown as the events a stream would have had, so actions run in written order.
                // Calls made together belong to one message; a new one would mean that the earlier ones are over.
                let mut out = if self.open == 0 { vec![Do::Emit(message(self.context))] } else { vec![] };
                self.open += 1;
                out.extend([Do::Emit(tool_start(0, &id, &name)), Do::Emit(tool_input(0, &args.to_string())), Do::Emit(tool_stop(0)), Do::Call { request, name, args, id }]);
                out
            }
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => answer(json!({"decision": "decline"})),
            "applyPatchApproval" | "execCommandApproval" => answer(json!({"decision": "denied"})),
            "item/permissions/requestApproval" => answer(json!({"permissions": {}})),
            "mcpServer/elicitation/request" => answer(json!({"action": "decline"})),
            "item/tool/requestUserInput" => answer(json!({"answers": {}})),
            _ => vec![Do::Send(json!({"jsonrpc": "2.0", "id": request, "error": {"code": -32601, "message": "not available in Computer Dive"}}))],
        }
    }
}

impl Protocol for Codex {
    fn command(&mut self, c: Cmd) -> Vec<Do> {
        match c {
            Cmd::User(t) | Cmd::Seen(t, _) => match &self.turn {
                Turn::Idle => self.begin(&t),
                Turn::Starting => {
                    self.queue.push(t);
                    vec![]
                }
                Turn::Running(turn) => {
                    let turn = turn.clone();
                    vec![self.steer(&turn, t)]
                }
            },
            Cmd::Interrupt => {
                self.queue.clear();
                self.steered.clear();
                match &self.turn {
                    Turn::Running(turn) => {
                        let turn = turn.clone();
                        vec![self.interrupt(&turn)]
                    }
                    Turn::Starting => {
                        self.stop = true;
                        vec![]
                    }
                    Turn::Idle => vec![],
                }
            }
            Cmd::Clear => {
                self.context = 0;
                self.used = [0; 3];
                match self.spare.take() {
                    Some(t) => {
                        self.thread = t;
                        vec![Do::Emit(result(0, None)), self.spare_thread()]
                    }
                    None => {
                        self.clearing = true;
                        vec![self.spare_thread()]
                    }
                }
            }
        }
    }

    fn message(&mut self, m: Value) -> Vec<Do> {
        let method = text(&m["method"]);
        if method.is_empty() {
            return self.response(text(&m["id"]), &m);
        }
        let p = &m["params"];
        if !m["id"].is_null() {
            return self.asked(m["id"].clone(), method, p);
        }
        if p["threadId"].as_str().is_some_and(|t| t != self.thread) {
            return vec![];
        }
        match method {
            "item/started" if p["item"]["type"] == "agentMessage" => {
                self.steps += 1;
                vec![Do::Emit(message(self.context))]
            }
            "item/agentMessage/delta" => vec![Do::Emit(say(text(&p["delta"])))],
            "thread/tokenUsage/updated" => {
                self.context = p["tokenUsage"]["last"]["inputTokens"].as_u64().unwrap_or(self.context);
                let total = &p["tokenUsage"]["total"];
                self.used = ["inputTokens", "cachedInputTokens", "outputTokens"].map(|k| total[k].as_u64().unwrap_or(0));
                vec![]
            }
            "turn/completed" => {
                let error = (p["turn"]["status"] == "failed").then(|| p["turn"]["error"]["message"].as_str().unwrap_or("Codex gave no reason").to_string());
                self.end(error)
            }
            "error" | "warning" => {
                crate::trace(&format!("codex {method} {p}"));
                vec![]
            }
            _ => vec![],
        }
    }

    fn answer(&mut self, request: Value, r: Result<Out>) -> Value {
        self.open = self.open.saturating_sub(1);
        let (ok, items) = match r.map_err(|e| anyhow!("{e:#}")) {
            Ok(Out::Text(t)) => (true, json!([{"type": "inputText", "text": t}])),
            Ok(Out::Image(n, j)) => (true, json!([{"type": "inputText", "text": n}, {"type": "inputImage", "imageUrl": format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(j))}])),
            Err(e) => (false, json!([{"type": "inputText", "text": e.to_string()}])),
        };
        json!({"jsonrpc": "2.0", "id": request, "result": {"success": ok, "contentItems": items}})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(c: &mut Codex, lines: &str) -> Vec<Do> {
        lines.lines().filter(|l| !l.trim().is_empty()).flat_map(|l| c.message(serde_json::from_str(l).unwrap())).collect()
    }
    fn events(d: &[Do]) -> Vec<String> {
        d.iter().filter_map(|d| if let Do::Emit(v) = d { Some(v["event"]["type"].as_str().or(v["type"].as_str()).unwrap().to_string()) } else { None }).collect()
    }
    fn sent(d: &[Do]) -> Vec<&Value> {
        d.iter().filter_map(|d| if let Do::Send(v) = d { Some(v) } else { None }).collect()
    }
    fn new() -> Codex {
        Codex::new("th".into(), "high", json!({}))
    }

    /// Lines as codex-cli 0.177.3 sent them, shortened.
    #[test]
    fn a_turn_with_a_tool_call() {
        let mut c = new();
        let d = c.command(Cmd::User("click it".into()));
        assert_eq!(events(&d), ["system"]);
        assert_eq!(sent(&d)[0]["method"], "turn/start");
        let d = run(&mut c, r#"
            {"id":"turn-1","result":{"turn":{"id":"T1","items":[],"status":"inProgress"}}}
            {"method":"item/started","params":{"threadId":"th","item":{"type":"userMessage","id":"u"}}}
            {"method":"item/tool/call","id":0,"params":{"threadId":"th","turnId":"T1","callId":"call_1","tool":"act","arguments":{"actions":[{"do":"click","on":"Subscribe"}]}}}"#);
        assert_eq!(events(&d), ["message_start", "content_block_start", "content_block_delta", "content_block_stop"]);
        let Some(Do::Call { request, name, id, .. }) = d.last() else { panic!("no call") };
        assert_eq!((name.as_str(), id.as_str()), ("act", "call_1"));
        let a = c.answer(request.clone(), Ok(Out::Image("pic".into(), vec![1])));
        assert_eq!((a["id"].as_u64(), a["result"]["success"].as_bool(), a["result"]["contentItems"][1]["type"].as_str()), (Some(0), Some(true), Some("inputImage")));
        let d = run(&mut c, r#"
            {"method":"thread/tokenUsage/updated","params":{"threadId":"th","turnId":"T1","tokenUsage":{"last":{"inputTokens":406},"total":{"inputTokens":1143,"cachedInputTokens":1000,"outputTokens":9}}}}
            {"method":"item/started","params":{"threadId":"th","item":{"type":"agentMessage","id":"m","text":""}}}
            {"method":"item/agentMessage/delta","params":{"threadId":"th","itemId":"m","delta":"Done."}}
            {"method":"turn/completed","params":{"threadId":"th","turn":{"id":"T1","status":"completed","error":null}}}"#);
        assert_eq!(events(&d), ["message_start", "content_block_delta", "result"]);
        let Do::Emit(m) = &d[0] else { panic!() };
        assert_eq!(m["event"]["message"]["usage"]["input_tokens"], 406);
        let Some(Do::Emit(r)) = d.last() else { panic!() };
        assert_eq!(r["usage"], json!({"input_tokens": 143, "cache_read_input_tokens": 1000, "output_tokens": 9}));
    }

    #[test]
    fn steering_interrupting_and_what_comes_too_late() {
        let mut c = new();
        c.command(Cmd::User("a".into()));
        // Said before the turn has an id: held, then handed in.
        assert!(c.command(Cmd::User("b".into())).is_empty());
        let d = run(&mut c, r#"{"id":"turn-1","result":{"turn":{"id":"T1"}}}"#);
        assert_eq!((sent(&d)[0]["method"].as_str(), sent(&d)[0]["params"]["expectedTurnId"].as_str()), (Some("turn/steer"), Some("T1")));
        // The turn ends first, so the steer is refused and it gets its own turn.
        let d = run(&mut c, r#"
            {"method":"turn/completed","params":{"threadId":"th","turn":{"id":"T1","status":"completed"}}}
            {"id":"steer-2","error":{"code":-32600,"message":"no active turn to steer"}}"#);
        assert_eq!(events(&d), ["result", "system"]);
        assert_eq!(sent(&d)[0]["params"]["input"][0]["text"], "b");
        // Halted before the id is known: interrupted as soon as it is.
        assert!(c.command(Cmd::Interrupt).is_empty());
        let d = run(&mut c, r#"{"id":"turn-3","result":{"turn":{"id":"T2"}}}"#);
        assert_eq!(sent(&d)[0]["method"], "turn/interrupt");
        let d = run(&mut c, r#"{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"T2","status":"interrupted"}}}"#);
        let Do::Emit(r) = &d[0] else { panic!() };
        assert_eq!(r["is_error"], false);
    }

    #[test]
    fn failures_and_approvals() {
        let mut c = new();
        c.command(Cmd::User("a".into()));
        let d = run(&mut c, r#"{"method":"item/commandExecution/requestApproval","id":7,"params":{"threadId":"th"}}"#);
        assert_eq!(sent(&d)[0]["result"]["decision"], "decline");
        let d = run(&mut c, r#"{"method":"turn/completed","params":{"threadId":"th","turn":{"status":"failed","error":{"message":"usage limit reached"}}}}"#);
        let Do::Emit(r) = &d[0] else { panic!() };
        assert_eq!((r["is_error"].as_bool(), r["result"].as_str()), (Some(true), Some("usage limit reached")));
    }

    #[test]
    fn a_model_the_account_lacks() {
        let have = [("gpt-6-luna".to_string(), true), ("gpt-5.6-luna".to_string(), false)];
        assert_eq!(pick("gpt-6.1-terra", false, &have).unwrap(), "gpt-6-luna");
        assert!(pick("gpt-6.1-terra", true, &have).unwrap_err().to_string().contains("gpt-5.6-luna"));
        assert_eq!(pick("gpt-5.6-luna", true, &have).unwrap(), "gpt-5.6-luna");
    }

    #[test]
    fn catalog_models_call_tools_directly() {
        let c = plain(json!({"models": [{"slug": "a", "tool_mode": "code_mode_only", "shell_type": "unified_exec"}]})).unwrap();
        assert!(c["models"][0]["tool_mode"].is_null() && c["models"][0]["shell_type"] == "disabled" && c["models"][0]["slug"] == "a");
    }
}
