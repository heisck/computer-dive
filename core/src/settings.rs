//! Which AI is used: command-line flags, then environment, then `settings.json`, then the defaults.
use crate::engine;
use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Provider {
    #[default]
    Claude,
    Codex,
    Gemini,
    /// Any server that speaks OpenAI's chat completions.
    Openai,
}

impl Provider {
    pub const ALL: [Provider; 4] = [Provider::Claude, Provider::Codex, Provider::Gemini, Provider::Openai];

    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::Gemini => "gemini",
            Provider::Openai => "openai",
        }
    }

    pub fn parse(s: &str) -> Result<Provider> {
        Ok(match s.trim().to_lowercase().as_str() {
            "claude" => Provider::Claude,
            "codex" | "chatgpt" => Provider::Codex,
            "gemini" | "agy" | "antigravity" => Provider::Gemini,
            "openai" => Provider::Openai,
            _ => bail!("unknown provider {s:?}: use claude, codex, gemini or openai"),
        })
    }
}

/// One role's AI, ready to start. No model means the provider's default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub provider: Provider,
    pub model: Option<String>,
    /// This role's own default, where it isn't the provider's. Nobody asked for it, so another may take its place.
    pub usual: Option<&'static str>,
    pub effort: Option<String>,
    pub url: Option<String>,
    /// The name of the environment variable that holds the key. The key itself is never stored.
    pub key_env: Option<String>,
}

impl Choice {
    pub fn model(&self) -> &str {
        self.model.as_deref().or(self.usual).unwrap_or(match self.provider {
            Provider::Claude => "claude-sonnet-5-6",
            Provider::Codex => "gpt-6.1-terra",
            Provider::Gemini => "gemini-helium",
            Provider::Openai => "",
        })
    }

