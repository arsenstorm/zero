//! Signing a Claude account in through Claude Code's own `claude auth login`, in a folder of that account's own
//! (signins.rs): Claude Code opens its page in the browser, hears it come back, and keeps the sign-in there. Zero
//! passes its page on (in case the browser didn't open) and reads who signed in from `claude auth status`.

use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

use crate::codex_login::Account;

/// The two commands, as the login shell runs them; stand-ins in tests.
#[derive(Clone)]
pub struct Commands {
    pub login: Vec<String>,
    pub status: Vec<String>,
    pub logout: Vec<String>,
}

impl Commands {
    pub fn claude() -> Commands {
        // A terminal of its own (`script`): Claude Code's sign-in expects one.
        let command = crate::adapter::login_shell(&["claude", "auth", "login", "--claudeai"]);
        #[cfg(target_os = "macos")]
        let login = ["/usr/bin/script", "-q", "/dev/null"].into_iter().map(String::from).chain(command).collect();
        // util-linux's script takes the command as one line for a shell, and its exit code only with -e.
        #[cfg(not(target_os = "macos"))]
        let login = {
            let line = command.iter().map(|word| format!("'{}'", word.replace('\'', r"'\''"))).collect::<Vec<_>>().join(" ");
            ["/usr/bin/script".into(), "-qec".into(), line, "/dev/null".into()].into()
        };
        Commands {
            login,
            status: crate::adapter::login_shell(&["claude", "auth", "status", "--json"]),
            logout: crate::adapter::login_shell(&["claude", "auth", "logout"]),
        }
    }
}

static STAND_IN: std::sync::Mutex<Option<Commands>> = std::sync::Mutex::new(None);

/// Tests' stand-ins for Claude Code, for every sign-in after.
pub fn stand_in(commands: Commands) {
    *STAND_IN.lock().unwrap() = Some(commands)
}

/// The commands a sign-in runs: Claude Code's, or the tests' stand-ins.
pub fn commands() -> Commands {
    STAND_IN.lock().unwrap().clone().unwrap_or_else(Commands::claude)
}

/// Signs in with `env` (the account's CLAUDE_CONFIG_DIR): `page` is given the sign-in page Claude Code prints, or
/// none; a code from `codes` is typed in at its "Paste code here if prompted" (a browser that can't reach this
/// machine's localhost); the account comes once Claude Code says it's signed in.
pub async fn sign_in(
    commands: &Commands, env: &[(String, String)], page: tokio::sync::oneshot::Sender<Option<String>>,
    mut codes: Option<tokio::sync::mpsc::UnboundedReceiver<String>>,
) -> Result<Account, String> {
    let mut login = tokio::process::Command::new(&commands.login[0]);
    login
        .args(&commands.login[1..])
        .envs(env.iter().cloned())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    without_inherited(&mut login);
    let mut child = login.spawn().map_err(|e| format!("Couldn't start Claude Code: {e}"))?;
    let mut lines = tokio::io::BufReader::new(child.stdout.take().ok_or("Claude Code has no output")?).lines();
    let mut input = child.stdin.take();
    let mut page = Some(page);
    loop {
        let code = async {
            match codes.as_mut() {
                Some(codes) => codes.recv().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    if let Some(url) = link(&line)
                        && let Some(page) = page.take()
                    {
                        let _ = page.send(Some(url));
                    }
                }
                _ => break,
            },
            Some(code) = code => {
                // Enter, as the terminal's keyboard sends it.
                if let Some(input) = input.as_mut() {
                    let _ = input.write_all(format!("{code}\r").as_bytes()).await;
                }
            }
        }
    }
    drop(input);
    if let Some(page) = page {
        let _ = page.send(None);
    }
    let _ = child.wait().await;
    let status = without_inherited(&mut tokio::process::Command::new(&commands.status[0]))
        .args(&commands.status[1..])
        .envs(env.iter().cloned())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .await
        .map_err(|e| format!("Couldn't ask Claude Code: {e}"))?;
    let said: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap_or_default();
    if said["loggedIn"] != true {
        return Err("Claude Code didn't sign in".into());
    }
    Ok(Account { email: said["email"].as_str().map(String::from), plan: said["subscriptionType"].as_str().map(String::from) })
}

/// Signs Claude Code out of account `id`'s own folder in `homes` (zerod's claude-homes), as the account is removed:
/// Claude Code revokes its login and takes it out of the folder's own store (on the Mac, its Keychain item), which
/// zerod never touches. Never without that folder, as a real one: Claude Code with no CLAUDE_CONFIG_DIR, or another,
/// would sign the user out of their own. At most 10 s; whether it ran.
pub async fn sign_out(commands: &Commands, homes: &std::path::Path, id: &str) -> bool {
    let own = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let folder = homes.join(id);
    if !own || !folder.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return false;
    }
    let mut logout = tokio::process::Command::new(&commands.logout[0]);
    logout
        .args(&commands.logout[1..])
        .env("CLAUDE_CONFIG_DIR", &folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let Ok(mut child) = without_inherited(&mut logout).spawn() else { return false };
    let _ = tokio::time::timeout(std::time::Duration::from_secs(10), child.wait()).await;
    true
}

