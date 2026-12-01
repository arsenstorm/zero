//! Codex's and OpenCode's models for the pickers, read as the Mac app reads them (ZeroCore's AgentModels and
//! OpenCodeModels), so a client with no Mac app has them. Claude's are `claudeModels` (server/signins.rs); the user's
//! own additions, for every CLI, are in the settings (`models`).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::daemon::Daemon;
use crate::model::Provider;

/// The models `provider` can be started with or switched to.
pub async fn list(daemon: &Daemon, provider: Option<Provider>) -> Result<Value, String> {
    match provider {
        Some(Provider::Codex) => Ok(codex(&codex_cache(daemon))),
        Some(Provider::Opencode) => Ok(opencode(&opencode_said().await)),
        Some(Provider::Claude) => Err("Claude's models are claudeModels".into()),
        None => Err("Whose models? provider: codex or opencode".into()),
    }
}

/// Codex's cache of its catalogue, in the home of the account a new Codex task runs as (else the user's own).
fn codex_cache(daemon: &Daemon) -> Value {
    let signin = daemon.signins.default_for(Provider::Codex);
    let env = signin.and_then(|s| daemon.signins.environment(&s).ok()).unwrap_or_default();
    let home = env.into_iter().find(|(name, _)| name == "CODEX_HOME").map(|(_, home)| std::path::PathBuf::from(home));
    let home = home.or_else(|| std::env::var_os("CODEX_HOME").map(Into::into));
    let home = home.unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".codex"));
    std::fs::read(home.join("models_cache.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

/// Codex's listed models in its order, each with its effort levels and the one it starts at.
pub fn codex(cache: &Value) -> Value {
    let mut listed: Vec<&Value> = cache["models"].as_array().into_iter().flatten().filter(|m| m["visibility"] == "list").collect();
    listed.sort_by_key(|m| m["priority"].as_i64().unwrap_or(99));
    let models = listed.into_iter().filter_map(|m| {
        let id = m["slug"].as_str()?;
        let levels: Vec<Value> = m["supported_reasoning_levels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|level| {
                let effort = level["effort"].as_str()?;
                let mut choice = json!({"id": effort, "name": capitalized(effort)});
                if let Some(detail) = level["description"].as_str() {
                    choice["detail"] = json!(detail);
                }
                Some(choice)
            })
            .collect();
        let mut model = json!({"id": id, "name": m["display_name"].as_str().unwrap_or(id), "levels": levels});
        if let Some(detail) = m["description"].as_str() {
            model["detail"] = json!(detail);
        }
        if let Some(level) = m["default_reasoning_level"].as_str() {
            model["defaultLevel"] = json!(level);
        }
        Some(model)
    });
    Value::Array(models.collect())
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// `opencode models`, its "provider/model" lines, each by the id OpenCode's session takes.
pub fn opencode(said: &str) -> Value {
    let models = said.lines().map(str::trim).filter_map(|id| {
        let (provider, name) = id.split_once('/').filter(|_| !id.contains(' '))?;
        Some(json!({"id": id, "name": name, "provider": provider}))
    });
    Value::Array(models.collect())
}

/// What `opencode models` printed, through the login shell (where the user's PATH finds it): read at most once a
/// minute, the last answer kept.
async fn opencode_said() -> String {
    static KEPT: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    if let Some((at, said)) = KEPT.lock().unwrap().as_ref()
        && at.elapsed() < Duration::from_secs(60)
    {
        return said.clone();
    }
    let shell = if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/sh" };
    let mut command = tokio::process::Command::new(shell);
    command.args(["-lc", "opencode models 2>/dev/null"]).stdin(std::process::Stdio::null()).kill_on_drop(true);
    let said = match tokio::time::timeout(Duration::from_secs(20), command.output()).await {
        Ok(Ok(output)) => String::from_utf8_lossy(&output.stdout).into_owned(),
        _ => String::new(),
    };
    *KEPT.lock().unwrap() = Some((Instant::now(), said.clone()));
    said
}
