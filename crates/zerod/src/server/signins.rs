//! Sign-ins over the socket: what each is and each CLI's default, and signing a Codex or Claude account in through
//! its own CLI.

use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::{Request, Zerod, unknown};
use crate::daemon::Daemon;
use crate::model::Provider;

/// The CLIs' sign-ins: what each is (never its value, which the app keeps in the Keychain) and each CLI's default.
pub(super) async fn handle(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    match request.op.as_str() {
        "signIns" => Ok(list(zerod)),
        // Every account's finished turns by the hour (Unix hours), for the Activity graph, and what each id is (removed
        // sign-ins too; an id that's a CLI's name is its own sign-in): asked for apart from the list, read every minute.
        "accountActivity" => Ok(json!({"hours": daemon.signins.activity(), "accounts": daemon.signins.named()})),
        "saveSignIn" => {
            let given = request.signin.as_ref().ok_or("Which sign-in?")?;
            let signin: crate::signins::SignIn = serde_json::from_value(given.clone()).map_err(|e| format!("Not a sign-in: {e}"))?;
            // An API key typed in (web.rs's bridge, or the CLI): kept where a task reads it, never in signins.json, the
            // answer or an event.
            let value = given["value"].as_str().map(str::trim).filter(|v| !v.is_empty());
            if value.is_some() && (signin.kind != crate::signins::Kind::ApiKey || signin.cli == Provider::Codex) {
                return Err("A key is kept for a Claude or OpenCode API key only: Codex's goes through codexSignIn".into());
            }
            let new = signin.id.is_empty() || daemon.signins.get(&signin.id).is_none();
            let saved = daemon.signins.save(signin)?;
            if let Some(value) = value
                && let Err(error) = daemon.signins.keep_value(&saved.id, Some(value))
            {
                if new {
                    let _ = daemon.signins.delete(&saved.id);
                }
                return Err(error);
            }
            let _ = zerod.notices.send("signins");
            Ok(json!(saved))
        }
        // Its name alone (the Accounts page's Rename): what it is and any value kept stay as they are.
        "renameSignIn" => {
            let given = request.signin.as_ref().ok_or("Which sign-in?")?;
            let id = given["id"].as_str().ok_or("Which sign-in?")?;
            let renamed = daemon.signins.rename(id, given["label"].as_str().unwrap_or_default())?;
            let _ = zerod.notices.send("signins");
            Ok(json!(renamed))
        }
        // Whether tasks are carried on as an account when another can't go on (signins.rs at_limit): {id, use}; `use`
        // left out or null is as its kind is by itself.
        "signInAtLimit" => {
            let given = request.signin.as_ref().ok_or("Which sign-in?")?;
            let id = given["id"].as_str().ok_or("Which sign-in?")?;
            let set = daemon.signins.set_at_limit(id, given["use"].as_bool())?;
            let _ = zerod.notices.send("signins");
            // A task waiting at its limit for an account to go to has one now.
            daemon.carry_on_limited();
            Ok(json!(set))
        }
        // A Codex account signed in by Codex itself, in a home of its own: its page back now, the rest in the background.
        "codexSignIn" => codex_sign_in(zerod, request.signin.as_ref()).await,
        // The address OpenAI sent a browser elsewhere back to (localhost:1455, this Mac's), given to the Codex sign-in
        // waiting on it: {url}.
        "codexSignInCallback" => {
            let given = request.signin.as_ref();
            let url = given.and_then(|s| s["url"].as_str()).ok_or("Which address?")?;
            codex_callback(url, given.and_then(|s| s["id"].as_str())).await.map(|_| Value::Null)
        }
        // A Claude account signed in by Claude Code itself, in a folder of its own: the same, through `claude auth login`.
        // With `signin` a token's id: that account signed in again in a folder of its own, the token let go once it is.
        // With `signin` {replaces: id}: that Claude login signed in again in its own folder, keeping its id (a pending
        // sign-in meanwhile, as codexSignIn's `replaces`). With `signin` {label}: a new account by that name (else its email).
        "claudeSignIn" => match request.signin.as_ref() {
            Some(Value::String(id)) => claude_sign_in(zerod, Some(id), "Claude".into()).await,
            Some(asked) if !asked["replaces"].is_null() => claude_sign_in_again(zerod, asked).await,
            asked => claude_sign_in(zerod, None, label(asked, "Claude")).await,
        },
        // A Claude Code token made by `claude setup-token` run here: its page back now, the token kept, never sent.
        "claudeToken" => claude_token(zerod, label(request.signin.as_ref(), "Claude")).await,
        // The code a sign-in's page shows, typed into its CLI: {id, code}.
        "signInCode" => {
            let given = request.signin.as_ref().ok_or("Which sign-in?")?;
            crate::cli_sign_in::give_code(given["id"].as_str().ok_or("Which sign-in?")?, given["code"].as_str().unwrap_or_default())?;
            Ok(Value::Null)
        }
        // A pending one (the browser's Cancel): its CLI stopped at once, its scratch folder gone.
        "deleteSignIn" => {
            let id = request.signin.as_ref().and_then(|s| s.as_str()).ok_or("Which sign-in?")?;
            let removed = daemon.signins.get(id);
            if removed.as_ref().is_some_and(|s| s.pending) {
                cancel(daemon, id);
            }
            // A Claude /login where zerod keeps no Keychain (a standalone, off the Mac): Claude Code signs out of its folder
            // first, then the folder goes; the account goes now. Zero.app removes the folder's Keychain item itself.
            // Never a copy of a login held on another Mac: signing out revokes its token, the holder's too.
            let login = removed.is_some_and(|s| s.kind == crate::signins::Kind::ClaudeHome && !s.pending)
                && daemon.signins.values_in_file()
                && !daemon.signins.is_copy(id);
            let homes = daemon.home().join("claude-homes");
            daemon.signins.delete_but(id, login.then(|| homes.join(id)).as_deref())?;
            if login {
                let id = id.to_string();
                tokio::spawn(async move {
                    crate::claude_login::sign_out(&crate::claude_login::commands(), &homes, &id).await;
                    let _ = std::fs::remove_dir_all(homes.join(&id));
                });
            }
            let _ = zerod.notices.send("signins");
            Ok(Value::Null)
        }
        "defaultSignIn" => {
            let chosen = request.signin.as_ref().ok_or("Which sign-in?")?;
            let cli: Provider = serde_json::from_value(chosen["cli"].clone()).map_err(|_| "Which CLI?")?;
            daemon.signins.set_default(cli, chosen["id"].as_str().ok_or("Which sign-in?")?)?;
            let _ = zerod.notices.send("signins");
            Ok(Value::Null)
        }
        // Each account's usage asked of its CLI now (the Accounts page is open), not only when it's next due.
        // The user asks again for the Claude logins they refused zerod in the Keychain's question (signins.rs).
        "readClaudeLogins" => {
            daemon.signins.ask_keychain_again()?;
            Ok(Value::Null)
        }
        "readUsage" => {
            daemon.signins.read_now.notify_one();
            Ok(Value::Null)
        }
        // Claude Code's own model list for the account new Claude tasks start as (its default sign-in, else the CLI's
        // own): what its `/model` offers, asked of it, never of Anthropic.
        "claudeModels" => claude_models(daemon).await,
        other => unknown(other),
    }
}

