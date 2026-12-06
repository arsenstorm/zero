//! Codex's and OpenCode's models for the pickers, read as the Mac app reads them (ZeroCore's AgentModels and
//! OpenCodeModels), so a client with no Mac app has them. Claude's are `claudeModels` (server/signins.rs); the user's
//! own additions, for every CLI, are in the settings (`models`).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::daemon::Daemon;
use crate::model::Provider;

/// The account `agentModels` asks about: its id, given bare or as the sign-in's object (kept out of server.rs's dispatch,
/// whose quoted words the ops-table test reads as ops).
pub fn signin_of(given: Option<&Value>) -> Option<&str> {
    given.and_then(|s| s.as_str().or(s["id"].as_str()))
}

/// The models `provider` can be started with or switched to; OpenCode's for one of its accounts (`signin`, else its
/// default) in the standalone.
pub async fn list(daemon: &Daemon, provider: Option<Provider>, signin: Option<&str>) -> Result<Value, String> {
    match provider {
        Some(Provider::Codex) => Ok(codex(&codex_cache(daemon))),
        Some(Provider::Opencode) if crate::seatbelt::armed() => Ok(opencode(&opencode_for(daemon, signin).await?)),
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

/// What `opencode models` prints with an account's key, the models that key opens: in a folder of Zero's no task writes
/// (seatbelt::opencode_models_environment: the run holds that key), under the Auto profile, with OpenCode's own server,
/// never the user's background service; stopped whole, its server too, after 20 seconds. Read at most once a minute per
/// account. No account: none.
async fn opencode_for(daemon: &Daemon, signin: Option<&str>) -> Result<String, String> {
    static KEPT: Mutex<Option<std::collections::HashMap<String, (Instant, String)>>> = Mutex::new(None);
    let signin = match signin {
        Some(id) => daemon.signins.get(id).filter(|s| s.cli == Provider::Opencode),
        None => daemon.signins.default_for(Provider::Opencode),
    };
    let Some(signin) = signin.filter(|s| crate::seatbelt::opencode_key_check(Some(s)).is_ok()) else { return Ok(String::new()) };
    if let Some((at, said)) = KEPT.lock().unwrap().get_or_insert_default().get(&signin.id)
        && at.elapsed() < Duration::from_secs(60)
    {
        return Ok(said.clone());
    }
    let Some((argv, env)) = crate::seatbelt::opencode_run(
        &["opencode", "models", "--standalone"],
        crate::seatbelt::opencode_models_environment(),
        crate::model::Permissions::Auto,
    )?
    else {
        return Ok(String::new());
    };
    let key = daemon.signins.environment(&signin)?;
    // In its own folder: where it starts is what the profile lets it write (CWD).
    let home = env.iter().find(|(name, _)| name == "ZERO_AGENT_HOME").map(|(_, home)| home.clone()).unwrap_or_default();
    let mut command = tokio::process::Command::new(&argv[0]);
    command
        .current_dir(home)
        .args(&argv[1..])
        .envs(env)
        .envs(key)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(crate::process::CREATE_NO_WINDOW | crate::sys::CREATE_SUSPENDED);
    let child = command.spawn().map_err(|e| format!("OpenCode didn't run: {e}"))?;
    // A job of its own (unnamed: no task's), as the process group on Unix.
    #[cfg(windows)]
    crate::process::into_job(&child, "").map_err(|e| format!("OpenCode didn't run: {e}"))?;
    let group = child.id().and_then(|pid| i32::try_from(pid).ok());
    let said = match tokio::time::timeout(Duration::from_secs(20), child.wait_with_output()).await {
        Ok(Ok(output)) => String::from_utf8_lossy(&output.stdout).into_owned(),
        _ => {
            // Its own server (`--standalone`) with it: the whole group.
            if let Some(group) = group {
                crate::sys::kill(-group, crate::sys::SIGKILL);
            }
            String::new()
        }
    };
    #[cfg(windows)]
    if let Some(group) = group {
        crate::sys::forget_job(group as u32);
    }
    KEPT.lock().unwrap().get_or_insert_default().insert(signin.id.clone(), (Instant::now(), said.clone()));
    Ok(said)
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