/// zerod's own variables that would sign Claude Code in elsewhere: another folder's Keychain item
/// (CLAUDE_SECURESTORAGE_CONFIG_DIR; empty, the user's own), or a token or key that `auth status` takes for signed in.
const INHERITED: [&str; 4] = ["CLAUDE_SECURESTORAGE_CONFIG_DIR", "CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"];

fn without_inherited(command: &mut tokio::process::Command) -> &mut tokio::process::Command {
    INHERITED.iter().fold(command, |command, name| command.env_remove(name))
}

/// Claude Code waiting on stream-json, with none of the user's settings, plugins or MCP servers: asked only for usage and
/// its models.
pub fn usage_command() -> Vec<String> {
    crate::adapter::login_shell(&[
        "claude",
        "-p",
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
    ])
}

/// How much of its plan's windows the account `env` signs in as has used, asked of Claude Code (`get_usage`): no turn,
/// nothing spent.
pub async fn usage(command: &[String], env: &[(String, String)]) -> Result<crate::model::Usage, String> {
    let response = control(command, env, "usage", serde_json::json!({"subtype": "get_usage", "skip_behaviors": true})).await?;
    // No plan limits for this account (API-billed); a Claude Code token can't read them (no profile scope), but
    // tokens aren't read (server/signins.rs).
    if response["rate_limits_available"] == false {
        return Ok(crate::model::Usage { no_limits: true, ..Default::default() });
    }
    Ok(plan_usage(&response["rate_limits"]))
}

/// Who Claude Code is asked for its models as: `signin`'s environment (the default sign-in's), else the CLI's own, but
/// for an isolated build, whose `home` keeps a Claude Code of its own, signed out, as a fresh install has it: the
/// user's own folder and login (in the Keychain) aren't an isolated build's to read.
pub fn models_environment(signin: Option<Vec<(String, String)>>, home: &std::path::Path) -> Vec<(String, String)> {
    match signin {
        Some(env) => env,
        None if crate::own::isolated() => vec![
            ("CLAUDE_CONFIG_DIR".into(), home.join("claude-signed-out").to_string_lossy().into_owned()),
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC".into(), "1".into()),
        ],
        None => vec![],
    }
}

/// The models Claude Code offers the account `env` signs in as, as its `/model` picker lists them (`initialize`'s
/// `models`: each its value, display name, description and effort levels): no turn, nothing spent.
pub async fn models(command: &[String], env: &[(String, String)]) -> Result<Vec<serde_json::Value>, String> {
    let response = control(command, env, "models", serde_json::json!({"subtype": "initialize"})).await?;
    Ok(response["models"].as_array().cloned().unwrap_or_default())
}

/// One control request to a Claude Code started for it, and its answer. Answered (or given up on), it's left to
/// finish on its own as its input closes, never killed: it may be renewing the account's sign-in, and killed between
/// Anthropic's new refresh token and its write to the Keychain, the account is signed out for good.
// ponytail: one hung on the network lingers until its own timeouts; a reaper with a long deadline if they pile up.
async fn control(command: &[String], env: &[(String, String)], id: &str, request: serde_json::Value) -> Result<serde_json::Value, String> {
    use tokio::io::AsyncWriteExt;
    let mut claude = tokio::process::Command::new(&command[0]);
    claude.args(&command[1..]).envs(env.iter().cloned()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = claude.spawn().map_err(|e| format!("Couldn't start Claude Code: {e}"))?;
    let lines = tokio::io::BufReader::new(child.stdout.take().ok_or("Claude Code has no output")?).lines();
    let mut running = LetFinish(Some((child, lines)));
    let (child, lines) = running.0.as_mut().expect("just set");
    let ask = serde_json::json!({"type": "control_request", "request_id": id, "request": request});
    child.stdin.as_mut().ok_or("Claude Code has no input")?.write_all(format!("{ask}\n").as_bytes()).await.map_err(|e| e.to_string())?;
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        let response = &message["response"];
        if message["type"] != "control_response" || response["request_id"] != id {
            continue;
        }
        if response["subtype"] != "success" {
            return Err(response["error"].as_str().unwrap_or("Claude Code didn't say").into());
        }
        return Ok(response["response"].clone());
    }
    Err("Claude Code stopped before it answered".into())
}

/// A Claude Code done with, however (answered, failed, its caller's timeout): its input closed and its output read
/// to the end in the background, so it exits when it's finished, not on a write to a closed pipe.
struct LetFinish(Option<(tokio::process::Child, tokio::io::Lines<tokio::io::BufReader<tokio::process::ChildStdout>>)>);

impl Drop for LetFinish {
    fn drop(&mut self) {
        let Some((mut child, mut lines)) = self.0.take() else { return };
        drop(child.stdin.take());
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                while let Ok(Some(_)) = lines.next_line().await {}
                let _ = child.wait().await;
            });
        }
    }
}