/// By account: when its list was read, and the list. Kept an hour: the account changing reads another's; a new Claude
/// Code's list shows within the hour.
// ponytail: an hour's TTL, not the CLI's version; key on `claude --version` if a stale list is ever seen.
type KeptModels = std::collections::HashMap<String, (i64, Vec<Value>)>;
static CLAUDE_MODELS: std::sync::Mutex<Option<KeptModels>> = std::sync::Mutex::new(None);

async fn claude_models(daemon: &Daemon) -> Result<Value, String> {
    if daemon.fake() {
        return Ok(daemon.with_advisor(crate::fake_agent::claude_models()));
    }
    let signin = daemon.signins.default_for(Provider::Claude);
    let key = signin.as_ref().map_or(String::new(), |s| s.id.clone());
    let kept = CLAUDE_MODELS.lock().unwrap().get_or_insert_default().get(&key).cloned();
    if let Some((at, list)) = &kept
        && crate::now() - at < 3600
    {
        return Ok(daemon.with_advisor(json!(list)));
    }
    let env = signin.as_ref().map(|s| daemon.signins.environment(s)).transpose()?;
    let env = crate::claude_login::models_environment(env, daemon.home());
    let read =
        tokio::time::timeout(std::time::Duration::from_secs(30), crate::claude_login::models(&crate::claude_login::usage_command(), &env))
            .await
            .unwrap_or_else(|_| Err("Claude Code didn't answer in time".into()));
    match read {
        Ok(list) if !list.is_empty() => {
            CLAUDE_MODELS.lock().unwrap().get_or_insert_default().insert(key, (crate::now(), list.clone()));
            Ok(daemon.with_advisor(json!(list)))
        }
        // A read that fails keeps what was known.
        failed => kept
            .map(|(_, list)| daemon.with_advisor(json!(list)))
            .ok_or_else(|| failed.err().unwrap_or("Claude Code listed no models".into())),
    }
}

/// Every subscription's usage, asked of its CLI as that account, for as long as zerod runs: what's kept for choosing
/// accounts by and what the app shows. Each account is read when `next_read` says (a quarter of an hour on, just after
/// a reset, backing off while reads fail) and when woken (`read_now`); one read in the last minute isn't read again.
/// A read that fails keeps what was known, its age showing how old.
pub async fn follow_usage(daemon: std::sync::Arc<Daemon>, notices: broadcast::Sender<&'static str>) {
    // By account: when it's next due, its failed reads running, when it was last tried.
    let mut due: std::collections::HashMap<String, (i64, u32, i64)> = Default::default();
    // By account: the error its last failed read logged, so the same one isn't logged at every read.
    let mut said: std::collections::HashMap<String, String> = Default::default();
    loop {
        let now = crate::now();
        let mut reads = tokio::task::JoinSet::new();
        for signin in daemon.signins.list().into_iter().filter(|s| !s.pending) {
            if due.get(&signin.id).is_some_and(|(at, _, _)| *at > now) {
                continue;
            }
            let daemon = daemon.clone();
            reads.spawn(async move {
                // Whether its CLI is asked to renew the login as it reads (a Codex holder's, near its end).
                let renew = daemon.signins.renew_due(&signin.id);
                let read = tokio::time::timeout(std::time::Duration::from_secs(30), usage_of(&daemon, &signin, renew)).await;
                (signin.id, renew, read.unwrap_or_else(|_| Some(Err("its CLI didn't answer in time".into()))))
            });
        }
        let mut read_any = false;
        while let Some(Ok((id, renewed, read))) = reads.join_next().await {
            let failures = due.get(&id).map_or(0, |d| d.1);
            let next = match read {
                Some(Ok(usage)) => {
                    said.remove(&id);
                    daemon.signins.renewal_worked(&id);
                    daemon.signins.replace_usage(&id, &usage);
                    // Its CLI renews its login as it reads: a held Claude login's item is read again, and given on.
                    daemon.signins.read_again(&id);
                    // Its folder's sign-in may have changed since (signed in again as someone else): named again.
                    daemon.signins.name_claude_folders();
                    read_any = true;
                    (crate::signins::next_read(now, Some(&usage), 0), 0)
                }
                Some(Err(error)) => {
                    if daemon.signins.renewal_refused(&id, &error, renewed) {
                        let _ = notices.send("signins");
                    }
                    if said.get(&id) != Some(&error) {
                        eprintln!("zerod: couldn't read {id}'s usage: {error}");
                        said.insert(id.clone(), error);
                    }
                    (crate::signins::next_read(now, None, failures + 1), failures + 1)
                }
                // Nothing to read (a key, a Claude Code token): its usage comes from its tasks.
                None => (i64::MAX, 0),
            };
            due.insert(id, (next.0, next.1, now));
        }
        if read_any {
            let _ = notices.send("signins");
            daemon.carry_on_limited();
        }
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
            _ = daemon.signins.read_now.notified() => {
                let now = crate::now();
                due.retain(|_, (_, _, tried)| *tried > now - 60);
            }
        }
    }
}

