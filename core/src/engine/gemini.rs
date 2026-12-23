//! Gemini through the Antigravity CLI's `agy acp` (Agent Client Protocol), in a home folder of our own so none of the
//! user's rules, skills or hooks come along. Our tools reach it through `dive mcp`.
use super::{Cmd, Cmds, Do, Msgs, Proc, Protocol, Spec, drive, folder, init, link, mcp, message, result, run, say};
use crate::paths;
use crate::settings::text;
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::process::Command;

const SIGN_IN: &str = "Antigravity isn't signed in: run `agy` and sign in";

fn parse_models(out: &str) -> Vec<(String, bool)> {
    out.lines().filter_map(|l| l.split_once('\t')).map(|(id, _)| (id.trim().to_string(), false)).collect()
}

pub async fn models() -> Result<Vec<(String, bool)>> {
    let o = run("agy", Command::new("agy").arg("models")).await?;
    let list = parse_models(&String::from_utf8_lossy(&o.stdout));
    if list.is_empty() {
        bail!("{SIGN_IN}");
    }
    Ok(list)
}

/// The sign-in is in the keyring, or else in a file that is shared with our home.
fn home() -> Result<PathBuf> {
    let home = folder(paths::data().join("agy"))?;
    let users = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".gemini/antigravity-cli");
    let ours = folder(home.join(".gemini/antigravity-cli"))?;
    for f in ["antigravity-oauth-token", "antigravity-oauth-token-unified"] {
        link(&users.join(f), &ours.join(f))?;
    }
    Ok(home)
}

/// A custom agent: our prompt in place of the coding one, and no built-in tools.
fn agent(name: &str, system: &str) -> String {
    // Its own top-level headings would split the prompt into sections.
    let body = system.replace("\n# ", "\n## ");
    format!("---\nname: {name}\ndescription: Computer Dive\ntools: []\nmainAgent: true\nsubagent: false\ncommandExecutionPolicy: off\n---\n# Instructions\n\n{body}\n")
}

pub async fn start(spec: &Spec, cmds: Cmds, out: Msgs) -> Result<()> {
    let home = home()?;
    let name = if spec.token.is_some() { "dive" } else { "dive-ear" };
    let dir = folder(home.join(".gemini/config/agents").join(name))?;
    std::fs::write(dir.join("agent.md"), agent(name, &spec.system))?;
    let work = folder(home.join("work"))?;
    let mut c = Command::new("agy");
    c.args(["acp", "--agent", name, "--include-default-customizations=false"]).arg("--log-file").arg(paths::runtime().join(format!("agy-{name}.log")));
    c.env("HOME", &home).env("AGY_CLI_DISABLE_AUTO_UPDATE", "1").current_dir(&work);
    let mut p = Proc::spawn("agy", c)?;
    p.rpc("Antigravity", "initialize", json!({"protocolVersion": 1, "clientCapabilities": {}})).await?;
    let servers = match &spec.token {
        Some(token) => {
            let (exe, env) = mcp(token)?;
            json!([{"name": "pc", "command": exe, "args": ["mcp"], "env": env.map(|(k, v)| json!({"name": k, "value": v}))}])
        }
        None => json!([]),
    };
    // Eager: otherwise the model gets our tools' names only, and looks their arguments up before using them.
    let session = json!({"cwd": work, "mcpServers": servers, "_meta": {"antigravity": {"eagerMcpServers": ["pc"]}}});
    let s = p.rpc("Antigravity", "session/new", session.clone()).await.map_err(|e| if e.to_string().to_lowercase().contains("auth") { anyhow!("{SIGN_IN}") } else { e })?;
    let id = s["sessionId"].as_str().context("Antigravity gave no session")?.to_string();
    let c = &spec.choice;
    let model = model_id(c.model(), c.effort(), &s["models"]["availableModels"])?;
    p.rpc("Antigravity", "session/set_model", json!({"sessionId": id, "modelId": model})).await?;
    drive("Antigravity", p, Gemini::new(id, model, session), cmds, out);
    Ok(())
}

/// Antigravity names the effort as part of the model.
fn model_id(model: &str, effort: &str, have: &Value) -> Result<String> {
    let ids: Vec<&str> = have.as_array().into_iter().flatten().map(|m| text(&m["modelId"])).collect();
    let with = format!("{model}-{effort}");
    match [with.as_str(), model].into_iter().find(|m| ids.contains(m)) {
        Some(m) => Ok(m.into()),
        None => bail!("Antigravity has no model {with:?}; it has: {}", ids.join(", ")),
    }
}

