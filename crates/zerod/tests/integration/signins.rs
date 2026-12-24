//! Zero keeps the CLIs' sign-ins and gives each CLI the one chosen as a task starts: Claude Code a token or an API key
//! in its environment, Codex a home of its own where it keeps its ChatGPT sign-in, OpenCode its providers' keys. The
//! CLIs still make every call to their providers; Zero only hands them what to sign in with.

use crate::common::temp_dir;
use std::sync::Arc;
use zerod::model::Provider;
use zerod::signins::*;

pub(crate) fn secrets() -> Secrets {
    Arc::new(|service: &str, account: &str| (service == KEYCHAIN).then(|| format!("secret-for-{account}")))
}

pub(crate) fn signin(cli: Provider, kind: Kind, label: &str) -> SignIn {
    SignIn { id: String::new(), cli, kind, label: label.into(), plan: None, variable: None, pending: false, at_limit: None }
}

/// A sign-in's id names its folders (<home>/codex-homes/<id>, claude-homes/<id>), which delete removes: only zerod's own
/// form is saved or deleted (letters, digits, - and _), so no id reaches a folder elsewhere. One already in the file
/// (kept before this check) is refused too, and its folder stays.
#[test]
fn a_sign_in_id_never_reaches_outside_its_folders() {
    let home = temp_dir("signins-ids");
    let victim = home.join("victim");
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("file"), "x").unwrap();
    let absolute = victim.display().to_string();
    let bad = ["../victim", "..", ".", "a/b", "/", absolute.as_str(), "a\\b", "a b", "mcp:server"];
    let kept: Vec<serde_json::Value> =
        bad.iter().map(|id| serde_json::json!({"id": id, "cli": "codex", "kind": "codexHome", "label": "old"})).collect();
    std::fs::write(home.join("signins.json"), serde_json::json!({"signins": kept}).to_string()).unwrap();
    let store = SignIns::open(&home);
    for id in bad {
        let given = SignIn { id: id.into(), ..signin(Provider::Codex, Kind::CodexHome, "new") };
        assert!(store.save(given).unwrap_err().contains("Not a sign-in's id"), "saved {id:?}");
        assert!(store.delete(id).unwrap_err().contains("Not a sign-in's id"), "deleted {id:?}");
    }
    assert!(store.delete("").unwrap_err().contains("Not a sign-in's id"));
    assert!(victim.join("file").exists(), "the folder outside stays");
    let new = store.save(signin(Provider::Codex, Kind::CodexHome, "new")).unwrap();
    assert!(new.id.chars().all(|c| c.is_ascii_alphanumeric()), "zerod's own: {}", new.id);
    store.delete(&new.id).unwrap();
    let uuid = SignIn { id: "3F2504E0-4F89-11D3-9A0C-0305E82C3301".into(), ..signin(Provider::Claude, Kind::Token, "app") };
    store.save(uuid).unwrap();
}

/// An OpenCode key's variable is set in the agent's process: only a provider's key name is taken (uppercase, ending
/// _API_KEY, _TOKEN or _KEY), never one that changes what the process runs or where it sends (NODE_OPTIONS, a base
/// URL, a proxy, the loader's, PATH, HOME, SHELL). Refused as it is saved, on every path, and as a task starts with
/// one kept from before.
#[test]
fn an_opencode_keys_variable_is_a_providers_key_name_and_nothing_else() {
    let home = temp_dir("signins-variable");
    let store = SignIns::open(&home);
    let named = |variable: &str| SignIn { variable: Some(variable.into()), ..signin(Provider::Opencode, Kind::ApiKey, "Key") };
    for good in ["OPENCODE_API_KEY", "ANTHROPIC_API_KEY", "OPENROUTER_API_KEY", "GITHUB_TOKEN", "AWS_SECRET_ACCESS_KEY", "GROQ2_API_KEY"] {
        assert!(store.save(named(good)).is_ok(), "{good}");
    }
    let bad = [
        "NODE_OPTIONS",
        "ANTHROPIC_BASE_URL",
        "OPENAI_BASE_URL",
        "PATH",
        "HOME",
        "SHELL",
        "DYLD_INSERT_LIBRARIES",
        "LD_PRELOAD",
        "DYLD_API_KEY",
        "LD_TOKEN",
        "HTTPS_PROXY",
        "PROXY_API_KEY",
        "MY_PROXY_TOKEN",
        "opencode_api_key",
        "A KEY",
        "X=1_KEY",
        "_KEY",
        "KEY",
        "",
        "1_API_KEY",
        "BASH_ENV",
    ];
    for bad in bad {
        let answer = store.save(named(bad));
        assert!(answer.as_ref().is_err_and(|e| e.contains("provider's key")), "{bad}: {answer:?}");
    }
    assert_eq!(store.list().len(), 6, "nothing refused was kept");
    // One kept from before this check, in the file: no task starts with it.
    let file = home.join("signins.json");
    let kept = std::fs::read_to_string(&file).unwrap().replacen("OPENCODE_API_KEY", "NODE_OPTIONS", 1);
    std::fs::write(&file, kept).unwrap();
    let again = SignIns::open(&home);
    let old = again.list().into_iter().find(|s| s.variable.as_deref() == Some("NODE_OPTIONS")).expect("read as it was kept");
    let answer = again.environment(&old);
    assert!(answer.as_ref().is_err_and(|e| e.contains("provider's key")), "{answer:?}");
}

#[test]
fn sign_ins_are_kept_without_their_values_and_each_cli_has_a_default() {
    let home = temp_dir("signins-store");
    let store = SignIns::open(&home);
    let first = store.save(signin(Provider::Claude, Kind::Token, "a@example.com")).unwrap();
    let second = store.save(signin(Provider::Claude, Kind::Token, "b@example.com")).unwrap();
    store.save(signin(Provider::Codex, Kind::CodexHome, "c@example.com")).unwrap();
    assert_eq!(store.default_for(Provider::Claude).map(|s| s.id), Some(first.id.clone()), "the first of a CLI's is its default");
    store.set_default(Provider::Claude, &second.id).unwrap();
    let again = SignIns::open(&home);
    assert_eq!(again.default_for(Provider::Claude).map(|s| s.id), Some(second.id.clone()), "kept across restarts");
    assert_eq!(again.list().len(), 3);
    again.delete(&second.id).unwrap();
    assert_eq!(again.default_for(Provider::Claude).map(|s| s.id), Some(first.id), "its default gone: the next of that CLI's");
    let file = std::fs::read_to_string(home.join("signins.json")).unwrap();
    assert!(!file.contains("secret"), "no values in the file: they're in the Keychain");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(home.join("signins.json")).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(store.save(signin(Provider::Claude, Kind::Token, " ")).unwrap_err(), "A sign-in needs a name");
}

#[test]
fn each_cli_gets_its_sign_in_the_way_it_reads_one() {
    let home = temp_dir("signins-env");
    let store = SignIns::open(&home);
    store.set_secrets(secrets());
    let token = store.save(signin(Provider::Claude, Kind::Token, "a@example.com")).unwrap();
    assert_eq!(store.environment(&token).unwrap(), [("CLAUDE_CODE_OAUTH_TOKEN".to_string(), format!("secret-for-{}", token.id))]);
    let key = store.save(signin(Provider::Claude, Kind::ApiKey, "Team key")).unwrap();
    assert_eq!(store.environment(&key).unwrap()[0].0, "ANTHROPIC_API_KEY");
    let go = store
        .save(SignIn { variable: Some("OPENCODE_API_KEY".into()), ..signin(Provider::Opencode, Kind::ApiKey, "OpenCode Go") })
        .unwrap();
    assert_eq!(store.environment(&go).unwrap()[0].0, "OPENCODE_API_KEY", "an OpenCode provider's own variable");
    store.set_secrets(Arc::new(|_, _| None));
    assert_eq!(
        store.environment(&token).unwrap_err(),
        "a@example.com isn't in the Keychain any more: sign in again",
        "missing: said, not started unsigned"
    );
}

/// A Codex account's home has the user's config linked in (what Codex loads: config, hooks, rules, skills, plugins,
/// prompts, AGENTS.md), never their threads, state or sockets: its tasks write those, and the user's own Codex runs
/// outside every profile. A home made before this keeps its links to what Codex loads and loses the rest.
#[test]
fn a_codex_account_has_a_home_of_its_own_sharing_only_what_codex_loads() {
    let home = temp_dir("signins-codex");
    let codex = home.join("dot-codex");
    for folder in ["sessions", "ipc", "skills", "rules"] {
        std::fs::create_dir_all(codex.join(folder)).unwrap();
    }
    for file in ["config.toml", "hooks.json", "AGENTS.md", "auth.json", "state_5.sqlite", "history.jsonl"] {
        std::fs::write(codex.join(file), file).unwrap();
    }
    let store = SignIns::open(&home);
    store.set_codex_dir(codex.clone());
    let account = store.save(signin(Provider::Codex, Kind::CodexHome, "c@example.com")).unwrap();
    let env = store.environment(&account).unwrap();
    assert_eq!(env[0].0, "CODEX_HOME");
    let own = std::path::PathBuf::from(&env[0].1);
    let linked = |name: &str| std::fs::symlink_metadata(own.join(name)).is_ok_and(|m| m.file_type().is_symlink());
    for name in ["config.toml", "hooks.json", "AGENTS.md", "skills", "rules"] {
        assert!(linked(name), "{name}: the user's, shared");
    }
    for name in ["sessions", "ipc", "state_5.sqlite", "history.jsonl", "auth.json"] {
        assert!(!own.join(name).exists(), "{name}: the account's own, never the user's");
    }
    // A home from before: its links to the user's threads and state go, what Codex loads stays.
    std::os::unix::fs::symlink(codex.join("sessions"), own.join("sessions")).unwrap();
    std::os::unix::fs::symlink(codex.join("state_5.sqlite"), own.join("state_5.sqlite")).unwrap();
    store.environment(&account).unwrap();
    assert!(!own.join("sessions").exists() && !own.join("state_5.sqlite").exists() && linked("config.toml"));
}

