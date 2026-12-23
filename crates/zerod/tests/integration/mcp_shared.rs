//! MCP servers' sign-ins across linked machines: a machine whose linked machine is signed in to a server gets that
//! sign-in and never asks the user for it (Zero's own as copies, integrations' `mcp/`; Claude Code's own in its
//! folders' items, signins.rs `take_mcp`), an ask made before the sign-in came is taken back, and a server set up on
//! a linked machine that no machine signed in to is held there, not asked for on every machine.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use zerod::mcp_auth::Runner;
use zerod::model::{Change, Provider};
use zerod::signins::{Kind, SignIn};

use crate::federation::{Mac, mac, mac_with, pair, plug};

/// Until `check` holds, for up to ten seconds.
async fn until(what: &str, check: impl Fn() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("never: {what}")
}

/// Zero's sign-ins run on `mac` as they do in zerod (`mcp_auth::start`), Zero signing in to every remote server with a
/// stand-in that gives its link and never ends: how many ran, and whether one was stopped.
fn signing_in(mac: &Mac) -> (Arc<AtomicUsize>, Arc<AtomicBool>) {
    let _ = mac.zerod.daemon.integrations.set(mac.zerod.integrations.clone());
    let (runs, stopped) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
    let (ran, stop) = (runs.clone(), stopped.clone());
    struct Stopped(Arc<AtomicBool>);
    impl Drop for Stopped {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst)
        }
    }
    let run: Runner = Arc::new(move |job, page| {
        ran.fetch_add(1, Ordering::SeqCst);
        let _ = page.send(format!("https://{}.example/authorize", job.server));
        let stopped = Stopped(stop.clone());
        Box::pin(async move {
            let _stopped = stopped;
            std::future::pending::<()>().await;
            Ok(())
        })
    });
    mac.zerod.daemon.mcp_auth.zero_signs_in(Arc::new(|_: &str| true), run);
    zerod::mcp_auth::start(mac.zerod.daemon.clone(), mac.zerod.inbox.clone());
    (runs, stopped)
}

fn remote(name: &str, url: &str, workspaces: &[&str]) -> zerod::mcp_servers::McpServer {
    serde_json::from_value(json!({"name": name, "url": url, "workspaces": workspaces})).unwrap()
}

/// `mac`'s asks to sign in to `server`, by their state.
fn sign_in_asks(mac: &Mac, server: &str) -> Vec<String> {
    let title = format!("Sign in to {server}?");
    let asks = mac.zerod.inbox.asks().into_iter().filter(|a| a.title == title);
    asks.map(|a| serde_json::to_value(a.state).unwrap().as_str().unwrap_or_default().to_string()).collect()
}

fn wants(mac: &Mac, task: &str, server: &str) {
    mac.change(task, Change::McpSignIn { server: server.into(), connector: false })
}