/// One sign-in's usage, asked of its CLI (`renew`: a Codex login renewed first); none for a key, or a Claude Code token (`claude setup-token` has no profile
/// scope, so `get_usage` has no limits to give: its tasks' reports are all there is).
async fn usage_of(daemon: &Daemon, signin: &crate::signins::SignIn, renew: bool) -> Option<Result<crate::model::Usage, String>> {
    use crate::signins::Kind;
    Some(match signin.kind {
        Kind::ClaudeHome => match daemon.signins.environment(signin) {
            Ok(env) => crate::claude_login::usage(&crate::claude_login::usage_command(), &env).await,
            Err(error) => Err(error),
        },
        Kind::CodexHome => {
            let home = daemon.signins.folder(Provider::Codex, &signin.id).ok()?;
            let (_child, input, output) = codex_in(&home, false).ok()?;
            crate::codex_login::rate_limits(output, input, renew).await
        }
        Kind::ApiKey | Kind::Token => return None,
    })
}

/// Every sign-in, each CLI's default and each sign-in's usage.
fn list(zerod: &Zerod) -> Value {
    let daemon = &zerod.daemon;
    let list = daemon.signins.list();
    let defaults: serde_json::Map<String, Value> = [Provider::Claude, Provider::Codex, Provider::Opencode]
        .into_iter()
        .filter_map(|cli| daemon.signins.default_for(cli).map(|s| (format!("{cli:?}").to_lowercase(), json!(s.id))))
        .collect();
    let usage: serde_json::Map<String, Value> =
        list.iter().filter_map(|s| daemon.signins.usage(&s.id).map(|u| (s.id.clone(), json!(u)))).collect();
    let refused: serde_json::Map<String, Value> = list
        .iter()
        .map(|s| (s.id.clone(), json!(daemon.signins.refused(&s.id))))
        .filter(|(_, r)| r.as_array().is_some_and(|r| !r.is_empty()))
        .collect();
    let last = daemon.signins.last_turns();
    let last_turn: serde_json::Map<String, Value> =
        list.iter().filter_map(|s| last.get(&s.id).map(|at| (s.id.clone(), json!(at)))).collect();
    // Each Claude login's fixed end (Unix seconds, null when unknown): the page says when it signs out.
    let signins: Vec<Value> = list
        .iter()
        .map(|s| {
            let mut signin = json!(s);
            if s.cli == Provider::Claude && s.kind == crate::signins::Kind::ClaudeHome && !s.pending {
                signin["endsAt"] = json!(daemon.signins.login_ends(&s.id).map(|ms| ms / 1000));
            }
            signin
        })
        .collect();
    let mut listed = json!({"signins": signins, "defaults": defaults, "usage": usage, "refused": refused, "lastTurn": last_turn, "failed": daemon.signins.failures(), "replaced": daemon.signins.replaced(), "found": clis_found()});
    // Which accounts a task is carried on to when another can't go on: each one's, as it stands (set or by its kind).
    let at_limit: serde_json::Map<String, Value> = list.iter().map(|s| (s.id.clone(), json!(daemon.signins.at_limit(s)))).collect();
    listed["atLimit"] = json!(at_limit);
    // Why this machine can't take a shared login over, where the lease's witness said (lease.rs `NOT_IN_ACCOUNT`).
    listed["lease"] = json!(daemon.signins.lease_notes());
    // Of those, the ones signed out (a refused renewal), which a new sign-in mends: the page's Sign in again.
    listed["signedOut"] = json!(daemon.signins.refused_renewals());
    // The machines that have each account, by name: this one, and each linked Mac that said it has it.
    let elsewhere = daemon.signins.elsewhere();
    let devices = zerod.integrations.devices.list();
    let machines: serde_json::Map<String, Value> = list
        .iter()
        .filter(|s| !s.pending)
        .map(|s| {
            let others = elsewhere.get(&s.id).into_iter().flatten().filter_map(|key| devices.iter().find(|d| &d.key == key));
            (s.id.clone(), json!(std::iter::once(crate::tunnel::mac_name()).chain(others.map(|d| d.name.clone())).collect::<Vec<_>>()))
        })
        .collect();
    listed["machines"] = json!(machines);
    // A Keychain to ask for Claude logins (`readClaudeLogins`): a Mac's. Elsewhere they're files, read as they are.
    listed["keychain"] = json!(cfg!(target_os = "macos"));
    if crate::seatbelt::on() && cfg!(target_os = "macos") {
        listed["keychainOpen"] = keychain_open(daemon, &list);
    }
    listed
}