    /// Empty for a server, which then does what it does by itself; many reject the field.
    pub fn effort(&self) -> &str {
        self.effort.as_deref().unwrap_or(match self.provider {
            Provider::Openai => "",
            // Measured (docs/MEASUREMENTS.md): the same tasks pass as on high, in about two thirds of the time.
            Provider::Claude => "low",
            _ => "high",
        })
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Section {
    provider: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    url: Option<String>,
    key_env: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct File {
    brain: Section,
    listener: Section,
    /// Who follows a longer job in a few words, and who is asked when it goes wrong or right (`coach.rs`).
    lookout: Section,
    coach: Section,
    browser: Browser,
    /// false: nothing is learned from the jobs it does.
    learning: Option<bool>,
}

/// Where web addresses open.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Browser {
    /// "own": in the agent's browser, which is signed in nowhere. Otherwise in the user's.
    r#use: Option<String>,
    /// Which profile of the user's browser, by the name of its folder ("Default"), where it has several. Otherwise the one they used last.
    profile: Option<String>,
}

/// Whether each job is looked back on, for what will help with the next. Never where no model is to run at all.
pub fn learning() -> bool {
    !std::env::args().any(|a| a == "--no-model")
        && std::env::var("DIVE_LEARN").map_or_else(|_| file().learning.unwrap_or(true), |v| v != "off")
}

/// Whether addresses open in the agent's own browser when nobody says where.
pub fn own_browser() -> bool {
    std::env::var("DIVE_WEB").ok().or_else(|| file().browser.r#use.clone()).is_some_and(|u| u == "own")
}

pub fn profile() -> Option<String> {
    std::env::var("DIVE_WEB_PROFILE").ok().or_else(|| file().browser.profile.clone()).filter(|p| !p.is_empty() && !p.contains(['/', '\n']))
}

fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("computer-dive/settings.json")
}

fn parse(text: &str) -> Result<File, String> {
    let f: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
    for p in [&f.brain.provider, &f.listener.provider, &f.lookout.provider, &f.coach.provider].into_iter().flatten() {
        Provider::parse(p).map_err(|e| e.to_string())?;
    }
    Ok(f)
}

/// The file, read once. A broken one is said once, and the defaults are used.
fn file() -> &'static File {
    static FILE: OnceLock<File> = OnceLock::new();
    FILE.get_or_init(|| {
        let p = path();
        let read = match std::fs::read_to_string(&p) {
            Ok(t) => parse(&t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return File::default(),
            Err(e) => Err(e.to_string()),
        };
        read.unwrap_or_else(|e| {
            eprintln!("dive: {}: {e}; using the defaults", p.display());
            File::default()
        })
    })
}

/// The model servers' keys, by the name of the variable they came in.
static KEYS: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// Takes the keys out of the environment, so that nothing started from here (apps, the browser, commands) has them.
/// Called before there is a second thread.
pub fn take_keys() {
    let keys: Vec<_> = [&file().brain.key_env, &file().listener.key_env, &file().lookout.key_env, &file().coach.key_env].into_iter().flatten().filter_map(|k| Some((k.clone(), std::env::var(k).ok()?))).collect();
    if !keys.is_empty() {
        for (k, _) in &keys {
            // SAFETY: only one thread runs, so nobody reads the environment meanwhile.
            unsafe { std::env::remove_var(k) };
        }
        // /proc still shows what the program was started with; this closes it to other programs.
        // SAFETY: a plain system call without pointers.
        unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    }
    let _ = KEYS.set(keys);
}

pub fn key(name: &str) -> Option<String> {
    KEYS.get()?.iter().find(|k| k.0 == name).map(|k| k.1.clone()).filter(|k| !k.is_empty())
}

/// `--provider`, `--model`, `--effort`, `--url`.
fn flags(args: &[String]) -> Result<Section> {
    let get = |f: &str| match args.iter().position(|a| a == f) {
        Some(i) => args.get(i + 1).filter(|v| !v.starts_with("--")).map(|v| Some(v.clone())).ok_or_else(|| anyhow::anyhow!("{f} needs a value")),
        None => Ok(None),
    };
    Ok(Section { provider: get("--provider")?, model: get("--model")?, effort: get("--effort")?, url: get("--url")?, key_env: None })
}

fn env() -> Section {
    let get = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    Section { provider: get("DIVE_PROVIDER"), model: get("DIVE_MODEL"), effort: get("DIVE_EFFORT"), url: None, key_env: None }
}

/// The provider named by the first of `from` that names one. A server's address by itself means a server.
fn named(from: &[&Section]) -> Result<Option<Provider>> {
    if let Some(p) = from.iter().find_map(|s| s.provider.as_deref()) {
        return Provider::parse(p).map(Some);
    }
    Ok(from.iter().any(|s| s.url.is_some()).then_some(Provider::Openai))
}

/// Settings for `provider`: each field from the first of `over` that has it, then from the file, unless the file
/// meant its values for another provider.
fn merge(provider: Provider, over: &[&Section], file: &Section) -> Choice {
    let fits = file.provider.as_deref().is_none_or(|p| Provider::parse(p).ok() == Some(provider));
    let pick = |f: fn(&Section) -> &Option<String>| over.iter().find_map(|s| f(s).clone()).or_else(|| if fits { f(file).clone() } else { None });
    Choice { provider, usual: None, model: pick(|s| &s.model), effort: pick(|s| &s.effort), url: pick(|s| &s.url), key_env: pick(|s| &s.key_env) }
}

/// The listener: its own settings, and otherwise the brain's provider with a small quick model.
fn listening(brain: &Choice, file: &Section, ear_model: Option<String>) -> Choice {
    let provider = file.provider.as_deref().and_then(|p| Provider::parse(p).ok()).unwrap_or(brain.provider);
    let over = Section { model: ear_model, ..Default::default() };
    let mut c = merge(provider, &[&over], file);
    let same = provider == brain.provider;
    if same {
        c.url = c.url.or_else(|| brain.url.clone());
        c.key_env = c.key_env.or_else(|| brain.key_env.clone());
    }
    match provider {
        Provider::Claude => c.usual = Some("sonnet"),
        Provider::Codex => c.usual = Some("gpt-6-luna"),
        Provider::Gemini => {}
        Provider::Openai => c.model = c.model.or_else(|| brain.model.clone().filter(|_| same)),
    }
    if provider != Provider::Openai {
        c.effort.get_or_insert_with(|| "low".into());
    }
    c
}

/// The lookout, the smallest there is, and the coach.
pub fn watchers(brain: &Choice) -> (Choice, Choice) {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (mut lookout, mut coach) = (listening(brain, &file().lookout, var("DIVE_LOOKOUT_MODEL")), listening(brain, &file().coach, var("DIVE_COACH_MODEL")));
    if lookout.provider == Provider::Claude {
        lookout.usual = Some("haiku");
    }
    if coach.provider != Provider::Openai && file().coach.effort.is_none() {
        coach.effort = Some("medium".into());
    }
    (lookout, coach)
}

/// The brain's and the listener's AI. With no provider set, the first one that is installed and signed in.
pub async fn choose(args: &[String]) -> Result<(Choice, Choice)> {
    let (flags, env, file) = (flags(args)?, env(), file());
    let provider = match named(&[&flags, &env, &file.brain])? {
        Some(p) => p,
        None => engine::detect().await,
    };
    let brain = merge(provider, &[&flags, &env], &file.brain);
    let mut heard = file.listener.clone();
    // ChatGPT's small model took more than twice as long to judge what was heard (2.6 s against 1.1 s), and everything they say waits for that.
    // A model they have named themselves is one of ChatGPT's.
    let asked = std::env::var("DIVE_EAR_MODEL").ok();
    if heard.provider.is_none() && heard.model.is_none() && asked.is_none() && brain.provider == Provider::Codex && engine::has_claude().await {
        heard.provider = Some("claude".into());
    }
    let ear = listening(&brain, &heard, asked);
    Ok((brain, ear))
}

/// The line of `list` that stands for what would be used: the model asked for (with its effort, where that is part
/// of the name), else the account's default.
fn used(choice: &Choice, list: &[(String, bool)]) -> String {
    let with = format!("{}-{}", choice.model(), choice.effort());
    let has = |m: &str| list.iter().any(|x| x.0 == m);
    let swapped = || list.iter().find(|m| m.1 && choice.model.is_none()).map(|m| m.0.clone());
    if has(&with) { with } else if has(choice.model()) { choice.model().into() } else { swapped().unwrap_or_else(|| choice.model().into()) }
}

/// `dive models`: what is installed and signed in, what each offers, and which one would be used (`*`).
pub async fn models(args: &[String]) -> Result<()> {
    let (brain, _) = choose(args).await?;
    // All asked at once: some take seconds.
    let asked = Provider::ALL.map(|p| {
        let choice = if p == brain.provider { brain.clone() } else { merge(p, &[], &file().brain) };
        async move { (p, engine::models(&choice).await, choice) }
    });
    for (p, found, choice) in futures_util::future::join_all(asked).await {
        match found {
            Ok((note, mut list)) => {
                println!("{:<7} {note}", p.name());
                let mine = p == brain.provider;
                let used = used(&choice, &list);
                if mine && !used.is_empty() && !list.iter().any(|m| m.0 == used) {
                    list.push((used.clone(), false));
                }
                for (m, _) in &list {
                    let here = mine && *m == used;
                    let effort = if here && !choice.effort().is_empty() { format!("  (effort {})", choice.effort()) } else { String::new() };
                    println!("  {} {m}{effort}", if here { "*" } else { " " });
                }
            }
            Err(e) => println!("{:<7} {e:#}", p.name()),
        }
    }
    Ok(())
}

/// A string field of a JSON message, or "".
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(provider: Option<&str>, model: Option<&str>) -> Section {
        Section { provider: provider.map(Into::into), model: model.map(Into::into), ..Default::default() }
    }

    #[test]
    fn flags_beat_env_beat_file() {
        let file = s(Some("claude"), Some("opus"));
        assert_eq!(merge(Provider::Claude, &[&s(None, None), &s(None, None)], &file).model(), "opus");
        assert_eq!(merge(Provider::Claude, &[&s(None, None), &s(None, Some("haiku"))], &file).model(), "haiku");
        assert_eq!(merge(Provider::Claude, &[&s(None, Some("sonnet")), &s(None, Some("haiku"))], &file).model(), "sonnet");
        assert_eq!(named(&[&s(Some("codex"), None), &s(None, None), &file]).unwrap(), Some(Provider::Codex));
        // The file's model was meant for Claude.
        assert_eq!(merge(Provider::Codex, &[], &file).model(), "gpt-6.1-terra");
        assert!(named(&[&s(Some("copilot"), None)]).is_err());
        assert_eq!(named(&[&Section { url: Some("http://x/v1".into()), ..Default::default() }]).unwrap(), Some(Provider::Openai));
    }

    #[test]
    fn listener_follows_the_brain() {
        let brain = merge(Provider::Codex, &[], &Section::default());
        let ear = listening(&brain, &Section::default(), None);
        assert_eq!((ear.provider, ear.model(), ear.effort()), (Provider::Codex, "gpt-6-luna", "low"));
        let brain = merge(Provider::Openai, &[&Section { model: Some("qwen".into()), url: Some("u".into()), key_env: Some("K".into()), ..Default::default() }], &Section::default());
        let ear = listening(&brain, &Section::default(), None);
        assert_eq!((ear.model(), ear.effort(), ear.url.as_deref(), ear.key_env.as_deref()), ("qwen", "", Some("u"), Some("K")));
        let ear = listening(&brain, &s(Some("claude"), None), Some("haiku".into()));
        assert_eq!((ear.provider, ear.model(), ear.url.as_deref()), (Provider::Claude, "haiku", None));
    }

    #[test]
    fn marks_what_would_be_used() {
        let list = [("gemini-helium-high".to_string(), false), ("gpt-6-luna".to_string(), true)];
        assert_eq!(used(&merge(Provider::Gemini, &[], &Section::default()), &list), "gemini-helium-high");
        assert_eq!(used(&merge(Provider::Codex, &[], &Section::default()), &list), "gpt-6-luna");
        assert_eq!(used(&merge(Provider::Codex, &[&s(None, Some("x"))], &Section::default()), &list), "x");
    }

    #[test]
    fn the_file_is_all_optional_and_forgiving() {
        assert!(parse("{}").is_ok());
        let f = parse(r#"{"brain":{"provider":"openai","url":"http://localhost:11434/v1","extra":1},"later":{}}"#).unwrap();
        assert_eq!(f.brain.url.as_deref(), Some("http://localhost:11434/v1"));
        assert!(parse(r#"{"brain":{"provider":"x"}}"#).err().unwrap().contains("unknown provider"));
        assert!(parse("{").err().unwrap().contains("line 1"));
    }
}