/// Zero's own sign-in held on A: B, which asked for it before the link (a new machine's first tasks), takes the ask
/// back and stops its sign-in once A's copy comes, and asks nothing after.
#[tokio::test]
async fn a_server_signed_in_on_a_linked_machine_is_never_asked_for_and_an_ask_made_before_goes() {
    let url = "https://docs.example/mcp";
    let held = json!({"mcp": {"docs": {"resource": url, "token_endpoint": "https://auth.example/token", "client_id": "c1",
                                       "access": "docs-access", "refresh": "docs-refresh", "expires": 9_999_999_999i64}}})
    .to_string();
    let a = mac_with("mcp-shared-held-a", |home| std::fs::write(home.join("secrets.json"), &held).unwrap()).await;
    a.zerod.daemon.mcp_servers.save(remote("docs", url, &[])).unwrap();
    let b = mac("mcp-shared-held-b").await;
    let (runs, stopped) = signing_in(&b);
    b.zerod.daemon.mcp_servers.save(remote("docs", url, &[])).unwrap();
    let task = b.task().await;
    wants(&b, &task, "docs");
    until("B asks, linked to no machine yet", || sign_in_asks(&b, "docs").iter().any(|state| state == "waiting")).await;

    pair(&a, &b);
    let _link = plug(&a, &b);
    until("B has A's sign-in", || b.zerod.integrations.mcp_access("docs", url) == Some(Some("docs-access".into()))).await;
    until("B's ask is taken back", || sign_in_asks(&b, "docs").iter().all(|state| state != "waiting")).await;
    assert!(stopped.load(Ordering::SeqCst), "B's own sign-in stops");

    // Another task wanting it now is given A's sign-in: nothing asked.
    let again = b.task().await;
    wants(&b, &again, "docs");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(sign_in_asks(&b, "docs").len(), 1, "{:?}", sign_in_asks(&b, "docs"));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

/// A server set up on A for every workspace, signed in to on no machine: it reaches B with A's scope, and B's tasks
/// neither get it nor ask for it (it waits for a sign-in, Settings' Sign in), nor for one whose copy from A ran out
/// (A lost its sign-in, or is away); A, where it was set up, still asks, whatever copy of the CLI's own it has.
#[tokio::test]
async fn a_server_from_a_linked_machine_signed_in_to_nowhere_keeps_its_scope_and_asks_nothing_there() {
    let url = "https://trends.example/mcp";
    let a = mac("mcp-shared-nowhere-a").await;
    a.zerod.daemon.mcp_servers.save(remote("trends", url, &[])).unwrap();
    a.zerod.daemon.mcp_servers.save(remote("scoped", "https://scoped.example/mcp", &["personal"])).unwrap();
    a.zerod.daemon.mcp_servers.save(remote("stale", "https://stale.example/mcp", &[])).unwrap();
    let b = mac("mcp-shared-nowhere-b").await;
    let (b_runs, _) = signing_in(&b);
    let (a_runs, _) = signing_in(&a);
    pair(&a, &b);
    let _link = plug(&a, &b);
    let listed = |mac: &Mac, id: &str| mac.zerod.daemon.mcp_servers.list().into_iter().find(|s| s.id == id).map(|s| s.workspaces);
    until("B has both", || listed(&b, "trends").is_some() && listed(&b, "scoped").is_some()).await;
    assert_eq!(listed(&b, "trends"), Some(vec![]), "every workspace, as on A");
    assert_eq!(listed(&b, "scoped"), Some(vec!["personal".to_string()]), "A's scope");

    let task = b.task().await;
    wants(&b, &task, "trends");
    until("held on B", || b.zerod.integrations.mcp_access("trends", url) == Some(None)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(sign_in_asks(&b, "trends").is_empty(), "{:?}", sign_in_asks(&b, "trends"));
    assert_eq!(b_runs.load(Ordering::SeqCst), 0);

    let ran_out =
        json!({"mcp/stale": {"value": {"resource": "https://stale.example/mcp", "access": "old", "expires": 1}, "at": zerod::now_ms()}});
    until("B has the stale one", || listed(&b, "stale").is_some()).await;
    assert!(!b.zerod.integrations.take_tokens(&ran_out).is_empty());
    wants(&b, &task, "stale");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(sign_in_asks(&b, "stale").is_empty(), "{:?}", sign_in_asks(&b, "stale"));
    assert_eq!(b_runs.load(Ordering::SeqCst), 0);

    // A linked Mac's Claude Code copy of a server Zero keeps never stands in for Zero's sign-in.
    let far = zerod::now_ms() + 3_600_000;
    a.zerod.daemon.signins.take_shared("holder-key", &json!({"mcp": {"trends|zz": {"accessToken": "cli", "expiresAt": far}}}));
    let theirs = a.task().await;
    wants(&a, &theirs, "trends");
    until("A, where it was set up, asks", || !sign_in_asks(&a, "trends").is_empty()).await;
    assert_eq!(a_runs.load(Ordering::SeqCst), 1);
}

type Values = Arc<Mutex<HashMap<String, String>>>;

/// A Mac whose Keychain is in memory, by service and account, no Claude Code running in any folder.
async fn keychained(name: &str) -> (Mac, Values) {
    let mac = mac(name).await;
    let values: Values = Arc::default();
    let (read, write) = (values.clone(), values.clone());
    let signins = &mac.zerod.daemon.signins;
    signins.set_secrets(Arc::new(move |service, account| read.lock().unwrap().get(&format!("{service}|{account}")).cloned()));
    signins.set_store(Arc::new(move |service, account, value| {
        let mut values = write.lock().unwrap();
        match value {
            Some(value) => values.insert(format!("{service}|{account}"), value.into()),
            None => values.remove(&format!("{service}|{account}")),
        };
        Ok(())
    }));
    signins.set_in_use(Arc::new(|_: &std::path::Path| false));
    std::fs::create_dir_all(mac.home.join("dot-claude")).unwrap();
    signins.set_claude_dir(mac.home.join("dot-claude"));
    (mac, values)
}

/// A Claude folder's Keychain item on `mac`, as Claude Code names it.
fn item_name(mac: &Mac, id: &str) -> String {
    let folder = mac.zerod.daemon.signins.folder(Provider::Claude, id).unwrap();
    format!("{}|{}", zerod::signins::claude_keychain(Some(&folder)), zerod::signins::claude_user())
}

fn item(values: &Values, name: &str) -> Value {
    serde_json::from_str(&values.lock().unwrap()[name]).unwrap()
}

/// A linked Mac's Claude Code signed in to a server: a folder here whose Claude Code reads its Keychain item (every
/// folder of a Mac's own) gets that sign-in as its task starts, and each renewal the holder gives, never over a
/// sign-in of the folder's own; no task here asks for it.
#[tokio::test]
async fn a_linked_macs_claude_mcp_sign_in_reaches_a_keychain_folder_at_its_tasks_start_and_its_renewals_follow() {
    let (a, values) = keychained("mcp-shared-claude").await;
    let signins = &a.zerod.daemon.signins;
    let signin = SignIn {
        id: String::new(),
        cli: Provider::Claude,
        kind: Kind::ClaudeHome,
        label: "me@example.com".into(),
        plan: None,
        variable: None,
        pending: false,
        at_limit: None,
    };
    let signin = signins.save(signin).unwrap();
    let name = item_name(&a, &signin.id);
    let own = json!({"accessToken": "own-access", "refreshToken": "own-refresh", "expiresAt": 1});
    let kept = json!({"claudeAiOauth": {"accessToken": "account"}, "mcpOAuth": {"tracker|11": own}});
    values.lock().unwrap().insert(name.clone(), kept.to_string());
    let later = zerod::now() * 1000 + 3_600_000;
    let given = |access: &str, ends: i64| json!({"mcp": {"docs|aa": {"accessToken": access, "expiresAt": ends}, "tracker|11": {"accessToken": "theirs", "expiresAt": ends}}});
    signins.take_shared("holder-key", &given("docs-access", later));
    assert!(signins.mcp_from_linked("docs") && !signins.mcp_from_linked("other"));
    let mut ran_out = given("docs-access", later);
    ran_out["mcp"]["gone|bb"] = json!({"accessToken": "gone-access", "expiresAt": 1});
    signins.take_shared("other-key", &ran_out);
    assert!(!signins.mcp_from_linked("gone"), "a copy that ran out is no sign-in");

    signins.task_environment(&signin, &[]).unwrap();
    let mcp = &item(&values, &name)["mcpOAuth"];
    assert_eq!(mcp["docs|aa"]["accessToken"], "docs-access", "{mcp}");
    assert!(mcp["docs|aa"]["refreshToken"].is_null());
    assert_eq!(mcp["tracker|11"], own, "the folder's own sign-in is never written over");
    assert_eq!(item(&values, &name)["claudeAiOauth"]["accessToken"], "account");

    // The holder's Claude Code renewed it: the next task's start has the new one.
    signins.take_shared("holder-key", &given("docs-access-2", later + 60_000));
    signins.task_environment(&signin, &[]).unwrap();
    assert_eq!(item(&values, &name)["mcpOAuth"]["docs|aa"]["accessToken"], "docs-access-2");
    // Never kept as Zero's own, to be given on as if this machine held it.
    let zeros = values.lock().unwrap().keys().any(|k| k.contains("mcp:docs"));
    assert!(!zeros, "a copy kept as Zero's");
}