/// Each provider's CLI, whether it is on this machine: on the PATH the user's login shell gives, where a task's start
/// finds it. ponytail: asked of the disk at each `signIns` (three stats a folder); a CLI installed since shows at once.
pub fn clis_found() -> Value {
    let path = crate::adapter::login_path();
    json!({
        "claude": crate::adapter::found_on(path, "claude"),
        "codex": crate::adapter::found_on(path, "codex"),
        "opencode": crate::adapter::found_on(path, "opencode"),
    })
}

/// The standalone's Claude accounts whose tasks still reach the Keychain (seatbelt.rs), by id, and the user's own ~/.claude
/// (`fallback`) while Claude tasks use it: each with why and what to do.
fn keychain_open(daemon: &Daemon, list: &[crate::signins::SignIn]) -> Value {
    let why = json!({"reason": crate::seatbelt::KEYCHAIN_OPEN, "cure": crate::seatbelt::KEYCHAIN_CURE});
    let signins: serde_json::Map<String, Value> = list
        .iter()
        .filter(|s| s.cli == Provider::Claude && crate::seatbelt::keychain_open(Some(s)))
        .map(|s| (s.id.clone(), why.clone()))
        .collect();
    let mut open = json!({"signins": signins});
    if daemon.signins.default_for(Provider::Claude).is_none() {
        open["fallback"] = why;
    }
    open
}

/// Starts a Codex sign-in: a pending sign-in and its home, Codex's app-server run there, and its ChatGPT page given
/// back for the app to open (none for an API key). Once Codex says who signed in, the sign-in takes their email and
/// plan; turned down or left for a quarter of an hour, it goes. The key, if one is given, goes only to Codex.
async fn codex_sign_in(zerod: &Zerod, asked: Option<&Value>) -> Result<Value, String> {
    use crate::signins::{Kind, SignIn};
    // An account signed in again (`replaces`, its id): a pending sign-in as any other, which becomes it once signed in.
    let again = again(zerod, asked)?;
    if asked.is_some_and(|a| a["device"] == true) {
        return codex_device_sign_in(zerod, label(asked, "Codex"), again.map(|account| (account, named(asked)))).await;
    }
    let key = asked.and_then(|a| a["apiKey"].as_str()).filter(|k| !k.trim().is_empty()).map(|k| k.trim().to_string());
    let label = asked
        .and_then(|a| a["label"].as_str())
        .filter(|l| !l.trim().is_empty())
        .unwrap_or(if key.is_some() { "OpenAI API key" } else { "Codex" })
        .to_string();
    let signins = &zerod.daemon.signins;
    let signin = signins.save(SignIn {
        id: String::new(),
        cli: Provider::Codex,
        kind: Kind::CodexHome,
        label: label.clone(),
        plan: None,
        variable: None,
        pending: true,
        at_limit: None,
    })?;
    let home = signins.folder(Provider::Codex, &signin.id)?;
    let (child, input, output) = codex_in(&home, true).inspect_err(|_| {
        let _ = signins.delete(&signin.id);
    })?;
    if let Some(account) = again {
        REPLACING.lock().unwrap().insert(signin.id.clone(), (account, named(asked)));
    }
    let (page, opened) = tokio::sync::oneshot::channel();
    let method = key.map(crate::codex_login::Method::ApiKey).unwrap_or(crate::codex_login::Method::ChatGpt);
    let (daemon, notices, id) = (zerod.daemon.clone(), zerod.notices.clone(), signin.id.clone());
    // A ChatGPT sign-in waits for the browser to come back; its port is known once its page is (below).
    if matches!(method, crate::codex_login::Method::ChatGpt) {
        CALLBACKS.lock().unwrap().insert(signin.id.clone(), None);
    }
    sign_in_task(&signin.id, async move {
        let outcome = tokio::time::timeout(SIGN_IN_TIME, crate::codex_login::sign_in(output, input, method, page))
            .await
            .unwrap_or_else(|_| Err("the sign-in wasn't finished".into()));
        CALLBACKS.lock().unwrap().remove(&id);
        signed_in(&daemon, &notices, &id, label, outcome);
        drop(child);
        name_accounts(&daemon, &notices).await;
    });
    let _ = zerod.notices.send("signins");
    let page = tokio::time::timeout(std::time::Duration::from_secs(30), opened).await.ok().and_then(Result::ok).flatten();
    // The port its page sends the browser back to, while it still waits (`codex_callback`): one that has ended is gone
    // from CALLBACKS already, under the same lock.
    if let Some(port) = page.as_deref().and_then(redirect_port)
        && let Some(waiting) = CALLBACKS.lock().unwrap().get_mut(&signin.id)
    {
        *waiting = Some(port);
    }
    Ok(json!({"id": signin.id, "page": page}))
}

/// The Codex account a sign-in is to sign in again (`replaces`), if it names one: a Codex account of its own home,
/// signed in before. Refused before anything is started for one that isn't.
fn again(zerod: &Zerod, asked: Option<&Value>) -> Result<Option<String>, String> {
    let Some(id) = asked.map(|a| &a["replaces"]).filter(|id| !id.is_null()) else { return Ok(None) };
    let account = id.as_str().and_then(|id| zerod.daemon.signins.get(id));
    let codex = |s: &crate::signins::SignIn| s.cli == Provider::Codex && s.kind == crate::signins::Kind::CodexHome && !s.pending;
    account.filter(codex).map(|s| Some(s.id)).ok_or_else(|| "Not a Codex account to sign in again".into())
}