/// A Codex account has a home for each mode, so nothing an Auto task writes in its home (what Codex sources, loads or
/// resumes) is an Unrestricted one's: the Auto home holds the sign-in, the Unrestricted home links to it (Codex
/// rewrites it in place, so one refresh token, one holder). An Auto task's own folder is its home; an Unrestricted
/// one's, the account's whole folder. A home from before (its sign-in at the top) has it moved into the Auto home.
#[test]
fn a_codex_account_has_a_home_per_mode_and_one_sign_in() {
    use zerod::model::Permissions;
    let home = temp_dir("signins-codex-modes");
    let codex = home.join("dot-codex");
    std::fs::create_dir_all(&codex).unwrap();
    std::fs::write(codex.join("config.toml"), "model = \"gpt\"").unwrap();
    let store = SignIns::open(&home);
    store.set_codex_dir(codex.clone());
    let account = store.save(signin(Provider::Codex, Kind::CodexHome, "c@example.com")).unwrap();
    let folder = home.join("codex-homes").join(&account.id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("auth.json"), "{}").unwrap();
    let (auto, auto_own) = store.codex_home(&account, Permissions::Auto).unwrap();
    assert_eq!((auto.clone(), auto_own), (folder.join("a"), folder.join("a")));
    assert_eq!(store.folder(Provider::Codex, &account.id).unwrap(), folder.join("a"), "its sign-in's home");
    assert!(auto.join("auth.json").symlink_metadata().unwrap().is_file() && !folder.join("auth.json").exists(), "moved in");
    let (free, free_own) = store.codex_home(&account, Permissions::Unrestricted).unwrap();
    assert_eq!((free.clone(), free_own), (folder.join("u"), folder.clone()));
    for name in ["auth.json", "auth.json.lock", "auth.lock"] {
        assert_eq!(std::fs::read_link(free.join(name)).unwrap(), std::path::PathBuf::from("../a").join(name), "{name}");
    }
    assert_eq!(std::fs::read_to_string(free.join("config.toml")).unwrap(), "model = \"gpt\"", "the user's config there too");
    // Full access runs with no profile: never in a folder a profiled task writes, its own out of their reach, on the
    // account's one sign-in.
    let (full, full_own) = store.codex_home(&account, Permissions::Full).unwrap();
    assert!(!full.starts_with(home.join("codex-homes")), "{full:?}");
    assert_eq!(full_own, full);
    for name in ["auth.json", "auth.json.lock", "auth.lock"] {
        assert_eq!(std::fs::read_link(full.join(name)).unwrap(), auto.join(name), "{name}");
    }
    assert_eq!(std::fs::read_to_string(full.join("config.toml")).unwrap(), "model = \"gpt\"");
    store.delete(&account.id).unwrap();
    assert!(!full.exists() && !folder.exists(), "removed with the account");
    let account = store.save(signin(Provider::Codex, Kind::CodexHome, "d@example.com")).unwrap();
    let (auto, _) = store.codex_home(&account, Permissions::Auto).unwrap();
    // An Auto task that makes its sign-in a link (to a file the Unrestricted one would then write): refused.
    let _ = std::fs::remove_file(auto.join("auth.json"));
    std::os::unix::fs::symlink(home.join("elsewhere"), auto.join("auth.json")).unwrap();
    assert!(store.codex_home(&account, Permissions::Unrestricted).is_err());
}

/// A Codex thread is kept in its account's home: moved to another account (a usage limit, the user's choice), the record
/// of the account it leaves goes with it; taken in from the user's own Codex (`zero migrate`, a task from before), the
/// user's, unless its account has one. Codex resumes a thread from its file alone.
#[test]
fn a_codex_thread_goes_with_its_task_to_another_account() {
    use zerod::model::Permissions;
    let home = temp_dir("signins-codex-thread");
    let codex = home.join("dot-codex");
    let store = SignIns::open(&home);
    store.set_codex_dir(codex.clone());
    let a = store.save(signin(Provider::Codex, Kind::CodexHome, "a@example.com")).unwrap();
    let b = store.save(signin(Provider::Codex, Kind::CodexHome, "b@example.com")).unwrap();
    let (a_home, b_home) = (store.folder(Provider::Codex, &a.id).unwrap(), store.folder(Provider::Codex, &b.id).unwrap());
    let day = "sessions/2026/12/04/rollout-2026-12-04T10-00-00-t1.jsonl";
    std::fs::create_dir_all(a_home.join(day).parent().unwrap()).unwrap();
    std::fs::write(a_home.join(day), "on a").unwrap();
    store.carry_thread(Some(&a_home), &b_home, "t1").unwrap();
    assert_eq!(std::fs::read_to_string(b_home.join(day)).unwrap(), "on a", "where Codex looks for it, by its date");
    // Back to a after more turns on b: b's record goes, a's replaced, whatever the files' times say.
    std::fs::write(b_home.join(day), "on a, then b").unwrap();
    std::fs::File::options()
        .write(true)
        .open(a_home.join(day))
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(9999))
        .unwrap();
    store.carry_thread(Some(&b_home), &a_home, "t1").unwrap();
    assert_eq!(std::fs::read_to_string(a_home.join(day)).unwrap(), "on a, then b");
    // The user's own Codex's thread, taken in.
    let mine = "sessions/2026/11/30/rollout-2026-11-30T09-00-00-t2.jsonl";
    std::fs::create_dir_all(codex.join(mine).parent().unwrap()).unwrap();
    std::fs::write(codex.join(mine), "the user's").unwrap();
    store.carry_thread(None, &a_home, "t2").unwrap();
    assert_eq!(std::fs::read_to_string(a_home.join(mine)).unwrap(), "the user's");
    std::fs::write(a_home.join(mine), "on a since").unwrap();
    store.carry_thread(None, &a_home, "t2").unwrap();
    assert_eq!(std::fs::read_to_string(a_home.join(mine)).unwrap(), "on a since", "its account's own record stays");
    // A task with no account of its own (it started as the default, now at its limit) moves on: its record is found in
    // whichever account's home it was made, in either mode, and copied, never moved.
    let (a_free, _) = store.codex_home(&a, Permissions::Unrestricted).unwrap();
    let made = "sessions/2026/12/08/rollout-2026-12-08T09-00-00-t3.jsonl";
    std::fs::create_dir_all(a_free.join(made).parent().unwrap()).unwrap();
    std::fs::write(a_free.join(made), "on a, unrestricted").unwrap();
    store.carry_thread(None, &b_home, "t3").unwrap();
    assert_eq!(std::fs::read_to_string(b_home.join(made)).unwrap(), "on a, unrestricted");
    assert!(a_free.join(made).is_file(), "copied, not moved");
    // Back on a after turns on b (no account of its own, so no home it leaves): the longest record, b's, goes; a's
    // older copy isn't resumed. Codex only appends to it.
    std::fs::write(b_home.join(made), "on a, unrestricted, then b").unwrap();
    store.carry_thread(None, &a_free, "t3").unwrap();
    assert_eq!(std::fs::read_to_string(a_free.join(made)).unwrap(), "on a, unrestricted, then b");
    // Its account's home given, but the record isn't there: still found where it is.
    let elsewhere = "sessions/2026/12/08/rollout-2026-12-08T10-00-00-t4.jsonl";
    std::fs::create_dir_all(b_home.join(elsewhere).parent().unwrap()).unwrap();
    std::fs::write(b_home.join(elsewhere), "on b").unwrap();
    store.carry_thread(Some(&a_free), &a_home, "t4").unwrap();
    assert_eq!(std::fs::read_to_string(a_home.join(elsewhere)).unwrap(), "on b");
    // No record anywhere: the task doesn't start, and says why in words, not Codex's.
    let error = store.carry_thread(None, &a_home, "nowhere").unwrap_err();
    assert!(error.contains("conversation") && !error.contains("rollout"), "{error}");
}

/// The account a CLI runs as, told from its environment: an account's folder (Claude Code's, or a Codex home in any
/// mode), or its token. For a task from before Zero kept its sign-in with it.
#[test]
fn the_account_a_cli_runs_as_is_told_by_its_environment() {
    let home = temp_dir("signins-of-environment");
    let store = SignIns::open(&home);
    store.set_secrets(secrets());
    let claude = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let token = store.save(signin(Provider::Claude, Kind::Token, "b@example.com")).unwrap();
    let codex = store.save(signin(Provider::Codex, Kind::CodexHome, "c@example.com")).unwrap();
    let of = |cli, name: &str, value: String| store.of_environment(cli, &[("PATH".into(), "/bin".into()), (name.into(), value)]);
    let folder = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
    assert_eq!(of(Provider::Claude, "CLAUDE_CONFIG_DIR", folder(home.join("claude-homes").join(&claude.id))), Some(claude.id.clone()));
    assert_eq!(of(Provider::Claude, "CLAUDE_CODE_OAUTH_TOKEN", format!("secret-for-{}", token.id)), Some(token.id.clone()));
    for codex_home in [home.join("codex-homes").join(&codex.id).join(CODEX_AUTO), home.join("codex-full").join(&codex.id)] {
        assert_eq!(of(Provider::Codex, "CODEX_HOME", folder(codex_home)), Some(codex.id.clone()));
    }
    // Another CLI's account, a folder elsewhere, a token no account has: none.
    assert_eq!(of(Provider::Codex, "CLAUDE_CONFIG_DIR", folder(home.join("claude-homes").join(&claude.id))), None);
    assert_eq!(of(Provider::Claude, "CLAUDE_CONFIG_DIR", folder(home.join("elsewhere").join(&claude.id))), None);
    assert_eq!(of(Provider::Claude, "CLAUDE_CODE_OAUTH_TOKEN", "someone else's".into()), None);
}

/// A task writes its account's home, but zerod copies its thread outside every profile: it follows no link a task put
/// there, to a file or a folder, at either end, and copies only a plain file, never through one.
#[test]
fn a_codex_thread_is_carried_through_no_link() {
    use std::os::unix::fs::symlink;
    let home = temp_dir("signins-codex-links");
    let store = SignIns::open(&home);
    store.set_codex_dir(home.join("dot-codex"));
    let a = store.save(signin(Provider::Codex, Kind::CodexHome, "a@example.com")).unwrap();
    let b = store.save(signin(Provider::Codex, Kind::CodexHome, "b@example.com")).unwrap();
    let (a_home, b_home) = (store.folder(Provider::Codex, &a.id).unwrap(), store.folder(Provider::Codex, &b.id).unwrap());
    let secret = home.join("secret");
    std::fs::write(&secret, "the user's").unwrap();
    // A record that is a link to another file: never read, so never copied.
    std::fs::create_dir_all(a_home.join("sessions/d")).unwrap();
    symlink(&secret, a_home.join("sessions/d/rollout-x-t1.jsonl")).unwrap();
    assert!(store.carry_thread(Some(&a_home), &b_home, "t1").is_err(), "a link's file isn't a thread");
    assert!(!b_home.join("sessions/d/rollout-x-t1.jsonl").exists());
    // A link where the copy goes: replaced, never written through.
    let victim = home.join("victim");
    std::fs::write(&victim, "kept").unwrap();
    std::fs::create_dir_all(b_home.join("sessions/e")).unwrap();
    std::fs::create_dir_all(a_home.join("sessions/e")).unwrap();
    symlink(&victim, b_home.join("sessions/e/rollout-x-t2.jsonl")).unwrap();
    std::fs::write(a_home.join("sessions/e/rollout-x-t2.jsonl"), "thread").unwrap();
    store.carry_thread(Some(&a_home), &b_home, "t2").unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "kept", "nothing written through a link");
    // A folder on the way that's a link out of the home: not followed.
    std::fs::create_dir_all(home.join("elsewhere")).unwrap();
    std::fs::create_dir_all(a_home.join("sessions/f")).unwrap();
    std::fs::write(a_home.join("sessions/f/rollout-x-t3.jsonl"), "thread").unwrap();
    symlink(home.join("elsewhere"), b_home.join("sessions/f")).unwrap();
    let _ = store.carry_thread(Some(&a_home), &b_home, "t3");
    assert!(!home.join("elsewhere/rollout-x-t3.jsonl").exists(), "nothing written outside the home");
    // A link to a folder above (a loop): no endless walk.
    symlink("..", a_home.join("sessions/loop")).unwrap();
    assert!(store.carry_thread(Some(&a_home), &b_home, "t4").is_err());
}