struct Gemini {
    session: String,
    model: String,
    /// What a new session is started with.
    new: Value,
    busy: bool,
    /// The newest prompt: one sent while another runs takes it over, and only the newest one's end ends the turn.
    prompt: u64,
    message: String,
    context: u64,
    steps: u32,
    spare: Option<String>,
    clearing: bool,
}

impl Gemini {
    fn new(session: String, model: String, new: Value) -> Gemini {
        Gemini { session, model, new, busy: false, prompt: 0, message: String::new(), context: 0, steps: 0, spare: None, clearing: false }
    }

    fn send(id: String, method: &str, params: Value) -> Do {
        Do::Send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
    }

    /// Takes over a fresh session and asks for the one after it.
    fn switch(&mut self, to: String) -> Vec<Do> {
        self.session = to;
        let model = json!({"sessionId": self.session, "modelId": self.model});
        vec![Gemini::send("model".into(), "session/set_model", model), Do::Emit(result(0, None)), Gemini::send("spare".into(), "session/new", self.new.clone())]
    }

    fn update(&mut self, u: &Value) -> Vec<Do> {
        match text(&u["sessionUpdate"]) {
            "agent_message_chunk" => {
                let mut todo = vec![];
                let id = text(&u["messageId"]);
                if id != self.message {
                    self.message = id.into();
                    self.steps += 1;
                    todo.push(Do::Emit(message(self.context)));
                }
                todo.push(Do::Emit(say(text(&u["content"]["text"]))));
                todo
            }
            "usage_update" => {
                self.context = u["used"].as_u64().unwrap_or(self.context);
                vec![]
            }
            _ => vec![],
        }
    }
}