/// The name given with a sign-in, if one was: plain text, as an account's name is.
fn named(asked: Option<&Value>) -> Option<String> {
    asked.and_then(|a| a["label"].as_str()).and_then(crate::devices::plain_name)
}

/// Sign-ins that sign an account in again, by their pending id: that account's id, and the name given for it. One
/// that ends (`signed_in`) or is cancelled (`cancel`) is taken out.
static REPLACING: std::sync::Mutex<std::collections::BTreeMap<String, (String, Option<String>)>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Codex's ChatGPT sign-ins waiting for the browser to come back, by id: the port of their `localhost` callback.
/// None until its page is known.
type Waiting = std::collections::BTreeMap<String, Option<u16>>;
static CALLBACKS: std::sync::Mutex<Waiting> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// The port of a sign-in page's `redirect_uri`: `http://127.0.0.1:<port>/auth/callback` (Codex 0.160) or `localhost`.
fn redirect_port(page: &str) -> Option<u16> {
    let given = page.split(['?', '&']).find_map(|part| part.strip_prefix("redirect_uri="))?;
    let decoded = given.replace("%3A", ":").replace("%3a", ":").replace("%2F", "/").replace("%2f", "/");
    let host = decoded.strip_prefix("http://127.0.0.1:").or_else(|| decoded.strip_prefix("http://localhost:"))?;
    host.strip_suffix("/auth/callback")?.parse().ok()
}

/// The address OpenAI sent the browser back to, given to the Codex sign-in waiting on it (`id`, or any waiting on that
/// port): zerod asks Codex's own sign-in server on this Mac (127.0.0.1, never anything else) for it, as the browser
/// would have. Only `http://localhost` or `127.0.0.1`, on the port a waiting sign-in's page named, at /auth/callback, in
/// printable characters: never another host, path or request. Codex answers a callback it takes with a redirect to
/// /success, and finishes the sign-in once that's fetched: zerod fetches it bare (the redirect's own address carries
/// the id token, never passed on). One it refuses it answers with an error page.
async fn codex_callback(url: &str, id: Option<&str>) -> Result<(), String> {
    const REFUSED: &str = "That isn't the address a Codex sign-in waits for: copy the whole address from the page OpenAI sent you to";
    let url = url.trim();
    if url.len() > 4096 || !url.chars().all(|c| c.is_ascii_graphic()) || url.contains('#') {
        return Err(REFUSED.into());
    }
    let rest = url.strip_prefix("http://").ok_or(REFUSED)?;
    let (authority, path) = rest.split_at(rest.find('/').ok_or(REFUSED)?);
    let (host, port) = authority.rsplit_once(':').ok_or(REFUSED)?;
    let port: u16 = port.parse().map_err(|_| REFUSED)?;
    if !matches!(host, "localhost" | "127.0.0.1") || !(path == "/auth/callback" || path.starts_with("/auth/callback?")) {
        return Err(REFUSED.into());
    }
    let waits = CALLBACKS.lock().unwrap().iter().any(|(waiting, at)| id.is_none_or(|id| id == waiting) && *at == Some(port));
    if !waits {
        return Err("No Codex sign-in is waiting for that address: start the sign-in again".into());
    }
    match get(port, path).await? {
        300..=399 => {}
        200 => return Err("Codex refused the sign-in (OpenAI's answer was used or wrong): start it again".into()),
        status => return Err(format!("Codex didn't take that address (it answered {status}): start the sign-in again")),
    }
    match get(port, "/success").await? {
        200..=399 => Ok(()),
        status => Err(format!("Codex didn't finish the sign-in (it answered {status}): start it again")),
    }
}

/// The status of a GET of `path` from Codex's sign-in server on this Mac's port `port`.
async fn get(port: u16, path: &str) -> Result<u16, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let ask = async {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
        stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes()).await?;
        let mut head = vec![0u8; 64];
        let read = stream.read(&mut head).await?;
        Ok::<_, std::io::Error>(String::from_utf8_lossy(&head[..read]).into_owned())
    };
    let head = tokio::time::timeout(std::time::Duration::from_secs(15), ask)
        .await
        .map_err(|_| "Codex's sign-in didn't answer".to_string())?
        .map_err(|e| format!("Couldn't reach Codex's sign-in: {e}"))?;
    Ok(head.split_whitespace().nth(1).and_then(|code| code.parse().ok()).unwrap_or(0))
}

/// A Codex sign-in by device code (`codex login --device-auth`), for a browser that can't reach this machine's
/// localhost: its page and code back, Codex keeping the login in the account's home, which zerod never reads.
async fn codex_device_sign_in(zerod: &Zerod, label: String, again: Option<(String, Option<String>)>) -> Result<Value, String> {
    let signin = pending(zerod, Provider::Codex, crate::signins::Kind::CodexHome, &label)?;
    if let Some(again) = again {
        REPLACING.lock().unwrap().insert(signin.id.clone(), again);
    }
    let home = zerod.daemon.signins.folder(Provider::Codex, &signin.id)?;
    let env = vec![("CODEX_HOME".to_string(), home.to_string_lossy().into_owned())];
    let (shown, opened) = tokio::sync::oneshot::channel();
    let (daemon, notices, id) = (zerod.daemon.clone(), zerod.notices.clone(), signin.id.clone());
    sign_in_task(&signin.id, async move {
        let outcome = tokio::time::timeout(SIGN_IN_TIME, crate::cli_sign_in::codex_device(&env, shown))
            .await
            .unwrap_or_else(|_| Err("the sign-in wasn't finished".into()));
        signed_in(&daemon, &notices, &id, label, outcome.map(|_| Default::default()));
        // Whose it is, asked of Codex now, as for an app-server sign-in: its email names it unless it was given a name.
        name_accounts(&daemon, &notices).await;
    });
    let shown = tokio::time::timeout(std::time::Duration::from_secs(30), opened).await.ok().and_then(Result::ok).flatten();
    let (page, code) = shown.unzip();
    Ok(json!({"id": signin.id, "page": page, "code": code}))
}

