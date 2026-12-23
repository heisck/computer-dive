//! Any server that speaks OpenAI's chat completions: Ollama, LM Studio, llama.cpp, vLLM, or a hosted one with a key.
//! There is no CLI, so the conversation and the loop of model and tools are kept here.
use super::{Cmd, Cmds, Msg, Msgs, Spec, init, message, result, say, tool_input, tool_start, tool_stop};
use crate::app::Out;
use crate::settings::{Choice, text};
use anyhow::{Result, anyhow, bail};
use base64::Engine as _;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const DEFAULT_URL: &str = "http://localhost:11434/v1";
/// Characters of conversation before old screens, then old exchanges, are dropped. Local models have little room.
const LIMIT: usize = 100_000;
/// A picture costs about this many characters' worth of tokens.
const PICTURE: usize = 6000;
const MOST_STEPS: u32 = 50;

#[derive(Clone)]
struct Server {
    http: reqwest::Client,
    url: String,
    key: Option<String>,
}

impl Server {
    fn new(c: &Choice) -> Result<Server> {
        let key = match &c.key_env {
            Some(name) => Some(crate::settings::key(name).ok_or_else(|| anyhow!("set the environment variable {name} to the server's key"))?),
            None => None,
        };
        let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(8)).read_timeout(Duration::from_secs(600)).build()?;
        Ok(Server { http, url: c.url.as_deref().unwrap_or(DEFAULT_URL).trim_end_matches('/').into(), key })
    }

    /// Sends a request; a refusal comes back as its status and reason, with the key blotted out.
    async fn send(&self, mut r: reqwest::RequestBuilder) -> Result<reqwest::Response, (u16, anyhow::Error)> {
        if let Some(k) = &self.key {
            r = r.bearer_auth(k);
        }
        let resp = r.send().await.map_err(|e| (0, anyhow!("can't reach the model server at {}: is it running? ({})", self.url, root(&e))))?;
        let status = resp.status().as_u16();
        if status < 400 {
            return Ok(resp);
        }
        let body = resp.text().await.unwrap_or_default();
        let why = serde_json::from_str::<Value>(&body).ok().and_then(|v| v["error"]["message"].as_str().or(v["error"].as_str()).or(v["message"].as_str()).map(String::from)).unwrap_or(body);
        let mut why: String = why.trim().chars().take(300).collect();
        if let Some(k) = &self.key {
            why = why.replace(k.as_str(), "***");
        }
        let hint = if matches!(status, 401 | 403) { " (check the key)" } else { "" };
        Err((status, anyhow!("{} answered {status}{hint}: {why}", self.url)))
    }

    async fn models(&self) -> Result<Vec<String>> {
        let r = self.send(self.http.get(format!("{}/models", self.url)).timeout(Duration::from_secs(8))).await.map_err(|e| e.1)?;
        let v: Value = serde_json::from_slice(&r.bytes().await?)?;
        Ok(v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)).collect())
    }
}

/// The last link of an error chain, which says what actually went wrong.
fn root(e: &dyn std::error::Error) -> String {
    e.source().map_or_else(|| e.to_string(), root)
}

pub async fn models(c: &Choice) -> Result<(String, Vec<(String, bool)>)> {
    let s = Server::new(c)?;
    let list = s.models().await?;
    let only = list.len() == 1;
    Ok((s.url.clone(), list.into_iter().map(|m| (m, only)).collect()))
}

#[derive(Default)]
struct ToolCall {
    index: u64,
    id: String,
    name: String,
    args: String,
}

/// One answer, put together from the stream; `feed` turns each chunk into the brain's events.
#[derive(Default)]
struct Reply {
    text: String,
    calls: Vec<ToolCall>,
    tokens: Option<u64>,
    finished: bool,
}

