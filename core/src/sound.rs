//! Whether something is playing aloud on this computer, in any app, so that a video's words are not taken for the user's.
use anyhow::{Context, Result};
use serde_json::Value;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

fn tool() -> Command {
    let mut c = Command::new("pactl");
    c.env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    c
}

/// Our own little sounds don't count.
fn aloud(list: &Value) -> bool {
    list.as_array().into_iter().flatten().any(|s| s["corked"] == false && s["mute"] != true && s["properties"]["application.name"] != "computer-dive")
}

/// Calls `f` at every change. Waits for the sound server's own events, so it costs nothing in between.
pub async fn watch(mut f: impl FnMut(bool)) -> Result<()> {
    let mut events = tool().arg("subscribe").stdout(Stdio::piped()).spawn().context("starting pactl, which tells when a video is playing")?;
    let mut lines = BufReader::new(events.stdout.take().context("pactl has no output")?).lines();
    let mut was = false;
    loop {
        let out = tool().args(["-f", "json", "list", "sink-inputs"]).output().await?;
        let now = aloud(&serde_json::from_slice(&out.stdout).unwrap_or_default());
        if now != was {
            was = now;
            f(now);
        }
        loop {
            let l = lines.next_line().await?.context("the sound server stopped sending events")?;
            if l.contains("sink-input") {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn paused_and_muted_are_silent() {
        assert!(!super::aloud(&json!([])));
        assert!(!super::aloud(&json!([{"corked": true, "mute": false}, {"corked": false, "mute": true}])));
        assert!(super::aloud(&json!([{"corked": true}, {"corked": false, "mute": false}])));
        assert!(!super::aloud(&json!([{"corked": false, "mute": false, "properties": {"application.name": "computer-dive"}}])));
    }
}