/// A Claude Code token made here (`claude setup-token`, in an empty folder of its own so it reads none of the user's
/// set-up): its page back, the code typed in by `signInCode`, the token kept with the sign-ins' values. The token is in
/// no answer, event or log line; a sign-in that ends without one goes.
async fn claude_token(zerod: &Zerod, label: String) -> Result<Value, String> {
    let signin = pending(zerod, Provider::Claude, crate::signins::Kind::Token, &label)?;
    let scratch = zerod.daemon.home().join("sign-ins").join(&signin.id);
    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let env = vec![("CLAUDE_CONFIG_DIR".to_string(), scratch.to_string_lossy().into_owned())];
    let (page, opened) = tokio::sync::oneshot::channel();
    let (daemon, notices, id) = (zerod.daemon.clone(), zerod.notices.clone(), signin.id.clone());
    sign_in_task(&signin.id, async move {
        let outcome = tokio::time::timeout(SIGN_IN_TIME, crate::cli_sign_in::setup_token(&env, &id, page))
            .await
            .unwrap_or_else(|_| Err("the sign-in wasn't finished".into()))
            .and_then(|token| daemon.signins.keep_value(&id, Some(&token)));
        let _ = std::fs::remove_dir_all(&scratch);
        signed_in(&daemon, &notices, &id, label, outcome.map(|_| Default::default()));
    });
    let page = tokio::time::timeout(std::time::Duration::from_secs(30), opened).await.ok().and_then(Result::ok).flatten();
    Ok(json!({"id": signin.id, "page": page}))
}

/// A new sign-in, pending until its CLI has signed in.
fn pending(zerod: &Zerod, cli: Provider, kind: crate::signins::Kind, label: &str) -> Result<crate::signins::SignIn, String> {
    let signin = zerod.daemon.signins.save(crate::signins::SignIn {
        id: String::new(),
        cli,
        kind,
        label: label.into(),
        plan: None,
        variable: None,
        pending: true,
        at_limit: None,
    })?;
    let _ = zerod.notices.send("signins");
    Ok(signin)
}

/// Codex's app-server, run in a sign-in's home.
/// Under the profile (seatbelt::codex_own_run), but for a sign-in (`signing_in`): it makes the sign-in's file, which the
/// profile refuses every task, in a home no task has run in yet.
fn codex_in(
    home: &std::path::Path, signing_in: bool,
) -> Result<(tokio::process::Child, tokio::process::ChildStdin, tokio::process::ChildStdout), String> {
    let argv = crate::cli_sign_in::app_server();
    let argv = if signing_in { argv } else { crate::seatbelt::codex_own_run(argv, home)? };
    let mut child = tokio::process::Command::new(&argv[0])
        .args(&argv[1..])
        .env("CODEX_HOME", home)
        .current_dir(home)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Couldn't start Codex: {e}"))?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err("Codex has no stdio".into()) };
    Ok((child, input, output))
}

/// Accounts named by who they are. Codex accounts that don't say (signed in before Zero asked, or Codex hadn't said
/// yet) are asked of Codex, in their homes: the email becomes the name unless the user gave it one, and the plan is kept.
pub async fn name_accounts(daemon: &Daemon, notices: &broadcast::Sender<&'static str>) {
    use crate::signins::Kind;
    // Claude accounts with folders of their own say so in a file there: read at once.
    if daemon.signins.name_claude_folders() {
        let _ = notices.send("signins");
    }
    for mut signin in daemon.signins.list() {
        if signin.kind != Kind::CodexHome || signin.pending || signin.plan.is_some() {
            continue;
        }
        let Ok(home) = daemon.signins.folder(Provider::Codex, &signin.id) else { continue };
        let Ok((child, input, output)) = codex_in(&home, false) else { continue };
        let account = tokio::time::timeout(std::time::Duration::from_secs(30), crate::codex_login::account(output, input)).await;
        drop(child);
        let Ok(Ok(account)) = account else { continue };
        let before = signin.clone();
        if signin.label == "Codex"
            && let Some(email) = account.email
        {
            signin.label = email
        }
        signin.plan = account.plan;
        if signin != before && daemon.signins.save(signin).is_ok() {
            let _ = notices.send("signins");
        }
    }
}

