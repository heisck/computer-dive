//! `dive mcp`: the stdio MCP server the AI CLI starts. It only passes calls on to the running core.
use crate::{paths, prompt};
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::HashMap;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub async fn serve() -> Result<()> {
    let sock = tokio::net::UnixStream::connect(paths::socket()).await?;
    let (r, mut w) = sock.into_split();
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    line(&mut w, &json!({"t": "hello", "role": "mcp", "token": env("DIVE_TOKEN"), "worker": env("DIVE_WORKER")})).await?;
    let (mut core, mut cli) = (BufReader::new(r).lines(), BufReader::new(tokio::io::stdin()).lines());
    let mut out = tokio::io::stdout();
    let mut waiting: HashMap<u64, Value> = HashMap::new();
    let mut n = 0;
    loop {
        tokio::select! {
            l = cli.next_line() => {
                let Some(l) = l? else { return Ok(()) };
                let Ok(m) = serde_json::from_str::<Value>(&l) else { continue };
                let Some(id) = m.get("id").filter(|i| !i.is_null()).cloned() else { continue };
                let result = match m["method"].as_str().unwrap_or_default() {
                    "initialize" => json!({"protocolVersion": m["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "computer-dive", "version": env!("CARGO_PKG_VERSION")}}),
                    "tools/list" => json!({"tools": prompt::tools()}),
                    "tools/call" => {
                        n += 1;
                        waiting.insert(n, id);
                        let p = &m["params"];
                        line(&mut w, &json!({"t": "call", "id": n, "name": p["name"], "args": p["arguments"], "use": p["_meta"]["claudecode/toolUseId"]})).await?;
                        continue;
                    }
                    _ => json!({}),
                };
                line(&mut out, &json!({"jsonrpc": "2.0", "id": id, "result": result})).await?;
            }
            l = core.next_line() => {
                let Some(l) = l? else { return Ok(()) };
                let m: Value = serde_json::from_str(&l)?;
                if let Some(id) = m["id"].as_u64().and_then(|i| waiting.remove(&i)) {
                    line(&mut out, &json!({"jsonrpc": "2.0", "id": id, "result": {"content": m["content"], "isError": m["error"]}})).await?;
                }
            }
        }
    }
}

pub async fn line<W: AsyncWriteExt + Unpin>(w: &mut W, v: &Value) -> Result<()> {
    let mut b = serde_json::to_vec(v)?;
    b.push(b'\n');
    w.write_all(&b).await?;
    w.flush().await?;
    Ok(())
}