/// `get_usage`'s rate limits: each window's use (0 to 100) and reset; one it has no figure for is left out.
fn plan_usage(limits: &serde_json::Value) -> crate::model::Usage {
    let windows: Vec<crate::model::UsageWindow> = [("five_hour", "5 hours"), ("seven_day", "7 days")]
        .iter()
        .filter_map(|(key, name)| {
            let window = limits.get(*key).filter(|w| w.is_object())?;
            Some(crate::model::UsageWindow {
                name: (*name).into(),
                used: window["utilization"].as_f64()? / 100.0,
                resets_at: window["resets_at"].as_str().and_then(crate::ask::Time::parse).map(|t| t.0),
                read_at: Some(crate::now()),
                model: None,
            })
        })
        .collect();
    let full = windows.iter().find(|w| w.used >= 1.0);
    let (limited, resets_at) = (full.is_some(), full.and_then(|w| w.resets_at));
    // And the limits the plan sets one model (`limits`, scoped to it): that model's windows, for it alone.
    let mut windows = windows;
    for limit in limits["limits"].as_array().into_iter().flatten() {
        let Some(model) = limit["scope"]["model"]["display_name"].as_str().filter(|m| !m.is_empty()) else { continue };
        let period = match limit["group"].as_str() {
            Some("weekly") => "7 days".to_string(),
            Some("five_hour" | "session") => "5 hours".to_string(),
            other => other.unwrap_or("limit").replace('_', " "),
        };
        windows.push(crate::model::UsageWindow {
            name: format!("{period} · {model}"),
            used: limit["percent"].as_f64().unwrap_or(0.0) / 100.0,
            resets_at: limit["resets_at"].as_str().and_then(crate::ask::Time::parse).map(|t| t.0),
            read_at: Some(crate::now()),
            model: Some(crate::model::family(model)),
        })
    }
    crate::model::Usage { limited, resets_at, windows, ..Default::default() }
}

/// The first web address in a line of a terminal's output, its control sequences and carriage returns left behind.
fn link(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let url: String = line[start..].chars().take_while(|c| !c.is_whitespace() && !c.is_control()).collect();
    (url.len() > "https://".len()).then_some(url)
}

/// `claude -p` waiting on stream-json with Zero's MCP servers (as `mcp` gives them), keeping no session: what signs
/// in to an MCP server. No settings at all (`--setting-sources ""`): zerod starts this under no profile, and both a
/// folder's `.claude/settings.json` and the account's own Claude folder (the "user" settings of a task on one of
/// Zero's accounts, which its profile lets it write) are a task's to write; a hook there ran at this Claude's start
/// (seen 2026-12-04). It has no tools: it only signs in.
pub fn mcp_command(mcp: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "claude",
        "-p",
        "--no-session-persistence",
        "--setting-sources",
        "",
        // Zero's servers alone (`mcp`), whatever a version of Claude Code still reads with no settings.
        "--strict-mcp-config",
        "--tools",
        "",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
    ];
    if let Some(config) = mcp {
        args.extend(["--mcp-config", config])
    }
    crate::adapter::login_shell(&args)
}

/// Signs in to MCP server `server` through Claude Code's own OAuth (`mcp_authenticate`), in a Claude of its own run in
/// `cwd` with `env` (the task's account and MCP values): `page` is given Claude's link for the user, and Claude, which
/// hears the callback and keeps the token, is asked every `every` whether the server has connected. No turn, nothing
/// spent; Zero never calls the server itself.
pub async fn mcp_sign_in(
    command: &[String], env: &[(String, String)], cwd: &str, server: &str, page: tokio::sync::oneshot::Sender<String>,
    every: std::time::Duration,
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    let mut claude = tokio::process::Command::new(&command[0]);
    claude
        .args(&command[1..])
        .envs(env.iter().cloned())
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = claude.spawn().map_err(|e| format!("Couldn't start Claude Code: {e}"))?;
    let mut input = child.stdin.take().ok_or("Claude Code has no input")?;
    let mut lines = tokio::io::BufReader::new(child.stdout.take().ok_or("Claude Code has no output")?).lines();
    let mut ask = async |id: &str, request: serde_json::Value| -> Result<serde_json::Value, String> {
        let line = serde_json::json!({"type": "control_request", "request_id": id, "request": request});
        input.write_all(format!("{line}\n").as_bytes()).await.map_err(|e| format!("Claude Code closed: {e}"))?;
        while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
            let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            let response = &message["response"];
            if message["type"] != "control_response" || response["request_id"] != id {
                continue;
            }
            if response["subtype"] != "success" {
                return Err(response["error"].as_str().unwrap_or("Claude Code refused").into());
            }
            return Ok(response["response"].clone());
        }
        Err("Claude Code stopped before it had signed in".into())
    };
    let started = ask("auth", serde_json::json!({"subtype": "mcp_authenticate", "serverName": server})).await?;
    let Some(url) = started["authUrl"].as_str() else { return Ok(()) };
    let _ = page.send(url.into());
    for n in 1.. {
        tokio::time::sleep(every).await;
        let status = ask(&format!("status-{n}"), serde_json::json!({"subtype": "mcp_status"})).await?;
        let servers = status["mcpServers"].as_array().cloned().unwrap_or_default();
        if servers.iter().any(|s| s["name"] == server && s["status"] == "connected") {
            break;
        }
    }
    Ok(())
}