/// How long a sign-in is waited for in the browser before it's let go.
const SIGN_IN_TIME: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// A sign-in's end: who signed in, on the pending sign-in; else it goes.
fn signed_in(
    daemon: &Daemon, notices: &broadcast::Sender<&'static str>, id: &str, label: String,
    outcome: Result<crate::codex_login::Account, String>,
) {
    // One that signs an account in again: its login goes to that account, and it goes (signins.rs signed_in_again).
    let again = REPLACING.lock().unwrap().remove(id);
    match (outcome, daemon.signins.get(id)) {
        (Ok(account), Some(_)) if again.is_some() => {
            let (old, named) = again.unwrap_or_default();
            let again = daemon.signins.signed_in_again(id, &old, named, account.plan);
            // Its tasks held as signed out hear what waited for them now.
            if let Ok(signin) = &again {
                daemon.account_signed_in(signin.cli, &old);
            }
            if let Err(error) = again {
                eprintln!("zerod: sign-in again: {error}");
                match daemon.signins.get(&old).map(|s| s.cli) {
                    // Another account signed in: said in zerod's own words, with both emails.
                    Some(Provider::Claude) if error.starts_with("This signed in as") => daemon.signins.failed(id, Provider::Claude, &error),
                    Some(Provider::Claude) => daemon.signins.failed(id, Provider::Claude, "Claude Code didn't sign in"),
                    _ => daemon.signins.failed(id, Provider::Codex, "Codex didn't sign in"),
                }
                let _ = daemon.signins.delete(id);
            }
        }
        (Ok(account), Some(mut signin)) => {
            signin.label = account.email.unwrap_or(label);
            signin.plan = account.plan;
            signin.pending = false;
            if let Err(error) = daemon.signins.save(signin) {
                eprintln!("zerod: sign-in: {error}")
            }
            // A Claude /login finished in its folder: the linked Macs get its token at the next round.
            daemon.signins.login_changed(id);
        }
        (Err(error), signin) => {
            eprintln!("zerod: sign-in: {error}");
            if let Some(signin) = signin {
                daemon.signins.failed(id, signin.cli, &in_own_words(&error));
            }
            let _ = daemon.signins.delete(id);
        }
        (Ok(_), None) => {}
    }
    let _ = notices.send("signins");
}

/// Why a sign-in failed, as a client is told it: zerod's own words. One that could carry what a CLI printed (a long
/// run of a token's letters) says only that it failed.
/// A failed sign-in's reason as the browser sees it: zerod's own sentence only, never what follows it (a CLI's or
/// a service's text, which could hold a code or a token).
fn in_own_words(error: &str) -> String {
    const OWN: &[&str] = &[
        "Claude Code's sign-in ended without a token",
        "Claude Code didn't answer in time",
        "the sign-in wasn't finished",
        "Couldn't start the sign-in",
        "Couldn't start Codex",
        "Codex didn't sign in",
        "Codex refused",
        "Codex has no stdio",
        "Codex closed",
        "Couldn't start Claude Code",
        "Claude Code has no output",
        "Couldn't ask Claude Code",
        "Claude Code didn't sign in",
    ];
    let sentence = error.split(": ").next().unwrap_or_default();
    OWN.iter().find(|own| **own == sentence).map_or("The sign-in failed", |own| own).into()
}

/// The name a sign-in is given as it starts (`signin.label`), else `otherwise`.
fn label(asked: Option<&Value>, otherwise: &str) -> String {
    let given = asked.and_then(|a| a["label"].as_str()).map(str::trim).filter(|l| !l.is_empty());
    given.unwrap_or(otherwise).chars().take(80).collect()
}

/// Each running sign-in's work, by id: stopped (its CLI with it) when the sign-in is cancelled.
static RUNNING: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, tokio::task::AbortHandle>>> =
    std::sync::LazyLock::new(Default::default);

/// Runs sign-in `id`'s work, kept so `cancel` can stop it.
fn sign_in_task(id: &str, work: impl std::future::Future<Output = ()> + Send + 'static) {
    let key = id.to_string();
    let task = tokio::spawn(async move {
        work.await;
        RUNNING.lock().unwrap().remove(&key);
    });
    // ponytail: a sign-in done before this line leaves its entry; aborting a finished task does nothing.
    RUNNING.lock().unwrap().insert(id.into(), task.abort_handle());
}

/// A pending sign-in cancelled: its work stopped, which drops its CLI (killed on drop), and its scratch folder gone.
fn cancel(daemon: &Daemon, id: &str) {
    CALLBACKS.lock().unwrap().remove(id);
    REPLACING.lock().unwrap().remove(id);
    if let Some(task) = RUNNING.lock().unwrap().remove(id) {
        task.abort();
    }
    crate::cli_sign_in::forget(id);
    let _ = std::fs::remove_dir_all(daemon.home().join("sign-ins").join(id));
}