/// The account a task started as is kept with it: once zerod opens again (a restart, a crash), the task resumes as it,
/// not as its CLI's default. Memory alone had it before (2026-12-24).
#[tokio::test]
async fn a_task_keeps_its_sign_in_when_zerod_opens_again() {
    let home = temp_dir("signins-kept");
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let runtime = || -> zerod::daemon::Runtime { Arc::new(|_, _, _| Ok(crate::common::play(vec![]).0)) };
    let daemon = zerod::daemon::Daemon::open(&home, runtime()).unwrap();
    daemon.signins.set_secrets(secrets());
    let _default = daemon.signins.save(signin(Provider::Claude, Kind::Token, "a@example.com")).unwrap();
    let chosen = daemon.signins.save(signin(Provider::Claude, Kind::Token, "b@example.com")).unwrap();
    let options =
        zerod::daemon::Options { cwd: Some(project.to_str().unwrap().into()), signin: Some(chosen.id.clone()), ..Default::default() };
    let id = daemon.start(Provider::Claude, "hi", options).unwrap();
    drop(daemon);
    let again = zerod::daemon::Daemon::open(&home, runtime()).unwrap();
    assert_eq!(again.get(&id).unwrap().signin, Some(chosen.id.clone()));
}

#[tokio::test]
async fn a_task_runs_as_its_sign_in_or_its_clis_default() {
    let home = temp_dir("signins-task");
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let daemon = zerod::daemon::Daemon::open(&home, Arc::new(|_, _, _| Ok(crate::common::play(vec![]).0))).unwrap();
    daemon.signins.set_secrets(secrets());
    let a = daemon.signins.save(signin(Provider::Claude, Kind::Token, "a@example.com")).unwrap();
    let b = daemon.signins.save(signin(Provider::Claude, Kind::Token, "b@example.com")).unwrap();
    let token = |id: &str| {
        zerod::process::environment(std::iter::empty(), id).into_iter().find(|(k, _)| k == "CLAUDE_CODE_OAUTH_TOKEN").map(|(_, v)| v)
    };
    let plain = daemon
        .start(Provider::Claude, "hi", zerod::daemon::Options { cwd: Some(project.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    assert_eq!(token(&plain), Some(format!("secret-for-{}", a.id)), "no account chosen: the CLI's default");
    let chosen = daemon
        .start(
            Provider::Claude,
            "hi",
            zerod::daemon::Options { cwd: Some(project.to_str().unwrap().into()), signin: Some(b.id.clone()), ..Default::default() },
        )
        .unwrap();
    assert_eq!(token(&chosen), Some(format!("secret-for-{}", b.id)));
    assert_eq!(daemon.get(&chosen).unwrap().signin.as_deref(), Some(b.id.as_str()), "kept with the task, for its restarts");
}

#[test]
fn a_sign_in_still_waiting_on_the_browser_is_no_ones_default_and_starts_nothing() {
    let store = SignIns::open(&temp_dir("signins-pending"));
    let waiting = store.save(SignIn { pending: true, ..signin(Provider::Codex, Kind::CodexHome, "Codex") }).unwrap();
    assert!(store.default_for(Provider::Codex).is_none(), "not signed in yet: tasks don't start as it");
    assert_eq!(store.environment(&waiting).unwrap_err(), "Codex is still signing in");
    store.save(SignIn { pending: false, label: "c@example.com".into(), ..waiting }).unwrap();
    assert_eq!(store.default_for(Provider::Codex).map(|s| s.label), Some("c@example.com".into()));
}

#[test]
fn a_claude_account_has_a_folder_of_its_own_sharing_everything_but_its_sign_in() {
    let home = temp_dir("signins-claude");
    let dot = home.join("dot-claude");
    std::fs::create_dir_all(dot.join("projects")).unwrap();
    std::fs::write(dot.join("settings.json"), "{}").unwrap();
    std::fs::write(dot.join(".credentials.json"), "{\"personal\": true}").unwrap();
    std::fs::write(home.join(".claude.json"), r#"{"oauthAccount": {"emailAddress": "me@example.com"}, "mcpServers": {"docs": {}}}"#)
        .unwrap();
    let store = SignIns::open(&home);
    store.set_claude_dir(dot);
    let account = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let env = store.environment(&account).unwrap();
    assert_eq!(env[0].0, "CLAUDE_CONFIG_DIR");
    let own = std::path::PathBuf::from(&env[0].1);
    assert!(std::fs::symlink_metadata(own.join("projects")).unwrap().file_type().is_symlink(), "conversations resume under any account");
    assert!(own.join("settings.json").exists());
    assert!(!own.join(".credentials.json").exists(), "its sign-in is its own, kept by Claude Code there");
    let state: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(own.join(".claude.json")).unwrap()).unwrap();
    assert!(state["mcpServers"]["docs"].is_object(), "the user's own Claude Code state to start from");
    assert!(state.get("oauthAccount").is_none(), "but not who they're signed in as");
}

/// Claude Code made a real `projects` in an account folder before Zero linked the user's: its conversations are merged
/// into the user's (nothing there overwritten), the folder moved aside, and the link made, so a task resumes anywhere.
#[test]
fn a_real_projects_folder_in_a_claude_account_is_merged_and_linked() {
    let home = temp_dir("signins-claude-projects");
    let dot = home.join("dot-claude");
    std::fs::create_dir_all(dot.join("projects/-work")).unwrap();
    std::fs::write(dot.join("projects/-work/both.jsonl"), "the user's").unwrap();
    let store = SignIns::open(&home);
    store.set_claude_dir(dot.clone());
    let account = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let own = store.folder(Provider::Claude, &account.id).unwrap();
    std::fs::remove_file(own.join("projects")).unwrap();
    std::fs::create_dir_all(own.join("projects/-work/memory")).unwrap();
    std::fs::write(own.join("projects/-work/both.jsonl"), "the account's").unwrap();
    std::fs::write(own.join("projects/-work/mine.jsonl"), "only here").unwrap();
    std::fs::write(own.join("projects/-work/memory/MEMORY.md"), "notes").unwrap();
    let own = store.folder(Provider::Claude, &account.id).unwrap();
    assert!(std::fs::symlink_metadata(own.join("projects")).unwrap().file_type().is_symlink());
    let read = |path: &str| std::fs::read_to_string(dot.join("projects").join(path)).unwrap();
    assert_eq!(read("-work/mine.jsonl"), "only here");
    assert_eq!(read("-work/memory/MEMORY.md"), "notes");
    assert_eq!(read("-work/both.jsonl"), "the user's", "nothing overwritten");
    let aside: Vec<_> = std::fs::read_dir(&own)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("projects.before-link-"))
        .collect();
    assert_eq!(aside.len(), 1, "moved aside, not deleted");
    assert_eq!(std::fs::read_to_string(aside[0].path().join("-work/both.jsonl")).unwrap(), "the account's");
}

fn usage(five: f64, seven: f64, seven_resets: i64) -> zerod::model::Usage {
    let window = |name: &str, used: f64, resets: i64| zerod::model::UsageWindow {
        name: name.into(),
        used,
        resets_at: Some(resets),
        ..Default::default()
    };
    zerod::model::Usage {
        limited: five >= 1.0,
        resets_at: (five >= 1.0).then_some(NOW + 3_600),
        windows: vec![window("5 hours", five, NOW + 3_600), window("7 days", seven, seven_resets)],
        ..Default::default()
    }
}
const NOW: i64 = 1_800_000_000;
const DAY: i64 = 86_400;

#[test]
fn a_task_runs_as_the_account_with_the_least_of_its_week_left_that_isnt_at_a_limit() {
    let store = SignIns::open(&temp_dir("signins-choose"));
    let account = |label: &str| store.save(signin(Provider::Claude, Kind::ClaudeHome, label)).unwrap();
    let (nearly, plenty, stopped, fresh) =
        (account("nearly@example.com"), account("plenty@example.com"), account("stopped@example.com"), account("fresh@example.com"));
    store.record_usage(&nearly.id, &usage(0.2, 0.9, NOW + 2 * DAY));
    store.record_usage(&plenty.id, &usage(0.1, 0.3, NOW + 5 * DAY));
    store.record_usage(&stopped.id, &usage(1.0, 0.95, NOW + DAY));
    let chosen = |except: Option<&str>| store.choose(Provider::Claude, NOW, except).map(|s| s.label);
    assert_eq!(
        chosen(None).as_deref(),
        Some("nearly@example.com"),
        "the least of its week left goes first; one at its 5-hour limit doesn't"
    );
    assert_eq!(chosen(Some(&nearly.id)).as_deref(), Some("plenty@example.com"), "then the next least");
    // Its week over, an account's allowance is whole again.
    store.record_usage(&nearly.id, &usage(0.2, 0.9, NOW - 60));
    assert_eq!(chosen(None).as_deref(), Some("plenty@example.com"));
    store.record_usage(&plenty.id, &usage(1.0, 0.3, NOW + 5 * DAY));
    store.record_usage(&nearly.id, &usage(1.0, 0.9, NOW + DAY));
    assert_eq!(chosen(None).as_deref(), Some("fresh@example.com"), "never used: whole, and used once the others can't be");
    let _ = fresh;
    store.delete(&store.choose(Provider::Claude, NOW, None).unwrap().id).unwrap();
    assert_eq!(chosen(None), None, "every account at a limit: none to switch to");
}

/// What a task hears of its account's usage adds to what's known, rather than wiping it: a report without window
/// figures (a limit said in an error, an account just switched to) keeps the windows read before, and one with a
/// window keeps the others.
#[test]
fn a_report_without_figures_keeps_the_accounts_windows() {
    let store = SignIns::open(&temp_dir("signins-merge"));
    let account = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    store.record_usage(&account.id, &usage(0.4, 0.7, NOW + DAY));
    store.record_usage(&account.id, &zerod::model::Usage { limited: false, resets_at: None, windows: vec![], ..Default::default() });
    assert_eq!(store.usage(&account.id).unwrap().windows.len(), 2, "kept");
    let week = zerod::model::UsageWindow { name: "7 days".into(), used: 0.8, resets_at: Some(NOW + DAY), read_at: None, model: None };
    store.record_usage(&account.id, &zerod::model::Usage { limited: false, resets_at: None, windows: vec![week], ..Default::default() });
    let now = store.usage(&account.id).unwrap();
    let used = |name: &str| now.windows.iter().find(|w| w.name == name).map(|w| w.used);
    assert_eq!((used("5 hours"), used("7 days")), (Some(0.4), Some(0.8)), "the week updated, the 5 hours kept");
}

/// A read of the account's plan is all its windows: one it no longer reports (a 5-hour window kept from an earlier
/// report, on a plan without one) goes, rather than staying at 0%.
#[test]
fn a_read_of_the_plan_drops_the_windows_it_no_longer_has() {
    let store = SignIns::open(&temp_dir("signins-replace"));
    let account = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    store.record_usage(&account.id, &usage(0.0, 0.5, NOW + DAY));
    let week = zerod::model::UsageWindow { name: "7 days".into(), used: 0.56, resets_at: Some(NOW + DAY), read_at: None, model: None };
    store.replace_usage(
        &account.id,
        &zerod::model::Usage { limited: false, resets_at: None, windows: vec![week.clone()], ..Default::default() },
    );
    assert_eq!(store.usage(&account.id).unwrap().windows, vec![week.clone()], "the 5 hours dropped");
    store.record_usage(&account.id, &zerod::model::Usage { limited: false, resets_at: None, windows: vec![], ..Default::default() });
    assert_eq!(store.usage(&account.id).unwrap().windows, vec![week.clone()], "and not brought back by a task's report");
    // A read that gave no window at all (its CLI answered without its rate limits) didn't read the plan: what was
    // known stays, rather than the account's usage going from the sidebar.
    store.replace_usage(&account.id, &zerod::model::Usage { limited: false, resets_at: None, windows: vec![], ..Default::default() });
    assert_eq!(store.usage(&account.id).unwrap().windows, vec![week], "kept");
}

#[test]
fn an_old_task_report_cannot_restore_a_limit_a_newer_plan_read_removed() {
    let home = temp_dir("signins-stale-limit");
    let store = SignIns::open(&home);
    let account = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let mut old = usage(1.0, 0.03, NOW + DAY);
    for window in &mut old.windows {
        window.read_at = Some(NOW);
    }
    store.record_usage(&account.id, &old);
    let plan = zerod::model::Usage {
        windows: vec![zerod::model::UsageWindow {
            name: "7 days".into(),
            used: 0.03,
            resets_at: Some(NOW + DAY),
            read_at: Some(NOW + 60),
            model: None,
        }],
        ..Default::default()
    };
    store.replace_usage(&account.id, &plan);
    let store = SignIns::open(&home);
    store.record_usage(&account.id, &old);
    assert_eq!(store.usage(&account.id), Some(plan), "an unrelated task event must not restore its old rejection");
    assert_eq!(store.choose(Provider::Claude, NOW + 61, None).map(|s| s.id), Some(account.id));
}

#[tokio::test(start_paused = true)]
async fn a_new_reported_limit_wakes_a_plan_read_once() {
    let store = SignIns::open(&temp_dir("signins-read-limit"));
    let account = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let report = usage(1.0, 0.03, NOW + DAY);
    store.record_usage(&account.id, &report);
    assert!(tokio::time::timeout(std::time::Duration::ZERO, store.read_now.notified()).await.is_ok(), "verify the rejection now");
    store.record_usage(&account.id, &report);
    assert!(tokio::time::timeout(std::time::Duration::ZERO, store.read_now.notified()).await.is_err(), "the same report is not new");
}

/// When a turn last ended on each account, to the second: what the app shows the most recently used account by. Kept
/// across a restart; a later turn moves it on, an earlier one (counted late) doesn't move it back.
#[test]
fn an_accounts_last_turn_is_kept_to_the_second() {
    let home = temp_dir("signins-last-turn");
    let store = SignIns::open(&home);
    let (a, b) = (
        store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap(),
        store.save(signin(Provider::Codex, Kind::CodexHome, "b@example.com")).unwrap(),
    );
    store.record_turn(&a.id, NOW);
    store.record_turn(&b.id, NOW + 61);
    store.record_turn(&a.id, NOW - 600);
    let last = SignIns::open(&home).last_turns();
    assert_eq!((last.get(&a.id), last.get(&b.id)), (Some(&NOW), Some(&(NOW + 61))));
    // Counted before the exact time was kept (activity only): the start of its last hour.
    std::fs::write(home.join("activity.json"), format!(r#"{{"old": {{"{}": 2}}}}"#, NOW / 3600)).unwrap();
    assert_eq!(SignIns::open(&home).last_turns().get("old"), Some(&(NOW / 3600 * 3600)));
}

/// Each account's activity, as a contribution graph counts it: the turns its tasks finished, by the hour they ended
/// in (the app puts them in the user's own days), kept across a restart.
#[test]
fn an_accounts_finished_turns_are_counted_by_the_hour() {
    let home = temp_dir("signins-activity");
    let store = SignIns::open(&home);
    let account = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    store.record_turn(&account.id, NOW);
    store.record_turn(&account.id, NOW + 60);
    store.record_turn(&account.id, NOW + 3_600);
    let counted = SignIns::open(&home).activity();
    assert_eq!(counted.get(&account.id).map(|hours| hours.values().copied().collect::<Vec<_>>()), Some(vec![2, 1]));
}

/// One Activity for every account: an account removed (or replaced by another sign-in) keeps its days and its name,
/// and a turn run as no sign-in of Zero's (the CLI's own) counts under its CLI.
#[test]
fn activity_outlives_the_accounts_it_counts() {
    let home = temp_dir("signins-activity-kept");
    let store = SignIns::open(&home);
    let gone = store.save(signin(Provider::Claude, Kind::Token, "a@example.com")).unwrap();
    let kept = store.save(signin(Provider::Codex, Kind::CodexHome, "b@example.com")).unwrap();
    store.record_turn(&gone.id, NOW);
    store.record_turn(&kept.id, NOW);
    store.delete(&gone.id).unwrap();
    store.record_turn("claude", NOW + 3_600);
    let again = SignIns::open(&home);
    let total = |id: &str| again.activity().get(id).map_or(0, |hours| hours.values().sum::<u32>());
    assert_eq!((total(&gone.id), total(&kept.id), total("claude")), (1, 1, 1));
    let names = again.named();
    assert_eq!(names.get(&gone.id).map(|s| s.label.as_str()), Some("a@example.com"), "the removed account's name kept");
    assert_eq!(names.get(&kept.id).map(|s| s.cli), Some(Provider::Codex));
}

/// A Claude account signed in in a folder of its own is named by what Claude Code keeps there: its email (unless the
/// user named it) and its plan. Nothing else of the sign-in is read.
#[test]
fn a_claude_folder_names_its_account() {
    let home = temp_dir("signins-claude-named");
    let store = SignIns::open(&home);
    store.set_claude_dir(home.join("dot-claude"));
    let fresh = store.save(signin(Provider::Claude, Kind::ClaudeHome, "Claude")).unwrap();
    let renamed = store.save(signin(Provider::Claude, Kind::ClaudeHome, "Work")).unwrap();
    let account = serde_json::json!({"oauthAccount": {"emailAddress": "a@example.com", "organizationName": "A's Organization",
        "organizationType": "claude_max", "planDisplayName": "Max"}});
    for id in [&fresh.id, &renamed.id] {
        let folder = store.folder(Provider::Claude, id).unwrap();
        std::fs::write(folder.join(".claude.json"), account.to_string()).unwrap();
    }
    assert!(store.name_claude_folders(), "something changed");
    let named = store.get(&fresh.id).unwrap();
    assert_eq!((named.label.as_str(), named.plan.as_deref()), ("a@example.com", Some("Max")));
    let kept = store.get(&renamed.id).unwrap();
    assert_eq!((kept.label.as_str(), kept.plan.as_deref()), ("Work", Some("Max")), "the user's name kept");
    assert!(!store.name_claude_folders(), "read again, nothing new");
}

/// An account its provider refused a model on (no access to it) isn't chosen for that model again; for others it is.
#[test]
fn an_account_refused_a_model_isnt_chosen_for_it() {
    let home = temp_dir("signins-refused");
    let store = SignIns::open(&home);
    let account = |label: &str| store.save(signin(Provider::Claude, Kind::ClaudeHome, label)).unwrap();
    let (nearly, plenty) = (account("nearly@example.com"), account("plenty@example.com"));
    store.record_usage(&nearly.id, &usage(0.2, 0.9, NOW + 2 * DAY));
    store.record_usage(&plenty.id, &usage(0.1, 0.3, NOW + 5 * DAY));
    store.refuse(&nearly.id, "claude-mythos-5-2");
    let chosen = |model: Option<&str>| store.choose_for(Provider::Claude, NOW, None, model).map(|s| s.label);
    assert_eq!(chosen(Some("claude-mythos-5-2")).as_deref(), Some("plenty@example.com"));
    assert_eq!(chosen(Some("claude-opus-5-5")).as_deref(), Some("nearly@example.com"), "other models still go by usage");
    assert_eq!(store.refused(&nearly.id), ["claude-mythos-5-2"]);
    store.refuse(&plenty.id, "claude-mythos-5-2");
    assert_eq!(chosen(Some("claude-mythos-5-2")), None, "no account can use it");
    // Kept for the next start.
    let again = SignIns::open(&home);
    assert_eq!(again.refused(&plenty.id), ["claude-mythos-5-2"]);
}

/// A limit its provider sets one model (a week of Fable used up) stops that model on the account, not the others.
#[test]
fn a_limit_on_one_model_leaves_the_account_free_for_the_others() {
    let store = SignIns::open(&temp_dir("signins-model-limit"));
    let only = store.save(signin(Provider::Claude, Kind::ClaudeHome, "only@example.com")).unwrap();
    let mut read = usage(0.1, 0.7, NOW + 5 * DAY);
    read.windows.push(zerod::model::UsageWindow {
        name: "7 days · Fable".into(),
        used: 1.0,
        resets_at: Some(NOW + 5 * DAY),
        model: Some("fable".into()),
        ..Default::default()
    });
    store.record_usage(&only.id, &read);
    let chosen = |model: Option<&str>| store.choose_for(Provider::Claude, NOW, None, model).map(|s| s.label);
    assert_eq!(chosen(Some("claude-fable-5-2")), None, "Fable is used up");
    assert_eq!(chosen(Some("fable")), None);
    assert_eq!(chosen(Some("claude-opus-5-5")).as_deref(), Some("only@example.com"), "Opus isn't");
    assert_eq!(chosen(None).as_deref(), Some("only@example.com"));
}

/// A limit on one model isn't the account refused that model, and a refusal isn't a limit: one of the account's
/// models limited leaves a refusal of another (no access) kept, and the limit ends at its reset, said as that model's.
#[test]
fn a_limit_on_one_model_and_a_refusal_of_another_stay_apart() {
    let store = SignIns::open(&temp_dir("signins-limit-not-refusal"));
    let pro = store.save(signin(Provider::Codex, Kind::CodexHome, "pro@example.com")).unwrap();
    store.refuse(&pro.id, "gpt-6.2-astra");
    store.record_usage(&pro.id, &usage(0.02, 0.02, NOW + 5 * DAY));
    let limit = zerod::model::Usage { limited: true, resets_at: Some(NOW + 3_600), ..Default::default() };
    store.record_usage(&pro.id, &zerod::model::Usage::heard_on(&limit, Some("gpt-6-astra")));
    assert_eq!(store.refused(&pro.id), ["gpt-6.2-astra"], "a limit on gpt-6-astra says nothing of gpt-6.2-astra");
    let chosen = |at: i64| store.start_as(Provider::Codex, at, Some("gpt-6-astra")).map(|s| s.label);
    assert_eq!(chosen(NOW), None, "the limit stops it until its reset");
    assert_eq!(store.model_limit(&pro.id, NOW, "gpt-6-astra"), Some(NOW + 3_600), "said as that model's, until its reset");
    assert_eq!(store.model_limit(&pro.id, NOW + 3_601, "gpt-6-astra"), None);
    assert_eq!(chosen(NOW + 3_601).as_deref(), Some("pro@example.com"), "after it, the account again, no step of the user's");
    // A full window of the account's, heard on the model: an ordinary limit, not the model's alone.
    let other = store.save(signin(Provider::Codex, Kind::CodexHome, "other@example.com")).unwrap();
    let hours = zerod::model::UsageWindow { name: "5 hours".into(), used: 1.0, resets_at: Some(NOW + 600), ..Default::default() };
    let full = zerod::model::Usage { limited: true, resets_at: Some(NOW + 600), windows: vec![hours], ..Default::default() };
    store.record_usage(&other.id, &zerod::model::Usage::heard_on(&full, Some("gpt-6-astra")));
    assert_eq!(store.model_limit(&other.id, NOW, "gpt-6-astra"), None);
}

/// What a task's CLI says of its account's usage, on `model`: a window it says is full while it was let through is
/// another model's, and nothing to stop this one; a refusal is this model's alone.
#[test]
fn a_tasks_report_of_its_accounts_usage_is_its_models() {
    let window =
        |name: &str, used: f64| zerod::model::UsageWindow { name: name.into(), used, resets_at: Some(NOW + DAY), ..Default::default() };
    let allowed =
        zerod::model::Usage { windows: vec![window("7 days", 0.7), window("seven day overage included", 1.0)], ..Default::default() };
    let heard = zerod::model::Usage::heard_on(&allowed, Some("claude-opus-5-5"));
    assert_eq!(heard.windows, [window("7 days", 0.7)], "the full one isn't Opus's");
    assert!(!heard.limited);

    let refused = zerod::model::Usage {
        limited: true,
        resets_at: Some(NOW + 3_600),
        windows: vec![window("5 hours", 1.0), window("7 days", 0.7)],
        ..Default::default()
    };
    let heard = zerod::model::Usage::heard_on(&refused, Some("claude-fable-5-2"));
    assert!(!heard.limited, "not the whole account");
    let full = zerod::model::UsageWindow { name: "5 hours · Fable".into(), model: Some("fable".into()), ..window("5 hours", 1.0) };
    assert_eq!(heard.windows, [full, window("7 days", 0.7)]);
    // Refused with no window named: its model is out until the reset it said.
    let bare = zerod::model::Usage { limited: true, resets_at: Some(NOW + 3_600), ..Default::default() };
    let heard = zerod::model::Usage::heard_on(&bare, Some("fable"));
    assert_eq!(heard.windows[0].model.as_deref(), Some("fable"));
    assert_eq!((heard.windows[0].used, heard.windows[0].resets_at), (1.0, Some(NOW + 3_600)));
    // Its model not known: the account's, as before.
    assert_eq!(zerod::model::Usage::heard_on(&refused, None), refused);
}

/// Which account a task is carried on to when another reaches its limit (`switch_to`): only one the user would have
/// it use so. Unset, that is a personal subscription (a plan that is no team's, or none known) and never a Team,
/// Business or Enterprise plan nor an API key, billed apart; set, it is as the user set it, and a save of the account
/// by a page keeps it. Listed for the page (`at_limit`).
#[test]
fn an_account_is_carried_on_to_at_a_limit_only_if_it_is_one_to_use_so() {
    let home = temp_dir("signins-at-limit");
    let store = SignIns::open(&home);
    let account = |kind: Kind, label: &str, plan: Option<&str>| {
        store.save(SignIn { plan: plan.map(String::from), ..signin(Provider::Claude, kind, label) }).unwrap()
    };
    let own = account(Kind::ClaudeHome, "me", Some("max"));
    let team = account(Kind::ClaudeHome, "team", Some("Team"));
    let enterprise = account(Kind::ClaudeHome, "enterprise", Some("claude_enterprise"));
    let business = account(Kind::ClaudeHome, "business", Some("business"));
    let key = account(Kind::ApiKey, "key", None);
    let token = account(Kind::Token, "token", None);
    let pro = account(Kind::ClaudeHome, "pro", Some("pro"));
    let used = |s: &SignIn| store.at_limit(&store.get(&s.id).unwrap());
    assert_eq!([&own, &team, &enterprise, &business, &key, &token, &pro].map(used), [true, false, false, false, false, true, true]);

    // Leaving `own` at its limit: the personal ones, in the usual order (the first here, all unused); never the rest.
    let to = |leaving: &SignIn| store.switch_to(Provider::Claude, NOW, &leaving.id, None).map(|s| s.label);
    assert_eq!(to(&own).as_deref(), Some("token"));
    store.delete(&token.id).unwrap();
    assert_eq!(to(&own).as_deref(), Some("pro"));
    store.delete(&pro.id).unwrap();
    assert_eq!(to(&own), None, "a Team, a Business and an Enterprise plan and a key are left: none is used unasked");
    // What starts a task is as before: any account, by the usual order.
    assert!(store.choose(Provider::Claude, NOW, Some(&own.id)).is_some());

    // The user's word either way, kept across a restart and through a page's save of the account.
    store.set_at_limit(&key.id, Some(true)).unwrap();
    assert_eq!(to(&own).as_deref(), Some("key"));
    store.set_at_limit(&own.id, Some(false)).unwrap();
    assert_eq!(to(&key), None, "its own turned off: a key at its limit goes nowhere");
    let again = SignIns::open(&home);
    assert_eq!((again.at_limit(&again.get(&key.id).unwrap()), again.at_limit(&again.get(&own.id).unwrap())), (true, false));
    let resaved = again.save(SignIn { at_limit: None, label: "Key 2".into(), ..again.get(&key.id).unwrap() }).unwrap();
    assert_eq!(resaved.at_limit, Some(true), "a save that says nothing of it keeps it");
    again.set_at_limit(&key.id, None).unwrap();
    assert!(!again.at_limit(&again.get(&key.id).unwrap()), "unset again: as its kind is by itself");
    assert!(again.set_at_limit("no-such", Some(true)).is_err());
}

/// Which account a new task starts as (`start_as`): its CLI's default; with that one at its limit (or signed out, or
/// refused the task's model), an account the user would have used so (`at_limit`), by the usual order; never, by
/// itself, a Team account or a key. None: no account to start as.
#[test]
fn a_new_task_starts_as_the_default_account_or_one_allowed_at_its_limit() {
    use zerod::model::Usage;
    let home = temp_dir("signins-start-as");
    let store = SignIns::open(&home);
    let account = |kind: Kind, label: &str, plan: Option<&str>| {
        store.save(SignIn { plan: plan.map(String::from), ..signin(Provider::Claude, kind, label) }).unwrap()
    };
    let team = account(Kind::ClaudeHome, "team", Some("team"));
    let own = account(Kind::ClaudeHome, "me", Some("max"));
    let other = account(Kind::ClaudeHome, "other", Some("pro"));
    let key = account(Kind::ApiKey, "key", None);
    let starts = || store.start_as(Provider::Claude, NOW, None).map(|s| s.label);
    // The first is the default until the user picks one: here the Team account, their own choice by being first.
    assert_eq!(starts().as_deref(), Some("team"));
    store.set_default(Provider::Claude, &own.id).unwrap();
    assert_eq!(starts().as_deref(), Some("me"), "the default, whatever the others have left");
    // Used more than the default, the other is still not what a task starts as: the default is.
    let week = |used: f64| Usage {
        windows: vec![zerod::model::UsageWindow { name: "7 days".into(), used, resets_at: Some(NOW + DAY), ..Default::default() }],
        ..Default::default()
    };
    store.replace_usage(&other.id, &week(0.9));
    assert_eq!(starts().as_deref(), Some("me"));
    // The default at its limit: an account allowed for that, never the Team one or the key.
    let stopped = Usage { limited: true, resets_at: Some(NOW + 3_600), ..Default::default() };
    store.replace_usage(&own.id, &stopped);
    assert_eq!(starts().as_deref(), Some("other"));
    store.replace_usage(&other.id, &stopped);
    assert_eq!(starts(), None, "the Team account and the key are free, and not started as unasked");
    store.set_at_limit(&key.id, Some(true)).unwrap();
    assert_eq!(starts().as_deref(), Some("key"), "allowed by the user");
    // The default itself a Team account: it is what the user chose, so tasks start as it.
    store.set_default(Provider::Claude, &team.id).unwrap();
    assert_eq!(starts().as_deref(), Some("team"));
}

fn account_in(store: &SignIns, label: &str, plan: &str) -> SignIn {
    store.save(SignIn { plan: Some(plan.into()), ..signin(Provider::Codex, Kind::CodexHome, label) }).unwrap()
}

/// Why no account of a CLI's is one a task can start as (`none_to_start`), said as it is: none signed in to Zero; the
/// one there is signed out (by its name); every one at its limit (until the first resets, by the clock given); or
/// free ones there are, and none the user allowed to take over. Never "add one" while accounts are there.
#[test]
fn why_no_account_can_start_a_task_is_said_as_it_is() {
    use zerod::model::Usage;
    let home = temp_dir("signins-none-to-start");
    let store = SignIns::open(&home);
    let why = || store.none_to_start(Provider::Codex, NOW, None, |at| format!("t+{}", at - NOW));
    assert_eq!(why(), "Codex runs in Zero on an account signed in to Zero: add one in Settings › Agents");
    let account = |label: &str, plan: &str| account_in(&store, label, plan);
    let own = account("me@example.com", "plus");
    assert!(store.start_as(Provider::Codex, NOW, None).is_some(), "one to start as: nothing to say");
    store.signed_out(&own.id);
    assert_eq!(why(), "me@example.com's sign-in expired: sign in again in Settings › Agents");
    let team = account("me@work.example", "team");
    assert_eq!(why(), "me@example.com's sign-in expired: sign in again in Settings › Agents", "the default, by its name");
    // Signed in again, and at its limit: the Team account is free, and not one to take over unasked.
    // (A read of its usage with its plan's figures is what says an account is signed in again.)
    let full = zerod::model::UsageWindow { name: "5 hours".into(), used: 1.0, resets_at: Some(NOW + 7_200), ..Default::default() };
    store.replace_usage(&own.id, &Usage { limited: true, resets_at: Some(NOW + 7_200), windows: vec![full], ..Default::default() });
    assert_eq!(why(), "me@work.example has room, but takes over only when you allow it: Settings › Agents");
    // Every one at its limit: until the first of them resets.
    store.replace_usage(&team.id, &Usage { limited: true, resets_at: Some(NOW + 3_600), ..Default::default() });
    assert_eq!(why(), "Every Codex account is at its limit until t+3600");
    // A model no account may use.
    store.replace_usage(&own.id, &Usage::default());
    store.replace_usage(&team.id, &Usage::default());
    store.refuse(&own.id, "gpt-6");
    store.refuse(&team.id, "gpt-6");
    let said = store.none_to_start(Provider::Codex, NOW, Some("gpt-6"), |_| String::new());
    assert_eq!(said, "No Codex account can use gpt-6");
    // Its limit only on the task's model: said so, and until when.
    let store = SignIns::open(&temp_dir("signins-none-to-start-model"));
    let own = account_in(&store, "me@example.com", "plus");
    account_in(&store, "me@work.example", "team");
    let limit = Usage { limited: true, resets_at: Some(NOW + 1_800), ..Default::default() };
    store.record_usage(&own.id, &Usage::heard_on(&limit, Some("gpt-6.2-astra")));
    assert_eq!(
        store.none_to_start(Provider::Codex, NOW, Some("gpt-6.2-astra"), |at| format!("t+{}", at - NOW)),
        "me@example.com has used its gpt-6.2-astra limit until t+1800. me@work.example has room, but takes over only when you allow it: Settings › Agents"
    );
}

#[test]
fn a_model_refused_is_told_from_a_busy_one() {
    use zerod::signins::refuses_model;
    assert!(refuses_model(
        "There's an issue with the selected model (claude-mythos-5-2). It may not exist or you may not have access to it. Run /model to pick a different model."
    ));
    assert!(refuses_model("The 'gpt-6' model is not supported when using Codex with a ChatGPT account."));
    assert!(refuses_model("model_not_found: The model `gpt-6` does not exist or you do not have access to it."));
    assert!(!refuses_model("API Error: 529 Overloaded"));
    assert!(!refuses_model("You've hit your limit"));
    // Codex's words for a model a ChatGPT account has no access to (status 400, model_not_found).
    assert!(refuses_model("The 'gpt-6.2-astra' model is not supported when using Codex with a ChatGPT account."));
    // A limit that names the model is a limit, never a refusal kept for good.
    assert!(!refuses_model("You've hit your usage limit for gpt-6-astra. You may not have access to this model until 9:09 AM."));
}

#[tokio::test]
async fn codex_and_opencode_get_zeros_own_tools_as_claude_code_does_from_its_plugin() {
    let home = temp_dir("zero-mcp");
    let daemon = zerod::daemon::Daemon::open(&home, Arc::new(|_, _, _| Ok(crate::common::play(vec![]).0))).unwrap();
    let start = |provider| {
        daemon.start(provider, "hi", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() }).unwrap()
    };
    for provider in [Provider::Codex, Provider::Opencode] {
        let id = start(provider);
        let mcp = daemon.session(&id).unwrap().snapshot().mcp;
        let zero = mcp.iter().find(|s| s.id == "zero").unwrap_or_else(|| panic!("{provider:?} has no Zero tools: {mcp:?}"));
        assert_eq!(zero.args, ["mcp"], "zerod's MCP server: scratchpads and the browser");
        assert!(zero.env.contains(&("ZERO_SESSION".to_string(), id.clone())), "for this task's browser");
    }
    let claude = start(Provider::Claude);
    assert!(
        daemon.session(&claude).unwrap().snapshot().mcp.iter().all(|s| s.id != "zero"),
        "Claude Code has them from Zero's plugin already"
    );
}

#[test]
fn a_claude_account_switched_to_a_token_keeps_its_id_and_uses_the_users_own_folder() {
    let home = temp_dir("signins-to-token");
    let dot = home.join("dot-claude");
    std::fs::create_dir_all(&dot).unwrap();
    let store = SignIns::open(&home);
    store.set_claude_dir(dot);
    store.set_secrets(secrets());
    let account = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let folder = std::path::PathBuf::from(&store.environment(&account).unwrap()[0].1);
    assert!(folder.exists());
    let token = store.save(SignIn { kind: Kind::Token, ..account.clone() }).unwrap();
    assert_eq!(token.id, account.id, "tasks set to it carry on as it");
    assert_eq!(
        store.environment(&token).unwrap(),
        [("CLAUDE_CODE_OAUTH_TOKEN".to_string(), format!("secret-for-{}", account.id))],
        "the token alone: the user's own Claude Code folder for everything else, MCP sign-ins included"
    );
    assert!(!folder.exists(), "its own folder gone with it");
}

/// Zero reads each account's usage itself: again in a quarter of an hour, or just after a window resets if that's
/// sooner (a limit's end read at once); a read that failed is tried again less and less often, at most half an hour
/// apart, so a provider that's down isn't hammered.
#[test]
fn usage_is_read_every_quarter_hour_just_after_a_reset_and_less_often_while_reads_fail() {
    use zerod::model::{Usage, UsageWindow};
    let window =
        |used: f64, resets: i64| UsageWindow { name: "5 hours".into(), used, resets_at: Some(resets), read_at: Some(NOW), model: None };
    let read = Usage { windows: vec![window(0.2, NOW + 3_600)], ..Default::default() };
    assert_eq!(next_read(NOW, Some(&read), 0), NOW + 15 * 60);
    let resetting = Usage { windows: vec![window(0.9, NOW + 300)], ..Default::default() };
    assert_eq!(next_read(NOW, Some(&resetting), 0), NOW + 330, "just after the reset");
    let stopped = Usage { limited: true, resets_at: Some(NOW + 120), windows: vec![], ..Default::default() };
    assert_eq!(next_read(NOW, Some(&stopped), 0), NOW + 150);
    let reset = Usage { windows: vec![window(0.9, NOW - 60)], ..Default::default() };
    assert_eq!(next_read(NOW, Some(&reset), 0), NOW + 15 * 60, "a reset that's passed isn't waited for");
    let failed: Vec<i64> = [1, 2, 3, 4, 10].iter().map(|n| next_read(NOW, None, *n) - NOW).collect();
    assert_eq!(failed, [60, 120, 240, 480, 1800]);
}

/// A read that says the account's plan has no windows (an API-billed account) is kept as such, its figures gone.
#[test]
fn a_plan_without_limits_is_kept_as_such() {
    let store = SignIns::open(&temp_dir("signins-no-limits"));
    let account = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    store.record_usage(&account.id, &usage(0.4, 0.7, NOW + DAY));
    store.replace_usage(&account.id, &zerod::model::Usage { no_limits: true, ..Default::default() });
    let kept = store.usage(&account.id).unwrap();
    assert!(kept.no_limits && kept.windows.is_empty());
}

/// A Keychain of the test's own: what's read and written, by (service, account).
fn keychain(store: &SignIns) -> Arc<std::sync::Mutex<std::collections::HashMap<(String, String), String>>> {
    let items: Arc<std::sync::Mutex<std::collections::HashMap<(String, String), String>>> = Arc::default();
    let read = items.clone();
    store.set_secrets(Arc::new(move |service: &str, account: &str| read.lock().unwrap().get(&(service.into(), account.into())).cloned()));
    // No Claude running in any folder, unless a test says so.
    store.set_in_use(Arc::new(|_: &std::path::Path| false));
    let write = items.clone();
    store.set_store(Arc::new(move |service: &str, account: &str, value: Option<&str>| {
        let key = (service.to_string(), account.to_string());
        match value {
            Some(value) => write.lock().unwrap().insert(key, value.into()),
            None => write.lock().unwrap().remove(&key),
        };
        Ok(())
    }));
    items
}

/// Claude Code's Keychain item for a folder, as it names it: the folder's own, where it keeps its sign-in and its MCP
/// servers' alike.
fn item_of(store: &SignIns, signin: &SignIn) -> (String, String) {
    let folder = std::path::PathBuf::from(&store.environment(signin).unwrap()[0].1);
    (claude_keychain(Some(&folder)), claude_user())
}

fn entry(token: &str, expires: i64) -> serde_json::Value {
    serde_json::json!({"serverName": "linear", "accessToken": token, "refreshToken": format!("r-{token}"), "expiresAt": expires})
}

#[test]
fn claude_names_a_folders_keychain_item_by_its_path() {
    assert_eq!(claude_keychain(None), "Claude Code-credentials", "the user's own folder");
    let hash: String =
        zerod::integrations::sha256(b"/Users/me/.zero/zerod/claude-homes/abc")[..4].iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        claude_keychain(Some(std::path::Path::new("/Users/me/.zero/zerod/claude-homes/abc"))),
        format!("Claude Code-credentials-{hash}")
    );
}

/// An MCP server's sign-in (its OAuth) is kept by Claude Code in each folder's Keychain item: signed in once, in any
/// account's folder, Zero keeps it and gives it to every account's folder as its task starts, leaving the account's
/// own sign-in there as it was.
#[test]
fn an_mcp_servers_sign_in_in_one_claude_folder_is_every_accounts() {
    let home = temp_dir("signins-mcp-share");
    let store = SignIns::open(&home);
    store.set_claude_dir(home.join("dot-claude"));
    let items = keychain(&store);
    let a = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let b = store.save(signin(Provider::Claude, Kind::ClaudeHome, "b@example.com")).unwrap();
    let (item_a, item_b) = (item_of(&store, &a), item_of(&store, &b));
    let signed_in = serde_json::json!({"claudeAiOauth": {"accessToken": "a-account"}, "mcpOAuth": {"linear|abc": entry("t1", 100)}});
    items.lock().unwrap().insert(item_a.clone(), signed_in.to_string());
    items.lock().unwrap().insert(item_b.clone(), serde_json::json!({"claudeAiOauth": {"accessToken": "b-account"}}).to_string());

    // Zero's own short runs of Claude Code (its usage, its models) leave the item alone: only a task's start writes it.
    store.environment(&b).unwrap();
    assert!(items.lock().unwrap()[&item_b].find("mcpOAuth").is_none(), "not written for a usage read");
    store.task_environment(&b, &[]).unwrap();
    let b_now: serde_json::Value = serde_json::from_str(&items.lock().unwrap()[&item_b]).unwrap();
    assert_eq!(b_now["mcpOAuth"]["linear|abc"], entry("t1", 100), "signed in to Linear in a's folder: b's has it too");
    assert_eq!(b_now["claudeAiOauth"]["accessToken"], "b-account", "b's own sign-in untouched");
    assert!(items.lock().unwrap().contains_key(&(KEYCHAIN.to_string(), "mcp:linear|abc".to_string())), "Zero keeps it itself");

    // a gone, its folder and item with it: what Zero kept still reaches a new account's folder.
    store.delete(&a.id).unwrap();
    items.lock().unwrap().remove(&item_a);
    let c = store.save(signin(Provider::Claude, Kind::ClaudeHome, "c@example.com")).unwrap();
    let item_c = item_of(&store, &c);
    items.lock().unwrap().insert(item_c.clone(), serde_json::json!({"claudeAiOauth": {"accessToken": "c-account"}}).to_string());
    store.task_environment(&c, &[]).unwrap();
    let c_now: serde_json::Value = serde_json::from_str(&items.lock().unwrap()[&item_c]).unwrap();
    assert_eq!(c_now["mcpOAuth"]["linear|abc"]["accessToken"], "t1");
}

/// A server Zero keeps and signs in to itself takes the place of the CLI's own of that name: its sign-in isn't shared
/// into an account's item, which a write may cost the account's own sign-in (renewed by Claude Code meanwhile).
#[test]
fn a_server_zero_signs_in_to_itself_isnt_shared_into_an_accounts_item() {
    let home = temp_dir("signins-mcp-kept");
    let store = SignIns::open(&home);
    store.set_claude_dir(home.join("dot-claude"));
    let items = keychain(&store);
    let a = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let b = store.save(signin(Provider::Claude, Kind::ClaudeHome, "b@example.com")).unwrap();
    let (item_a, item_b) = (item_of(&store, &a), item_of(&store, &b));
    items.lock().unwrap().insert(item_a.clone(), serde_json::json!({"mcpOAuth": {"amie|abc": entry("t1", 100)}}).to_string());
    let theirs = serde_json::json!({"claudeAiOauth": {"accessToken": "b-account"}}).to_string();
    items.lock().unwrap().insert(item_b.clone(), theirs.clone());

    store.task_environment(&b, &["amie"]).unwrap();
    assert_eq!(items.lock().unwrap()[&item_b], theirs, "b's item not written");
}

/// Claude Code refreshes a server's sign-in in the folder whose task it runs: the latest to expire is the one every
/// folder gets, and a folder not signed in yet (no item) isn't given one before its account is.
#[test]
fn the_latest_refreshed_mcp_sign_in_is_the_one_shared() {
    let home = temp_dir("signins-mcp-fresh");
    let store = SignIns::open(&home);
    store.set_claude_dir(home.join("dot-claude"));
    let items = keychain(&store);
    let a = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let b = store.save(signin(Provider::Claude, Kind::ClaudeHome, "b@example.com")).unwrap();
    let pending = store.save(SignIn { pending: true, ..signin(Provider::Claude, Kind::ClaudeHome, "Claude") }).unwrap();
    let (item_a, item_b) = (item_of(&store, &a), item_of(&store, &b));
    let item_pending = item_of(&store, &SignIn { pending: false, ..pending.clone() });
    items.lock().unwrap().insert(item_a.clone(), serde_json::json!({"mcpOAuth": {"linear|abc": entry("old", 100)}}).to_string());
    items.lock().unwrap().insert(item_b.clone(), serde_json::json!({"mcpOAuth": {"linear|abc": entry("new", 200)}}).to_string());

    store.task_environment(&a, &[]).unwrap();
    let a_now: serde_json::Value = serde_json::from_str(&items.lock().unwrap()[&item_a]).unwrap();
    assert_eq!(a_now["mcpOAuth"]["linear|abc"], entry("new", 200), "b refreshed it since");
    store.task_environment(&b, &[]).unwrap();
    let b_now: serde_json::Value = serde_json::from_str(&items.lock().unwrap()[&item_b]).unwrap();
    assert_eq!(b_now["mcpOAuth"]["linear|abc"], entry("new", 200), "a's older one doesn't go back");
    assert!(!items.lock().unwrap().contains_key(&item_pending), "an account still signing in has no item made for it");
}

/// A Claude Code token switched to a browser sign-in: the same account, signed in in a folder of its own under the
/// token's id, so tasks set to it carry on and its activity and usage stay; the token goes from the Keychain.
#[test]
fn a_token_switched_to_a_folder_keeps_its_id_and_activity_and_lets_the_token_go() {
    let home = temp_dir("signins-token-to-folder");
    let store = SignIns::open(&home);
    store.set_claude_dir(home.join("dot-claude"));
    let items = keychain(&store);
    let token = store.save(signin(Provider::Claude, Kind::Token, "Claude account")).unwrap();
    items.lock().unwrap().insert((KEYCHAIN.into(), token.id.clone()), "the-token".into());
    store.record_turn(&token.id, 7200);

    let switched = store
        .switched_to_folder(&token.id, zerod::codex_login::Account { email: Some("me@example.com".into()), plan: Some("max".into()) })
        .unwrap();
    assert_eq!((switched.id.as_str(), switched.kind, switched.label.as_str()), (token.id.as_str(), Kind::ClaudeHome, "me@example.com"));
    assert_eq!(switched.plan.as_deref(), Some("max"));
    assert_eq!(store.environment(&switched).unwrap()[0].0, "CLAUDE_CONFIG_DIR");
    assert!(!items.lock().unwrap().contains_key(&(KEYCHAIN.to_string(), token.id.clone())), "the token let go");
    assert_eq!(store.activity()[&token.id].values().sum::<u32>(), 1, "its activity kept");
}

/// Claude Code rotates an account's refresh token as it renews it, and writes the folder's item as it does: an item
/// written over at the same time would lose that and sign the account out. So a folder with Claude running in it (a
/// task's, or one the user started there) isn't written; it gets its servers' sign-ins at its next start with none.
#[test]
fn a_folder_claude_is_running_in_is_left_until_its_next_start() {
    let home = temp_dir("signins-mcp-busy");
    let store = SignIns::open(&home);
    store.set_claude_dir(home.join("dot-claude"));
    let items = keychain(&store);
    let a = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let b = store.save(signin(Provider::Claude, Kind::ClaudeHome, "b@example.com")).unwrap();
    let (item_a, item_b) = (item_of(&store, &a), item_of(&store, &b));
    items.lock().unwrap().insert(item_a, serde_json::json!({"mcpOAuth": {"linear|abc": entry("t1", 100)}}).to_string());
    let before = serde_json::json!({"claudeAiOauth": {"accessToken": "b-account"}}).to_string();
    items.lock().unwrap().insert(item_b.clone(), before.clone());

    let running = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let busy = running.clone();
    store.set_in_use(Arc::new(move |_: &std::path::Path| busy.load(std::sync::atomic::Ordering::SeqCst)));
    store.task_environment(&b, &[]).unwrap();
    assert_eq!(items.lock().unwrap()[&item_b], before, "Claude is running in b's folder: not written");
    running.store(false, std::sync::atomic::Ordering::SeqCst);
    store.task_environment(&b, &[]).unwrap();
    assert!(items.lock().unwrap()[&item_b].contains("linear|abc"), "its next start with none running");
}

/// What Zero writes to a folder's item is the servers' sign-ins it adds or renews, and nothing else: the account's own
/// sign-in, and every other server's, stay as they were read, to the byte.
#[test]
fn only_the_servers_sign_ins_added_change_in_a_folders_item() {
    let home = temp_dir("signins-mcp-bytes");
    let store = SignIns::open(&home);
    store.set_claude_dir(home.join("dot-claude"));
    let items = keychain(&store);
    let a = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let b = store.save(signin(Provider::Claude, Kind::ClaudeHome, "b@example.com")).unwrap();
    let (item_a, item_b) = (item_of(&store, &a), item_of(&store, &b));
    let new = serde_json::json!({"mcpOAuth": {"linear|abc": entry("new", 200), "amie|x": entry("amie", 50)}});
    items.lock().unwrap().insert(item_a, new.to_string());
    let account = r#"{"zeta":1, "accessToken":"b-account","expiresAt":1.50e3}"#;
    let other = r#"{ "accessToken" : "o" }"#;
    let old = r#"{"accessToken":"old","expiresAt":100}"#;
    let before = format!(r#"{{"claudeAiOauth": {account},"mcpOAuth":{{"other|y":{other},"linear|abc":{old}}} }}"#);
    items.lock().unwrap().insert(item_b.clone(), before);

    store.task_environment(&b, &[]).unwrap();
    let after = items.lock().unwrap()[&item_b].clone();
    let renewed = entry("new", 200).to_string();
    let added = entry("amie", 50).to_string();
    assert_eq!(
        after,
        format!(r#"{{"claudeAiOauth": {account},"mcpOAuth":{{"other|y":{other},"linear|abc":{renewed},"amie|x":{added}}} }}"#)
    );

    let bare = store.save(signin(Provider::Claude, Kind::ClaudeHome, "c@example.com")).unwrap();
    let item_c = item_of(&store, &bare);
    items.lock().unwrap().insert(item_c.clone(), format!(r#"{{"claudeAiOauth":{account}}}"#));
    store.task_environment(&bare, &[]).unwrap();
    let after = items.lock().unwrap()[&item_c].clone();
    assert!(after.starts_with(&format!(r#"{{"claudeAiOauth":{account},"mcpOAuth":{{"#)), "{after}");
    let parsed: serde_json::Value = serde_json::from_str(&after).unwrap();
    assert_eq!(parsed["mcpOAuth"].as_object().unwrap().len(), 3, "linear and amie from a, the other from b");
}

/// Whether Claude runs in a folder is told from the processes' environments: any with CLAUDE_CONFIG_DIR set to it.
#[test]
fn a_process_started_in_a_claude_folder_is_seen() {
    let folder = temp_dir("signins-in-use").join("claude-homes").join("abc");
    assert!(!folder_in_use(&folder));
    let home = temp_dir("signins-in-use-home");
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
        .args(["mcp", "--home", &home.join("zerod").to_string_lossy(), "--socket", &home.join("none.sock").to_string_lossy()])
        .env("HOME", &home)
        .env("CLAUDE_CONFIG_DIR", &folder)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .map(crate::common::Started)
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let seen = folder_in_use(&folder);
    let other = folder_in_use(&folder.with_file_name("ab"));
    let _ = child.kill();
    let _ = child.wait();
    assert!(seen, "a process with CLAUDE_CONFIG_DIR set to it");
    assert!(!other, "a folder whose path starts the same isn't it");
}

/// A folder's item goes to the Keychain on a line of `security -i` (about 4 KB), never a command line: what doesn't fit
/// on it is left for the folder's next start. The servers used last (their sign-ins expiring last, as Claude Code
/// renews one as it uses it) go first.
#[test]
fn a_folders_item_takes_the_servers_used_last_that_fit_and_the_rest_wait() {
    let home = temp_dir("signins-mcp-partial");
    let store = SignIns::open(&home);
    store.set_claude_dir(home.join("dot-claude"));
    let items = keychain(&store);
    let a = store.save(signin(Provider::Claude, Kind::ClaudeHome, "a@example.com")).unwrap();
    let b = store.save(signin(Provider::Claude, Kind::ClaudeHome, "b@example.com")).unwrap();
    let (item_a, item_b) = (item_of(&store, &a), item_of(&store, &b));
    let big = |name: &str, expires: i64| serde_json::json!({"serverName": name, "accessToken": "t".repeat(1500), "refreshToken": "r", "expiresAt": expires});
    let signed_in =
        serde_json::json!({"mcpOAuth": {"old|1": big("old", 100), "newest|2": big("newest", 300), "middle|3": big("middle", 200)}});
    items.lock().unwrap().insert(item_a, signed_in.to_string());
    items.lock().unwrap().insert(item_b.clone(), serde_json::json!({"claudeAiOauth": {"accessToken": "b-account"}}).to_string());

    store.task_environment(&b, &[]).unwrap();
    let written = items.lock().unwrap()[&item_b].clone();
    assert!(zerod::mcp_servers::fits_keychain(&item_b.0, &item_b.1, &written), "it fits a line of security -i");
    let b_now: serde_json::Value = serde_json::from_str(&written).unwrap();
    let names: std::collections::BTreeSet<&str> = b_now["mcpOAuth"].as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(names, ["middle|3", "newest|2"].into(), "the two used last; the oldest waits");
    assert_eq!(b_now["claudeAiOauth"]["accessToken"], "b-account");
}

/// Turns were counted from when Zero started counting them; those before are in the tasks' transcripts (their CLIs'
/// own words, each line with when zerod heard it). Counted from there once, under each task's CLI (which account each
/// ran as wasn't kept): finished turns only, and only those before the first one counted, so none counts twice.
#[test]
fn turns_from_before_counting_began_are_counted_from_the_transcripts_once() {
    let home = temp_dir("signins-earlier-turns");
    let task = |kind: &str, id: &str, provider: &str, lines: &[serde_json::Value]| {
        let dir = home.join(kind).join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("meta.json"), serde_json::json!({"id": id, "provider": provider, "cwd": "/"}).to_string()).unwrap();
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(dir.join("transcript.jsonl"), text).unwrap();
    };
    let hour = 3_600_000i64;
    let at = |h: i64| 1_000 * hour + h * hour + 5;
    let done = |h: i64| serde_json::json!({"at": at(h), "in": {"type": "result", "subtype": "success", "is_error": false}});
    task(
        "archive",
        "a1",
        "claude",
        &[
            serde_json::json!({"at": at(0), "out": {"type": "user"}}),
            done(0),
            done(0),
            serde_json::json!({"at": at(1), "in": {"type": "result", "subtype": "error_during_execution", "is_error": true}}),
            done(30),
        ],
    );
    task(
        "sessions",
        "s1",
        "codex",
        &[
            serde_json::json!({"at": at(2), "in": {"method": "turn/completed", "params": {"turn": {"status": "completed"}}}}),
            serde_json::json!({"at": at(2), "in": {"method": "turn/completed", "params": {"turn": {"status": "interrupted"}}}}),
        ],
    );
    task(
        "sessions",
        "s2",
        "opencode",
        &[
            serde_json::json!({"at": at(3), "in": {"jsonrpc": "2.0", "id": 4, "result": {"stopReason": "end_turn"}}}),
            serde_json::json!({"at": at(3), "in": {"jsonrpc": "2.0", "id": 5, "result": {"stopReason": "cancelled"}}}),
        ],
    );
    let store = SignIns::open(&home);
    store.record_turn("acct", at(20) / 1000);

    store.count_earlier_turns(&[home.join("sessions"), home.join("archive")]);
    let activity = store.activity();
    assert_eq!(activity["claude"], [(1_000, 2)].into(), "the finished ones, before counting began; the one after was counted live");
    assert_eq!(activity["codex"], [(1_002, 1)].into());
    assert_eq!(activity["opencode"], [(1_003, 1)].into());
    assert_eq!(activity["acct"], [(1_020, 1)].into(), "what was counted stays as it was");

    store.count_earlier_turns(&[home.join("sessions"), home.join("archive")]);
    assert_eq!(SignIns::open(&home).activity()["claude"], [(1_000, 2)].into(), "once: kept, and not counted again");
}

/// A standalone build's sign-ins (`make standalone-test`).
#[cfg(feature = "standalone")]
mod standalone {
    use super::*;
    use std::path::{Path, PathBuf};

    /// Started from an agent's shell, the standalone has CLAUDE_CONFIG_DIR (or CODEX_HOME) set to that agent's account
    /// folder in ~/.zero: it never shares it with its own accounts, whose CLIs would write through the links into Zero's
    /// folder. It shares the user's own (~/.claude, ~/.codex) instead. Run in a process of its own, with that HOME and
    /// those variables (setting them here would race the other tests).
    #[test]
    fn a_zero_folder_is_never_what_its_accounts_share() {
        let links_under = |folder: &Path, root: &Path| {
            std::fs::read_dir(folder)
                .unwrap()
                .flatten()
                .filter_map(|e| std::fs::read_link(e.path()).ok())
                .filter(|l| l.starts_with(root))
                .count()
        };
        if let Some(home) = std::env::var_os("ZERO_TEST_HOME").map(PathBuf::from) {
            let store = SignIns::open(&home.join("standalone"));
            for cli in [Provider::Claude, Provider::Codex] {
                let folder = store.folder(cli, "acct").unwrap();
                assert_eq!(links_under(&folder, &home.join(".zero")), 0, "{cli:?}: nothing links into Zero's folder");
                assert!(links_under(&folder, &home) > 0, "{cli:?}: the user's own folder is shared");
            }
            return;
        }
        let home = temp_dir("signins-served-shared");
        for dir in [".zero/zerod/claude-homes/x", ".zero/zerod/codex-homes/x", ".claude", ".codex"] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
            std::fs::write(home.join(dir).join("settings.json"), "{}").unwrap();
            // What a Codex home shares: what Codex loads.
            std::fs::write(home.join(dir).join("config.toml"), "").unwrap();
        }
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["signins::standalone::a_zero_folder_is_never_what_its_accounts_share", "--exact", "--nocapture"])
            .env("ZERO_TEST_HOME", &home)
            .env("HOME", &home)
            .env("CLAUDE_CONFIG_DIR", home.join(".zero/zerod/claude-homes/x"))
            .env("CODEX_HOME", home.join(".zero/zerod/codex-homes/x"))
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&child.stdout).to_string() + &String::from_utf8_lossy(&child.stderr);
        assert!(child.status.success() && said.contains("1 passed"), "{said}");
    }

    /// A standalone build (or a zerod off macOS) keeps a sign-in's value in a file of its home, the user's alone.
    #[test]
    fn a_standalone_keeps_sign_in_values_in_its_own_file() {
        use std::os::unix::fs::PermissionsExt;
        let home = temp_dir("signins-served-values");
        let store = SignIns::open(&home);
        assert!(store.values_in_file());
        let token = store.save(signin(Provider::Claude, Kind::Token, "a@example.com")).unwrap();
        store.keep_value(&token.id, Some("value-for-the-test")).unwrap();
        let file = home.join(VALUES);
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        let expected = [("CLAUDE_CODE_OAUTH_TOKEN".to_string(), "value-for-the-test".to_string())];
        assert_eq!(SignIns::open(&home).environment(&token).unwrap(), expected, "kept across restarts");
        assert!(store.keep_value("x", None).is_ok());
        store.delete(&token.id).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("value-for-the-test"), "gone with its sign-in");
    }
}

/// An id names the account's folders (`<cli>-homes/<id>`), which delete removes: one that could name a folder elsewhere
/// (a path, `..`, a separator) is refused, from any caller, and nothing outside is touched.
#[test]
fn an_id_that_could_name_another_folder_is_refused() {
    let home = temp_dir("signins-id-refused");
    let outside = home.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let store = SignIns::open(&home.join("zerod"));
    for id in [outside.to_string_lossy().as_ref(), "../outside", "..", "a/b", "a\\b", ".", "x y", &"a".repeat(65)] {
        let given = SignIn { id: id.into(), ..signin(Provider::Codex, Kind::CodexHome, "a@example.com") };
        assert!(store.save(given).is_err(), "{id:?}");
    }
    assert!(store.list().is_empty());
    assert!(outside.exists(), "nothing outside touched");
    let fine = store.save(SignIn { id: "csyrm5".into(), ..signin(Provider::Codex, Kind::CodexHome, "b@example.com") }).unwrap();
    assert_eq!(fine.id, "csyrm5", "Zero's own ids still kept");
}

/// Signing an account in is the user's: an agent's `zero` (any peer on the local socket that isn't Zero.app) is
/// refused every sign-in op that makes, changes or removes one, `claude setup-token`'s and its code's too. Were one
/// let through, it would reach a stand-in or stop before starting a CLI, never the provider.
#[tokio::test]
async fn an_agent_on_the_socket_signs_no_account_in() {
    crate::common::stand_ins();
    let home = temp_dir("signins-app-only");
    let mut zerod = crate::tunnel::zerod_in(&home);
    zerod.peers = Arc::new(|_| false);
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(zerod, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    let signin = serde_json::json!({"id": "", "cli": "claude", "kind": "apiKey", "label": "Key", "value": "sk-test"});
    for (op, signin) in [
        ("claudeToken", serde_json::Value::Null),
        ("signInCode", serde_json::json!({"id": "abc123", "code": "123456"})),
        ("codexSignIn", serde_json::json!({"device": true})),
        ("codexSignInCallback", serde_json::json!({"url": "http://localhost:1455/auth/callback?code=x"})),
        ("claudeSignIn", serde_json::json!("abc123")),
        ("saveSignIn", signin),
        ("deleteSignIn", serde_json::json!("abc123")),
    ] {
        let answer = crate::tunnel::call(&socket, serde_json::json!({"op": op, "signin": signin})).await;
        assert!(answer.as_ref().is_err_and(|e| e.contains("only Zero.app")), "{op}: {answer:?}");
    }
    assert!(!home.join("sign-ins").exists(), "no `claude setup-token` was started");
}

/// Whether a provider's CLI is on this machine, as zerod would find it to start a task: a file that may be run, named
/// as the CLI, in a folder of the PATH the user's login shell gives. What the page offers to start goes by this, not
/// by whether a list of models happens to be kept.
#[test]
fn a_cli_is_found_where_it_may_be_run_on_the_path() {
    use std::os::unix::fs::PermissionsExt;
    let home = temp_dir("signins-found");
    let (first, second) = (home.join("a"), home.join("b"));
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let path = format!("{}:{}:/nowhere/at/all", first.display(), second.display());
    assert!(!zerod::adapter::found_on(&path, "codex"), "none there");
    std::fs::write(second.join("codex"), "#!/bin/sh\n").unwrap();
    assert!(!zerod::adapter::found_on(&path, "codex"), "a file that can't be run is no CLI");
    std::fs::set_permissions(second.join("codex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(zerod::adapter::found_on(&path, "codex"), "in a later folder of the path");
    std::fs::create_dir_all(first.join("claude")).unwrap();
    assert!(!zerod::adapter::found_on(&path, "claude"), "a folder of that name is no CLI");
    assert!(!zerod::adapter::found_on("", "codex") && !zerod::adapter::found_on(&path, ""));
    // And the signIns answer says it of each provider.
    let found = zerod::server::clis_found();
    for cli in ["claude", "codex", "opencode"] {
        assert!(found[cli].is_boolean(), "{found}");
    }
}

/// "Open in": a task's folder opens in Finder, the terminal app and the editors installed on this machine, Xcode only
/// for a folder it opens; and only an app that was offered is ever run, by its bundle id, with no shell between.
#[cfg(target_os = "macos")]
#[test]
fn a_folder_opens_in_the_apps_found_here_and_no_other() {
    let home = temp_dir("open-in");
    let (apps, folder) = (home.join("Applications"), home.join("a project"));
    for app in ["Zed.app", "Xcode.app", "Something Else.app"] {
        std::fs::create_dir_all(apps.join(app)).unwrap();
    }
    std::fs::create_dir_all(&folder).unwrap();
    let apps = [apps];
    let ids = |folder: &std::path::Path| -> Vec<String> {
        zerod::open_in::targets(folder, &apps).iter().map(|t| t["id"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(ids(&folder), ["finder", "dev.zed.Zed", "terminal"], "Xcode opens nothing here");
    let path = folder.to_str().unwrap();
    // Shown in Finder, not opened: a folder that is an app bundle (a task can make its own one) would be launched.
    assert_eq!(zerod::open_in::command(&folder, "finder", &apps).unwrap(), ["/usr/bin/open", "-R", path]);
    assert!(zerod::open_in::command(std::path::Path::new("."), "finder", &apps).is_err(), "a folder by no whole path");
    assert_eq!(zerod::open_in::command(&folder, "dev.zed.Zed", &apps).unwrap(), ["/usr/bin/open", "-b", "dev.zed.Zed", path]);
    assert_eq!(zerod::open_in::command(&folder, "terminal", &apps).unwrap(), ["/usr/bin/open", "-a", "Terminal", path]);
    for other in ["com.microsoft.VSCode", "com.apple.dt.Xcode", "-a", "/bin/sh", ""] {
        assert!(zerod::open_in::command(&folder, other, &apps).is_err(), "{other:?} was never offered");
    }
    std::fs::write(folder.join("Package.swift"), "").unwrap();
    assert_eq!(ids(&folder), ["finder", "dev.zed.Zed", "com.apple.dt.Xcode", "terminal"]);
    let package = folder.join("Package.swift");
    assert_eq!(
        zerod::open_in::command(&folder, "com.apple.dt.Xcode", &apps).unwrap(),
        ["/usr/bin/open", "-b", "com.apple.dt.Xcode", package.to_str().unwrap()]
    );
    assert!(zerod::open_in::command(&home.join("gone"), "finder", &apps).is_err(), "a folder that isn't there");
}

/// "Copy branch name" copies the branch the task's folder is on now, not the one it began on.
#[tokio::test]
async fn a_tasks_branch_is_the_one_its_folder_is_on_now() {
    let home = temp_dir("branch-now");
    let repo = home.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git").args(args).current_dir(&repo).output().unwrap().status.success(), "{args:?}")
    };
    git(&["init", "-q", "-b", "main"]);
    let runtime: zerod::daemon::Runtime = Arc::new(|_, _, _| Ok(zerod::session::Transport::new(tokio::io::empty(), tokio::io::sink())));
    let daemon = zerod::daemon::Daemon::open(&home.join("zerod"), runtime).unwrap();
    let options = |cwd: &std::path::Path| zerod::daemon::Options { cwd: Some(cwd.to_str().unwrap().into()), ..Default::default() };
    let id = daemon.start(Provider::Claude, "go", options(&repo)).unwrap();
    assert_eq!(daemon.branch_now(&id).unwrap().as_deref(), Some("main"));
    git(&["checkout", "-q", "-b", "fix/the-thing"]);
    assert_eq!(daemon.branch_now(&id).unwrap().as_deref(), Some("fix/the-thing"), "where it is now");
    let outside = daemon.start(Provider::Claude, "go", options(&home)).unwrap();
    assert_eq!(daemon.branch_now(&outside).unwrap(), None, "no repository, no branch");
    assert!(daemon.branch_now("no-such-task").is_err());
}