impl Reply {
    fn feed(&mut self, chunk: &Value) -> Result<Vec<Value>> {
        let mut events = vec![];
        if !chunk["error"].is_null() {
            bail!("the model server stopped with: {}", chunk["error"]["message"].as_str().unwrap_or(&chunk["error"].to_string()));
        }
        if let Some(n) = chunk["usage"]["prompt_tokens"].as_u64() {
            self.tokens = Some(n);
        }
        let choice = &chunk["choices"][0];
        self.finished |= choice["finish_reason"].is_string();
        let delta = &choice["delta"];
        if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            self.text.push_str(t);
            events.push(say(t));
        }
        for d in delta["tool_calls"].as_array().into_iter().flatten() {
            let (id, f) = (text(&d["id"]), &d["function"]);
            let index = d["index"].as_u64().unwrap_or(self.calls.last().map_or(0, |c| c.index));
            // Some servers number every call 0, and only the id tells them apart.
            let at = match self.calls.iter().rposition(|c| c.index == index && (id.is_empty() || c.id == id)) {
                Some(at) => at,
                None => {
                    self.calls.push(ToolCall { index, id: id.into(), ..Default::default() });
                    self.calls.len() - 1
                }
            };
            let call = &mut self.calls[at];
            // Some send the arguments as an object, all at once.
            let piece = match &f["arguments"] {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                v => v.to_string(),
            };
            call.args.push_str(&piece);
            if call.name.is_empty() && !text(&f["name"]).is_empty() {
                call.name = text(&f["name"]).into();
                if call.id.is_empty() {
                    call.id = format!("call_{at}_{}", call.name);
                }
                events.push(tool_start(at, &call.id, &call.name));
                if !call.args.is_empty() {
                    events.push(tool_input(at, &call.args));
                }
            } else if !call.name.is_empty() && !piece.is_empty() {
                events.push(tool_input(at, &piece));
            }
        }
        Ok(events)
    }

    fn end(&mut self) -> Vec<Value> {
        (0..self.calls.len()).map(tool_stop).collect()
    }

    fn message(&self) -> Value {
        let mut m = json!({"role": "assistant", "content": self.text});
        if !self.calls.is_empty() {
            m["tool_calls"] = self.calls.iter().map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": if c.args.is_empty() { "{}" } else { &c.args }}})).collect();
        }
        m
    }
}

/// Reads server-sent events, a line at a time.
fn data(line: &[u8]) -> Option<Value> {
    let l = std::str::from_utf8(line).ok()?.trim().strip_prefix("data:")?.trim();
    serde_json::from_str(l).ok()
}

struct Chat {
    server: Server,
    model: String,
    effort: String,
    tools: Value,
    history: Vec<Value>,
    /// Turned on when the server refuses a picture.
    blind: bool,
    context: u64,
    over: Arc<AtomicBool>,
    out: Msgs,
}

fn size(m: &Value) -> usize {
    match m["content"].as_array() {
        Some(parts) => parts.iter().map(|p| if p["type"] == "image_url" { PICTURE } else { p["text"].as_str().map_or(0, str::len) }).sum(),
        None => m["content"].as_str().map_or(0, str::len) + m["tool_calls"].as_array().map_or(0, |c| c.iter().map(|c| c["function"]["arguments"].as_str().map_or(0, str::len) + 60).sum()),
    }
}

/// Replaces what `<screen>` blocks hold.
fn blank_screens(t: &str) -> String {
    let (mut out, mut rest) = (String::new(), t);
    while let Some((a, b)) = rest.split_once("<screen>")
        && let Some((_, after)) = b.split_once("</screen>")
    {
        out += a;
        out += "(an older screen)";
        rest = after;
    }
    out + rest
}

/// Keeps the conversation under `limit`: old screens and pictures go first, then the oldest exchanges. Done rarely
/// and in big steps, since a local server has to re-read everything after the first change.
fn trim(history: &mut Vec<Value>, limit: usize) {
    let total = |h: &[Value]| h.iter().map(size).sum::<usize>();
    if total(history) <= limit {
        return;
    }
    let mut screens = 0;
    for m in history.iter_mut().skip(1).rev() {
        if m["content"].as_str().is_some_and(|t| t.contains("<screen>")) {
            screens += 1;
            if screens > 2 {
                m["content"] = blank_screens(text(&m["content"])).into();
            }
        }
        if m["content"].is_array() && screens > 2 {
            m["content"] = "(a picture that has been dropped)".into();
        }
    }
    // An exchange starts with what the user said; removing whole ones keeps every tool result with its call.
    while total(history) > limit * 2 / 3 {
        let Some(next) = history.iter().skip(2).position(|m| m["role"] == "user" && m["content"].is_string()) else { break };
        history.drain(1..next + 2);
    }
}

