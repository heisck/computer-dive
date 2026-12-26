//! Computer Dive core. `dive run` is the hub; `dive mcp` is the bridge the AI CLI starts; the rest are small clients.
#![recursion_limit = "256"]
mod a11y;
mod app;
mod brain;
mod browser;
mod called;
mod cdp;
mod change;
mod coach;
mod desk;
mod ear;
mod engine;
mod gate;
mod hub;
mod intake;
mod keys;
mod learned;
mod live;
mod looks;
mod matching;
mod mcp;
mod paths;
mod picture;
mod place;
mod prompt;
mod record;
mod reflex;
mod scene;
mod settings;
mod skills;
mod sound;
mod speech;
mod system;
mod timed;

/// With DIVE_DEBUG set, what happens and when, for finding out where the time goes.
fn trace(what: &str) {
    record::add("trace", serde_json::json!(what));
    debug(what);
}

/// The same for what the session log has in another form.
pub fn debug(what: &str) {
    use std::sync::LazyLock;
    static ON: LazyLock<Option<std::time::Instant>> = LazyLock::new(|| std::env::var_os("DIVE_DEBUG").map(|_| std::time::Instant::now()));
    if let Some(t) = *ON {
        eprintln!("{:>7} {}", t.elapsed().as_millis(), what.chars().take(2000).collect::<String>());
    }
}

/// A step on the way to the model or from it, with the clock every program here goes by, for `bench/before.py` and `bench/after.py`. Nothing without `DIVE_DEBUG`.
pub fn mark(step: &str) {
    use std::sync::LazyLock;
    static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("DIVE_DEBUG").is_some());
    if *ON {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `t` is ours and lives through the call.
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
        eprintln!("mark {} {step}", t.tv_sec * 1_000_000 + t.tv_nsec / 1000);
    }
}

use anyhow::Result;

const HELP: &str = "dive run [--provider claude|codex|gemini|openai] [--model NAME] [--effort LEVEL] [--url URL]
         [--no-voice] [--no-ui] [--careful]                       start Computer Dive
                     (--careful asks before sending, paying, deleting and running commands)
dive open            the same in the background, as the app icon and the shortcut do it
dive quit            end it
dive models          which AIs are installed and signed in, their models, and the one in use (*)
dive say TEXT        send a request, as if typed in the panel, and wait for the result
dive act JSON        run actions directly, no model
dive look            print the screen as text
dive stop            stop everything now
dive mcp             (used by the AI CLI)";

fn main() -> Result<()> {
    settings::take_keys();
    // A terminal inside Chrome or an Electron app hands this down, and whatever we open would then hide itself from us.
    // SAFETY: only one thread runs, so nobody reads the environment meanwhile.
    unsafe { std::env::remove_var("NO_AT_BRIDGE") };
    tokio::runtime::Builder::new_multi_thread().enable_all().on_thread_start(|| system::swift(0, true)).build()?.block_on(start())
}

async fn start() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let rest = || a[1..].join(" ");
    match a.first().map(String::as_str) {
        Some("run") => hub::run(&a[1..]).await,
        Some("open") => hub::open(&a[1..]).await,
        Some("quit") => hub::client(serde_json::json!({"t": "quit"})).await,
        Some("version" | "--version") => {
            println!("dive {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("mcp") => mcp::serve().await,
        Some("models") => settings::models(&a[1..]).await,
        Some("say") => hub::client(serde_json::json!({"t": "text", "text": rest()})).await,
        Some("act") => hub::client(serde_json::json!({"t": "act", "actions": serde_json::from_str::<serde_json::Value>(&rest())?})).await,
        Some("look") => hub::client(serde_json::json!({"t": "look"})).await,
        Some("stop") => hub::client(serde_json::json!({"t": "stop"})).await,
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}
