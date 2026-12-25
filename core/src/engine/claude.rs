//! Claude Code, which speaks the brain's language already.
use super::{Cmd, Cmds, Do, Msgs, Proc, Protocol, Spec, drive, mcp, run};
use anyhow::{Result, bail};
use base64::Engine as _;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::process::Command;

/// The CLI has no way to list them.
pub const MODELS: &[&str] = &["claude-sonnet-5-6", "claude-opus-5-6", "claude-haiku-5-5", "claude-fable-5-2"];

pub async fn signed_in() -> Result<()> {
    let o = run("claude", Command::new("claude").args(["auth", "status"])).await?;
    // It also prints who is signed in, so none of it is passed on.
    if serde_json::from_slice::<Value>(&o.stdout).is_ok_and(|v| v["loggedIn"] == true) {
        return Ok(());
    }
    bail!("Claude Code isn't signed in: run `claude auth login`")
}

pub fn start(spec: &Spec, cmds: Cmds, out: Msgs) -> Result<()> {
    begin(spec, "", cmds, out)
}

/// The CLI, without what belongs to a Claude session that we may have been started from. A plugin of that one is loaded here too, and if it
/// looks at tool calls, the CLI holds each program back until all of it is written.
fn cli() -> Command {
    let mut c = Command::new("claude");
    let inside = std::env::var_os("CLAUDECODE").is_some();
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy().into_owned();
        if k == "CLAUDE_CODE_PLUGIN_DIRS" || inside && k.starts_with("CLAUDE") && !["CLAUDE_CONFIG_DIR", "CLAUDE_CODE_OAUTH_TOKEN"].contains(&k.as_str()) {
            c.env_remove(k);
        }
    }
    c
}

/// With tools of the CLI's own, by name.
pub fn begin(spec: &Spec, tools: &str, cmds: Cmds, out: Msgs) -> Result<()> {
    let dir = crate::paths::runtime();
    let c = &spec.choice;
    let mut cli = cli();
    cli.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"])
        .args(["--model", c.model(), "--effort", c.effort()])
        // What it thinks isn't asked for: the program would only begin once somebody had summed the thinking up, 0.8 s later. DIVE_THOUGHTS=1 has it in the session log.
        .args(["--thinking-display", if std::env::var_os("DIVE_THOUGHTS").is_some() { "summarized" } else { "omitted" }])
        .args(["--strict-mcp-config", "--setting-sources", "", "--tools", tools, "--no-session-persistence"])
        .args(["--system-prompt", &spec.system])
        .env("ENABLE_TOOL_SEARCH", "false")
        // Without this the service hands a program over only when it is whole, 2.4 ms later for each letter of it.
        .env("CLAUDE_CODE_ENABLE_FINE_GRAINED_TOOL_STREAMING", "1")
        // About its folder, its shell and how to write scripts, none of which is ours.
        .env("CLAUDE_CODE_DISABLE_ENVIRONMENT_INFO", "1")
        .env("MCP_TOOL_TIMEOUT", "900000")
        // After some silent steps it tells the model to keep the user updated; here the label under the icon does that.
        .env("CLAUDE_CODE_SILENT_TURN_REMINDER_TURNS", "1000000")
        .env("CLAUDE_CODE_SILENT_TURN_REMINDER_SECONDS", "1000000")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        // A request that got lost on the way is sent again after this. The first sign of an answer takes 1.1 s, the slowest of 622 took 3.7 s; one never came for 52 s.
        .env("API_TIMEOUT_MS", "15000")
        .current_dir(&dir);
    if !tools.is_empty() {
        cli.args(["--allowedTools", tools]);
    }
    if let Some(token) = &spec.token {
        let (exe, env) = mcp(token)?;
        let cfg = json!({"mcpServers": {"pc": {"command": exe, "args": ["mcp"], "env": env.into_iter().map(|(k, v)| (k.to_string(), Value::from(v))).collect::<serde_json::Map<_, _>>()}}});
        let path = dir.join("mcp.json");
        crate::brain::write_private(&path, &cfg.to_string())?;
        cli.arg("--mcp-config").arg(&path).args(["--allowedTools", "mcp__pc__*"]);
    }
    drive("Claude Code", Proc::spawn("claude", cli)?, Claude { halts: 0, over: spec.over.clone(), hook: spec.token.is_some() }, cmds, out);
    Ok(())
}

/// Finds something out on the web, apart from the conversation and without the user's browser.
pub async fn look_up(model: &str, question: &str) -> Result<String> {
    const HOW: &str = "Look it up on the web and answer in at most 150 words, only what helps to do it. Search once or twice; open a page, a guide or a video's description only if the results don't settle it.";
    let mut cli = cli();
    cli.args(["-p", "--model", model, "--effort", "low", "--strict-mcp-config", "--setting-sources", "", "--tools", "WebSearch,WebFetch", "--allowedTools", "WebSearch,WebFetch"])
        .args(["--no-session-persistence", "--system-prompt", HOW, "--", question])
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env_remove("DIVE_TOKEN")
        .current_dir(crate::paths::runtime())
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let Ok(o) = tokio::time::timeout(std::time::Duration::from_secs(60), cli.output()).await else { bail!("nothing found within 60 s") };
    let (o, text) = (o?, |b: &[u8]| String::from_utf8_lossy(b).trim().to_string());
    if !o.status.success() || o.stdout.is_empty() {
        bail!("looking it up failed: {}", text(&o.stderr).chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect::<String>());
    }
    Ok(text(&o.stdout))
}

struct Claude {
    /// Interrupts so far; each needs an id.
    halts: u32,
    over: Arc<AtomicBool>,
    /// It still has to be told to ask us after every tool call whether to go on.
    hook: bool,
}

fn user(text: &str) -> Value {
    json!({"type": "user", "message": {"role": "user", "content": text}})
}

impl Protocol for Claude {
    fn command(&mut self, c: Cmd) -> Vec<Do> {
        let mut out = vec![];
        if std::mem::take(&mut self.hook) {
            let hooks = json!({"PostToolUse": [{"matcher": "mcp__pc__.*", "hookCallbackIds": ["over"]}]});
            out.push(Do::Send(json!({"type": "control_request", "request_id": "hooks", "request": {"subtype": "initialize", "hooks": hooks}})));
        }
        out.push(Do::Send(match c {
            Cmd::User(t) => user(&t),
            Cmd::Seen(t, j) => {
                let kind = crate::app::mime(&j);
                let data = base64::engine::general_purpose::STANDARD.encode(j);
                json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": t}, {"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}}]}})
            }
            // Done inside the CLI, without a model.
            Cmd::Clear => user("/clear"),
            Cmd::Interrupt => {
                self.halts += 1;
                json!({"type": "control_request", "request_id": format!("i{}", self.halts), "request": {"subtype": "interrupt"}})
            }
        }));
        out
    }

    fn message(&mut self, m: Value) -> Vec<Do> {
        if m["type"] == "control_request" {
            let go_on = !self.over.swap(false, Ordering::SeqCst);
            let r = if go_on { json!({}) } else { json!({"continue": false, "stopReason": "the job is done and the user has seen it"}) };
            return vec![Do::Send(json!({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": r}}))];
        }
        vec![Do::Emit(m)]
    }
}