impl Chat {
    fn emit(&self, events: impl IntoIterator<Item = Value>) {
        for e in events {
            let _ = self.out.send(Msg::Event(e));
        }
    }

    /// What the user said, joined to what they said just before if the model hasn't answered that.
    fn hear(&mut self, said: &str) {
        match self.history.last_mut() {
            Some(m) if m["role"] == "user" && m["content"].is_string() => m["content"] = format!("{}\n{said}", text(&m["content"])).into(),
            _ => self.history.push(json!({"role": "user", "content": said})),
        }
    }

    /// Sends the conversation and streams the answer. Dropping this closes the connection, which stops the model.
    async fn answer(&mut self) -> Result<Reply> {
        let mut shortened = false;
        loop {
            trim(&mut self.history, LIMIT);
            let mut body = json!({"model": self.model, "messages": self.history, "stream": true, "stream_options": {"include_usage": true}});
            if !self.tools.is_null() {
                body["tools"] = self.tools.clone();
            }
            if !self.effort.is_empty() {
                body["reasoning_effort"] = self.effort.clone().into();
            }
            let request = self.server.http.post(format!("{}/chat/completions", self.server.url)).header("content-type", "application/json").body(serde_json::to_vec(&body)?);
            let mut resp = match self.server.send(request).await {
                Ok(r) => r,
                Err((status, e)) => {
                    let why = e.to_string().to_lowercase();
                    if status == 400 && !self.blind && self.history.iter().any(|m| m["content"].is_array()) {
                        self.blind = true;
                        for m in self.history.iter_mut().filter(|m| m["content"].is_array()) {
                            m["content"] = "(this model can't see pictures)".into();
                        }
                        continue;
                    }
                    if matches!(status, 400 | 413) && !shortened && why.contains("context") {
                        shortened = true;
                        let half = self.history.iter().map(size).sum::<usize>() / 2;
                        trim(&mut self.history, half);
                        continue;
                    }
                    return Err(e);
                }
            };
            let (mut reply, mut buf) = (Reply::default(), Vec::new());
            while let Some(piece) = resp.chunk().await.map_err(|e| anyhow!("the model server's answer broke off: {}", root(&e)))? {
                buf.extend_from_slice(&piece);
                while let Some(n) = buf.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = buf.drain(..=n).collect();
                    if let Some(chunk) = data(&line) {
                        self.emit(reply.feed(&chunk)?);
                    }
                }
            }
            if !reply.finished && reply.text.is_empty() && reply.calls.is_empty() {
                bail!("the model server sent no answer (is {} a chat model?)", self.model);
            }
            self.emit(reply.end());
            return Ok(reply);
        }
    }

    /// Asks the core to run a tool; the text goes back as its result, and a picture is returned besides.
    async fn tool(out: &Msgs, call: &ToolCall) -> (String, Option<Value>) {
        let args = serde_json::from_str::<Value>(if call.args.is_empty() { "{}" } else { &call.args });
        // A program was carried out as it was written, so its result stands whatever the whole looks like.
        if args.is_err() && call.name != "go" {
            return ("FAILED: the arguments weren't valid JSON".into(), None);
        }
        let (reply, result) = tokio::sync::oneshot::channel();
        let _ = out.send(Msg::Call { name: call.name.clone(), args: args.unwrap_or_default(), id: call.id.clone(), reply });
        match result.await {
            Ok(Ok(Out::Text(t))) => (t, None),
            Ok(Ok(Out::Image(n, j))) => {
                let url = format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(j));
                (format!("{n}\nThe picture is in the next message."), Some(json!({"type": "image_url", "image_url": {"url": url}})))
            }
            Ok(Err(e)) => (format!("FAILED: {e:#}"), None),
            Err(_) => ("FAILED: the tool stopped without an answer".into(), None),
        }
    }

    /// One turn: the model and its tools in turns until it has nothing more to do.
    async fn turn(&mut self, cmds: &mut Cmds, pending: &mut Vec<String>) {
        self.emit([init()]);
        let mut steps = 0;
        let error = 'turn: loop {
            for said in std::mem::take(pending) {
                self.hear(&said);
            }
            if steps == MOST_STEPS {
                break Some(format!("stopped after {MOST_STEPS} steps without finishing"));
            }
            steps += 1;
            self.emit([message(self.context)]);
            let reply = match until(cmds, pending, self.answer()).await {
                None => break None,
                Some(Err(e)) => break Some(format!("{e:#}")),
                Some(Ok(r)) => r,
            };
            self.context = reply.tokens.unwrap_or(self.context);
            self.history.push(reply.message());
            if reply.calls.is_empty() {
                if pending.is_empty() {
                    break None;
                }
                continue;
            }
            let mut pictures = vec![];
            for (i, call) in reply.calls.iter().enumerate() {
                let Some((said, picture)) = until(cmds, pending, Chat::tool(&self.out, call)).await else {
                    // Every call needs an answer, or the server refuses the conversation from then on.
                    for c in &reply.calls[i..] {
                        self.history.push(json!({"role": "tool", "tool_call_id": c.id, "content": "stopped by the user"}));
                    }
                    break 'turn None;
                };
                self.history.push(json!({"role": "tool", "tool_call_id": call.id, "content": said}));
                pictures.extend(picture);
            }
            if !pictures.is_empty() {
                let content = if self.blind {
                    Value::from("(this model can't see pictures)")
                } else {
                    std::iter::once(json!({"type": "text", "text": "The picture:"})).chain(pictures).collect()
                };
                self.history.push(json!({"role": "user", "content": content}));
            }
            if self.over.swap(false, Ordering::SeqCst) && pending.is_empty() {
                self.history.push(json!({"role": "assistant", "content": "-"}));
                break None;
            }
        };
        // What was said but never sent stays known, and the roles still alternate.
        if self.history.last().is_some_and(|m| m["role"] != "assistant") {
            self.history.push(json!({"role": "assistant", "content": "(stopped)"}));
        }
        for said in std::mem::take(pending) {
            self.hear(&said);
        }
        self.emit([result(steps, error)]);
    }
}