impl Protocol for Gemini {
    fn command(&mut self, c: Cmd) -> Vec<Do> {
        match c {
            Cmd::User(t) | Cmd::Seen(t, _) => {
                let mut todo = vec![];
                if !std::mem::replace(&mut self.busy, true) {
                    self.steps = 0;
                    todo.push(Do::Emit(init()));
                }
                self.prompt += 1;
                todo.push(Gemini::send(format!("p{}", self.prompt), "session/prompt", json!({"sessionId": self.session, "prompt": [{"type": "text", "text": t}]})));
                todo
            }
            Cmd::Interrupt if self.busy => vec![Do::Send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session}}))],
            Cmd::Interrupt => vec![],
            Cmd::Clear => {
                self.context = 0;
                match self.spare.take() {
                    Some(s) => self.switch(s),
                    None => {
                        self.clearing = true;
                        vec![Gemini::send("spare".into(), "session/new", self.new.clone())]
                    }
                }
            }
        }
    }

    fn message(&mut self, m: Value) -> Vec<Do> {
        let p = &m["params"];
        match text(&m["method"]) {
            "session/update" if p["sessionId"] == self.session.as_str() => self.update(&p["update"]),
            // Only our own tools may run; nothing waits on a person.
            "session/request_permission" => {
                let (name, args) = (text(&p["toolCall"]["name"]), &p["toolCall"]["args"]);
                let ours = name.starts_with("mcp_pc_") || name == "call_mcp_tool" && args["ServerName"] == "pc";
                let option = p["options"].as_array().into_iter().flatten().find(|o| text(&o["kind"]) == if ours { "allow_once" } else { "reject_once" });
                let outcome = match option {
                    Some(o) => json!({"outcome": "selected", "optionId": o["optionId"]}),
                    None => json!({"outcome": "cancelled"}),
                };
                vec![Do::Send(json!({"jsonrpc": "2.0", "id": m["id"], "result": {"outcome": outcome}}))]
            }
            "" => {
                let id = text(&m["id"]);
                let error = (!m["error"].is_null()).then(|| m["error"]["message"].as_str().unwrap_or("Antigravity gave no reason").to_string());
                if self.busy && id == format!("p{}", self.prompt) {
                    self.busy = false;
                    let stop = text(&m["result"]["stopReason"]);
                    let error = error.or_else(|| (!matches!(stop, "end_turn" | "cancelled")).then(|| format!("Antigravity stopped: {stop}")));
                    return vec![Do::Emit(result(self.steps, error))];
                }
                if id != "spare" {
                    return vec![];
                }
                self.spare = m["result"]["sessionId"].as_str().map(Into::into);
                if !std::mem::take(&mut self.clearing) {
                    return vec![];
                }
                match self.spare.take() {
                    Some(s) => self.switch(s),
                    None => vec![Do::Emit(result(0, error.or(Some("Antigravity gave no session".into()))))],
                }
            }
            method if !m["id"].is_null() => vec![Do::Send(json!({"jsonrpc": "2.0", "id": m["id"], "error": {"code": -32601, "message": format!("{method} is not available in Computer Dive")}}))],
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(g: &mut Gemini, lines: &str) -> Vec<Do> {
        lines.lines().filter(|l| !l.trim().is_empty()).flat_map(|l| g.message(serde_json::from_str(l).unwrap())).collect()
    }
    fn events(d: &[Do]) -> Vec<String> {
        d.iter().filter_map(|d| if let Do::Emit(v) = d { Some(v["event"]["type"].as_str().or(v["type"].as_str()).unwrap().to_string()) } else { None }).collect()
    }

    /// Lines as agy 1.6.1 sent them, shortened.
    #[test]
    fn a_second_prompt_takes_the_turn_over() {
        let mut g = Gemini::new("s".into(), "gemini-helium-high".into(), json!({}));
        assert_eq!(events(&g.command(Cmd::User("open a".into()))), ["system"]);
        assert_eq!(events(&g.command(Cmd::User("also click".into()))), Vec::<String>::new());
        let d = run(&mut g, r#"
            {"jsonrpc":"2.0","method":"session/request_permission","id":1,"params":{"sessionId":"s","toolCall":{"name":"mcp_pc_act"},"options":[{"optionId":"a","kind":"allow_once"},{"optionId":"r","kind":"reject_once"}]}}
            {"jsonrpc":"2.0","result":{"stopReason":"end_turn"},"id":"p1"}
            {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"usage_update","used":3347,"size":1048576}}}
            {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Done."},"messageId":"step-9"}}}
            {"jsonrpc":"2.0","result":{"stopReason":"end_turn"},"id":"p2"}"#);
        let Do::Send(allow) = &d[0] else { panic!() };
        assert_eq!(allow["result"]["outcome"]["optionId"], "a");
        assert_eq!(events(&d), ["message_start", "content_block_delta", "result"]);
    }

    #[test]
    fn other_tools_are_refused_and_cancel_is_not_an_error() {
        let mut g = Gemini::new("s".into(), "m".into(), json!({}));
        g.command(Cmd::User("x".into()));
        let d = run(&mut g, r#"{"method":"session/request_permission","id":2,"params":{"sessionId":"s","toolCall":{"name":"run_command"},"options":[{"optionId":"a","kind":"allow_once"},{"optionId":"r","kind":"reject_once"}]}}"#);
        let Do::Send(refused) = &d[0] else { panic!() };
        assert_eq!(refused["result"]["outcome"]["optionId"], "r");
        let d = run(&mut g, r#"{"method":"session/request_permission","id":3,"params":{"sessionId":"s","toolCall":{"name":"call_mcp_tool","args":{"ServerName":"pc","ToolName":"act"}},"options":[{"optionId":"a","kind":"allow_once"}]}}"#);
        let Do::Send(allowed) = &d[0] else { panic!() };
        assert_eq!(allowed["result"]["outcome"]["optionId"], "a");
        let d = run(&mut g, r#"{"result":{"stopReason":"cancelled"},"id":"p1"}"#);
        let Do::Emit(r) = &d[0] else { panic!() };
        assert_eq!(r["is_error"], false);
    }

    #[test]
    fn models_and_efforts() {
        assert_eq!(parse_models("Fetching available models...\ngemini-helium-high\tGemini Helium (High)\n"), [("gemini-helium-high".to_string(), false)]);
        let have = json!([{"modelId": "gemini-helium-high"}, {"modelId": "gemini-helium-low"}]);
        assert_eq!(model_id("gemini-helium", "low", &have).unwrap(), "gemini-helium-low");
        assert_eq!(model_id("gemini-helium-high", "low", &have).unwrap(), "gemini-helium-high");
        assert!(model_id("gemini-helium", "max", &have).unwrap_err().to_string().contains("gemini-helium-low"));
    }
}