/// Starts a Claude sign-in: a pending sign-in and its own Claude Code folder, `claude auth login` run there (Claude
/// Code opens its page in the browser), and that page given back in case it didn't open. Once Claude Code is signed
/// in, the sign-in takes the account's email and plan from `claude auth status`. `replacing` a token, the token stays
/// in use while the folder (under its id) signs in, and becomes it once signed in; a sign-in that fails leaves it.
async fn claude_sign_in(zerod: &Zerod, replacing: Option<&str>, label: String) -> Result<Value, String> {
    use crate::signins::{Kind, SignIn};
    let signins = &zerod.daemon.signins;
    if let Some(id) = replacing {
        let token = signins.get(id).filter(|s| s.kind == Kind::Token).ok_or("Only a Claude Code token switches to a browser sign-in")?;
        let env = signins.environment(&SignIn { kind: Kind::ClaudeHome, ..token })?;
        let (page, opened) = tokio::sync::oneshot::channel();
        let (daemon, notices, id) = (zerod.daemon.clone(), zerod.notices.clone(), id.to_string());
        let answer = json!({"id": id});
        tokio::spawn(async move {
            let outcome =
                tokio::time::timeout(SIGN_IN_TIME, crate::claude_login::sign_in(&crate::claude_login::commands(), &env, page, None))
                    .await
                    .unwrap_or_else(|_| Err("the sign-in wasn't finished".into()));
            match outcome.and_then(|account| daemon.signins.switched_to_folder(&id, account)) {
                Ok(_) => {
                    daemon.signins.share_mcp_sign_ins(None);
                    // Signed in anew: the linked Macs get its token at the next round.
                    daemon.signins.login_changed(&id);
                }
                Err(error) => {
                    eprintln!("zerod: switching {id} to a browser sign-in: {error}");
                    // The folder, which never signed in, goes; the token carries on.
                    if daemon.signins.get(&id).is_some_and(|s| s.kind == Kind::Token) {
                        let _ = std::fs::remove_dir_all(daemon.home().join("claude-homes").join(&id));
                    }
                }
            }
            daemon.signins.name_claude_folders();
            let _ = notices.send("signins");
        });
        let page = tokio::time::timeout(std::time::Duration::from_secs(3), opened).await.ok().and_then(Result::ok).flatten();
        return Ok(json!({"id": answer["id"], "page": page}));
    }
    let signin = signins.save(SignIn {
        id: String::new(),
        cli: Provider::Claude,
        kind: Kind::ClaudeHome,
        label: label.clone(),
        plan: None,
        variable: None,
        pending: true,
        at_limit: None,
    })?;
    let env = signins.environment(&SignIn { pending: false, ..signin.clone() })?;
    let (page, opened) = tokio::sync::oneshot::channel();
    let (daemon, notices, id) = (zerod.daemon.clone(), zerod.notices.clone(), signin.id.clone());
    let codes = crate::cli_sign_in::waiting(&id);
    sign_in_task(&signin.id, async move {
        let commands = crate::claude_login::commands();
        let outcome = tokio::time::timeout(SIGN_IN_TIME, crate::claude_login::sign_in(&commands, &env, page, Some(codes)))
            .await
            .unwrap_or_else(|_| Err("the sign-in wasn't finished".into()));
        crate::cli_sign_in::forget(&id);
        // The name the user gave stays; else the account's email names it.
        let named = label != "Claude";
        let outcome = outcome.map(|account| crate::codex_login::Account { email: account.email.filter(|_| !named), ..account });
        signed_in(&daemon, &notices, &id, label, outcome);
        if daemon.signins.name_claude_folders() {
            let _ = notices.send("signins");
        }
    });
    let _ = zerod.notices.send("signins");
    let page = tokio::time::timeout(std::time::Duration::from_secs(30), opened).await.ok().and_then(Result::ok).flatten();
    Ok(json!({"id": signin.id, "page": page}))
}

/// A Claude login signed in again (`asked` {replaces, label?}): `claude auth login` run in a pending sign-in's own
/// folder, which the page follows (its code, its Cancel); once signed in as the same account, its login goes into the
/// account's folder (signins.rs `signed_in_again`): the same id, so its tasks, default and activity stay.
async fn claude_sign_in_again(zerod: &Zerod, asked: &Value) -> Result<Value, String> {
    use crate::signins::{Kind, SignIn};
    let signins = &zerod.daemon.signins;
    let account = asked["replaces"]
        .as_str()
        .and_then(|id| signins.get(id))
        .filter(|s| s.cli == Provider::Claude && s.kind == Kind::ClaudeHome && !s.pending)
        .ok_or("Not a Claude login to sign in again")?;
    let pending = signins.save(SignIn { id: String::new(), pending: true, at_limit: None, ..account.clone() })?;
    let env = signins.environment(&SignIn { pending: false, ..pending.clone() })?;
    REPLACING.lock().unwrap().insert(pending.id.clone(), (account.id.clone(), named(Some(asked))));
    let (page, opened) = tokio::sync::oneshot::channel();
    let (daemon, notices, id, label) = (zerod.daemon.clone(), zerod.notices.clone(), pending.id.clone(), account.label.clone());
    let codes = crate::cli_sign_in::waiting(&id);
    sign_in_task(&pending.id, async move {
        let outcome =
            tokio::time::timeout(SIGN_IN_TIME, crate::claude_login::sign_in(&crate::claude_login::commands(), &env, page, Some(codes)))
                .await
                .unwrap_or_else(|_| Err("the sign-in wasn't finished".into()));
        crate::cli_sign_in::forget(&id);
        signed_in(&daemon, &notices, &id, label, outcome);
        if daemon.signins.name_claude_folders() {
            let _ = notices.send("signins");
        }
    });
    let _ = zerod.notices.send("signins");
    let page = tokio::time::timeout(std::time::Duration::from_secs(30), opened).await.ok().and_then(Result::ok).flatten();
    Ok(json!({"id": pending.id, "page": page}))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failure_shows_only_zerods_own_sentence() {
        assert_eq!(super::in_own_words("Claude Code's sign-in ended without a token"), "Claude Code's sign-in ended without a token");
        assert_eq!(super::in_own_words("Codex didn't sign in: code ABCD-1234 expired"), "Codex didn't sign in");
        assert_eq!(super::in_own_words("Codex refused: sk-short"), "Codex refused");
        assert_eq!(super::in_own_words("device code WXYZ-9876 expired"), "The sign-in failed");
        assert_eq!(super::in_own_words("Invalid code"), "The sign-in failed");
        assert_eq!(super::in_own_words("Couldn't ask Claude Code: No such file"), "Couldn't ask Claude Code");
    }

    #[test]
    fn a_browsers_label_is_trimmed_capped_or_the_default() {
        let label = |given: serde_json::Value| super::label(Some(&given), "Claude");
        assert_eq!(label(serde_json::json!({"label": "  Work  "})), "Work");
        assert_eq!(label(serde_json::json!({"label": "   "})), "Claude");
        assert_eq!(label(serde_json::json!({})), "Claude");
        assert_eq!(label(serde_json::json!({"label": "é".repeat(200)})).chars().count(), 80);
    }
}