/// Runs `work` while listening: what the user says is kept for the next step, and a halt drops the work.
async fn until<T>(cmds: &mut Cmds, pending: &mut Vec<String>, work: impl Future<Output = T>) -> Option<T> {
    tokio::pin!(work);
    loop {
        tokio::select! {
            r = &mut work => return Some(r),
            c = cmds.recv() => match c {
                Some(Cmd::User(t) | Cmd::Seen(t, _)) => pending.push(t),
                Some(Cmd::Clear) => {}
                Some(Cmd::Interrupt) | None => return None,
            }
        }
    }
}

pub async fn start(spec: &Spec, mut cmds: Cmds, out: Msgs) -> Result<()> {
    let c = &spec.choice;
    let server = Server::new(c)?;
    let model = match &c.model {
        Some(m) => m.clone(),
        None => {
            let mut all = server.models().await?;
            if all.len() != 1 {
                bail!("say which model (--model NAME or settings.json); {} has: {}", server.url, if all.is_empty() { "none".into() } else { all.join(", ") });
            }
            all.remove(0)
        }
    };
    let tools = match &spec.token {
        Some(_) => crate::prompt::tools().as_array().into_iter().flatten().map(|t| json!({"type": "function", "function": {"name": t["name"], "description": t["description"], "parameters": t["inputSchema"]}})).collect(),
        None => Value::Null,
    };
    let system = json!({"role": "system", "content": spec.system});
    let mut chat = Chat { server, model, effort: c.effort().into(), tools, history: vec![system], blind: false, context: 0, over: spec.over.clone(), out };
    tokio::spawn(async move {
        let mut pending = vec![];
        while let Some(c) = cmds.recv().await {
            match c {
                Cmd::User(t) | Cmd::Seen(t, _) => {
                    pending.push(t);
                    chat.turn(&mut cmds, &mut pending).await;
                }
                Cmd::Clear => {
                    chat.history.truncate(1);
                    chat.context = 0;
                    chat.emit([result(0, None)]);
                }
                Cmd::Interrupt => {}
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines in the shapes OpenAI, llama.cpp and Ollama stream.
    #[test]
    fn a_streamed_answer_with_two_calls() {
        let lines = [
            r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":null,"tool_calls":[{"index":0,"id":"a","type":"function","function":{"name":"act","arguments":""}}]},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"actions\":[{\"do\":\"back\"}"}}]}}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"]}"}}]}}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"id":"b","function":{"name":"look","arguments":"{}"}}]}}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            r#"data: {"choices":[],"usage":{"prompt_tokens":812,"completion_tokens":20}}"#,
            "data: [DONE]",
            ": keep-alive",
        ];
        let mut r = Reply::default();
        let events: Vec<Value> = lines.iter().filter_map(|l| data(l.as_bytes())).flat_map(|c| r.feed(&c).unwrap()).chain(vec![]).collect();
        let kinds: Vec<&str> = events.iter().map(|e| e["event"]["delta"]["type"].as_str().or(e["event"]["type"].as_str()).unwrap()).collect();
        assert_eq!(kinds, ["content_block_start", "input_json_delta", "input_json_delta", "content_block_start", "input_json_delta"]);
        assert_eq!(events[0]["event"]["content_block"]["name"], "mcp__pc__act");
        assert_eq!((events[3]["event"]["index"].as_u64(), r.tokens, r.finished, r.end().len()), (Some(1), Some(812), true, 2));
        assert_eq!(r.message()["tool_calls"][0]["function"]["arguments"], r#"{"actions":[{"do":"back"}]}"#);
    }

    #[test]
    fn whole_calls_without_index_or_id_and_errors() {
        let mut r = Reply::default();
        r.feed(&json!({"choices": [{"delta": {"tool_calls": [{"function": {"name": "look", "arguments": {"full": true}}}]}}]})).unwrap();
        assert_eq!((r.calls[0].id.as_str(), r.calls[0].args.as_str()), ("call_0_look", r#"{"full":true}"#));
        // Ollama numbers calls 0 each time; a new id is a new call.
        let mut r = Reply::default();
        for id in ["x", "y"] {
            r.feed(&json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": id, "function": {"name": "look", "arguments": "{}"}}]}}]})).unwrap();
        }
        assert_eq!(r.calls.len(), 2);
        assert!(r.feed(&json!({"error": {"message": "out of memory"}})).unwrap_err().to_string().contains("out of memory"));
    }

    #[test]
    fn trimming_drops_old_screens_before_old_exchanges() {
        let screen = format!("<screen>\n{}\n</screen>", "x".repeat(1000));
        let mut h = vec![json!({"role": "system", "content": "s <screen>"})];
        for i in 0..5 {
            h.push(json!({"role": "user", "content": format!("ask {i} {screen}")}));
            h.push(json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c", "function": {"name": "look", "arguments": "{}"}}]}));
            h.push(json!({"role": "tool", "tool_call_id": "c", "content": "ok"}));
            h.push(json!({"role": "assistant", "content": "done"}));
        }
        let mut a = h.clone();
        trim(&mut a, 1_000_000);
        assert_eq!(a, h);
        trim(&mut a, 4000);
        assert!(a.len() == h.len() && text(&a[1]["content"]).ends_with("ask 0 (an older screen)"));
        assert!(text(&a[17]["content"]).contains("xxx"));
        trim(&mut a, 1500);
        // Whole exchanges: the system prompt, then a user message.
        assert!(a.len() < h.len() && a[0]["role"] == "system" && a[1]["role"] == "user" && (a.len() - 1) % 4 == 0);
    }
}
