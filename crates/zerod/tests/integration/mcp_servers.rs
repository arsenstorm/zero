//! MCP servers set up once in Zero and given to every task's CLI as it starts: each for every workspace, or only the
//! workspaces it's put in; a secret from the Keychain, the server's own command, or Zero's file.

use crate::common::temp_dir;
use zerod::mcp_servers::*;

fn server(name: &str, workspaces: &[&str]) -> McpServer {
    McpServer {
        id: String::new(),
        name: name.into(),
        command: Some("cve-mcp".into()),
        args: vec!["--stdio".into()],
        url: None,
        env: vec![],
        headers: vec![],
        workspaces: workspaces.iter().map(|w| w.to_string()).collect(),
        enabled: true,
        lazy: false,
    }
}

#[test]
fn servers_are_kept_and_each_workspace_gets_its_own_and_everyones() {
    let home = temp_dir("mcp-servers");
    let servers = McpServers::open(&home);
    let everywhere = servers.save(server("Docs", &[])).unwrap();
    let cve = servers.save(server("CVE lookup", &["cybersecurity"])).unwrap();
    assert_eq!((everywhere.id.as_str(), cve.id.as_str()), ("docs", "cve-lookup"));
    let mut off = server("Off", &[]);
    off.enabled = false;
    servers.save(off).unwrap();
    let names = |ws: &str| servers.for_workspace(ws).into_iter().map(|s| s.name).collect::<Vec<_>>();
    assert_eq!(names("cybersecurity"), ["Docs", "CVE lookup"]);
    assert_eq!(names("zero"), ["Docs"], "a workspace's server isn't anyone else's; one turned off is no one's");
    assert_eq!(
        servers.save(McpServer { command: None, url: None, ..server("Nothing", &[]) }).unwrap_err(),
        "A server runs a command or is at a URL"
    );
    assert_eq!(servers.save(server("  ", &[])).unwrap_err(), "A server needs a name");
    servers.delete("docs").unwrap();
    assert_eq!(
        McpServers::open(&home).list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        ["cve-lookup", "off"],
        "kept across restarts"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(home.join("mcp-servers.json")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "values may be secrets: only the user reads the file");
    }
}

#[test]
fn a_secret_comes_from_where_it_is_kept() {
    let servers = McpServers::open(&temp_dir("mcp-secrets"));
    let mut cve = server("CVE lookup", &[]);
    cve.env = vec![
        Value { name: "API_KEY".into(), value: None, from: Source::Keychain },
        Value { name: "REGION".into(), value: Some("eu".into()), from: Source::File },
        Value { name: "TOKEN".into(), value: None, from: Source::Command },
    ];
    let saved = servers.save(cve).unwrap();
    // The Keychain's item for it, read when a session starts; the file's value as kept; the command's, nothing here.
    let resolved = saved.resolve(&|service, account| (service == KEYCHAIN && account == "cve-lookup.API_KEY").then(|| "k-123".to_string()));
    assert_eq!(resolved.env, [("API_KEY".to_string(), "k-123".to_string()), ("REGION".into(), "eu".into())]);
    let missing = saved.resolve(&|_, _| None);
    assert_eq!(missing.env, [("REGION".to_string(), "eu".to_string())], "a Keychain value not there yet: left out, not an empty string");
    // A Keychain value is never written to the file.
    let mut leaky = saved.clone();
    leaky.env[0].value = Some("typed".into());
    let kept = servers.save(leaky).unwrap();
    assert_eq!(kept.env[0].value, None);
}

fn resolved() -> Vec<Resolved> {
    vec![
        Resolved {
            id: "cve-lookup".into(),
            name: "CVE lookup".into(),
            command: Some("cve-mcp".into()),
            args: vec!["--stdio".into()],
            url: None,
            env: vec![("API_KEY".into(), "k-123".into())],
            headers: vec![],
        },
        Resolved {
            id: "docs".into(),
            name: "Docs".into(),
            command: None,
            args: vec![],
            url: Some("https://docs.example/mcp".into()),
            env: vec![],
            headers: vec![("Authorization".into(), "Bearer t".into())],
        },
    ]
}

/// A stand-in Claude Code: the transport zerod gets, and the CLI's side, to read what zerod says and answer it.
fn cli() -> (
    zerod::session::Transport,
    tokio::io::Lines<tokio::io::BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
    tokio::io::WriteHalf<tokio::io::DuplexStream>,
) {
    use tokio::io::AsyncBufReadExt;
    let (zero_side, cli_side) = tokio::io::duplex(1 << 16);
    let (zero_read, zero_write) = tokio::io::split(zero_side);
    let (cli_read, cli_write) = tokio::io::split(cli_side);
    (zerod::session::Transport::new(zero_read, zero_write), tokio::io::BufReader::new(cli_read).lines(), cli_write)
}

/// Claude Code hands its environment to every command it runs, and `ps` shows its arguments: a server's values go
/// over stdin alone (`mcp_set_servers`), and its first message only once it has them, so turn one has their tools.
#[tokio::test(start_paused = true)]
async fn claude_is_given_the_values_over_stdin_and_its_first_message_only_once_it_has_them() {
    use serde_json::{Value, json};
    use tokio::io::AsyncWriteExt;
    use zerod::model::{Conversation, Provider};
    let mut conversation = Conversation::new("s1", Provider::Claude, "/work/project");
    conversation.mcp = resolved();
    let argv = zerod::claude::command(&conversation, false, None, None, false).join(" ");
    assert!(!argv.contains("k-123") && !argv.contains("Bearer t") && !argv.contains("ZERO_MCP_"), "nothing of them on the command line");
    let session = zerod::session::Session::new(conversation.clone(), None, tokio::sync::broadcast::channel(64).0).unwrap();
    session.prepare(&conversation);

    for resume in [false, true] {
        let (transport, mut lines, mut answer) = cli();
        let starting = {
            let session = session.clone();
            tokio::spawn(async move {
                if resume {
                    session.resume(transport).await
                } else {
                    let message = zerod::session::Message { text: "hi", ..Default::default() };
                    session.start(transport, message, Default::default()).await
                }
            })
        };
        let set: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(set["request"]["subtype"], "mcp_set_servers", "first of all");
        assert_eq!(set["request"]["servers"]["cve-lookup"]["env"]["API_KEY"], "k-123", "the value itself");
        assert_eq!(set["request"]["servers"]["docs"]["headers"]["Authorization"], "Bearer t");
        let early = tokio::time::timeout(std::time::Duration::from_secs(30), lines.next_line()).await;
        assert!(early.is_err(), "nothing more until it's answered");
        let answered =
            json!({"type": "control_response", "response": {"subtype": "success", "request_id": set["request_id"], "response": {}}});
        answer.write_all(format!("{answered}\n").as_bytes()).await.unwrap();
        starting.await.unwrap().unwrap();
        if !resume {
            let user: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(user["type"], "user", "then its first message");
        }
        session.stop();
    }
}

/// The CLI's sign-in to a server (mcp_auth.rs) runs no agent: it alone still takes the values from its environment.
#[test]
fn a_sign_in_is_given_them_in_its_own_environment() {
    let (config, env) = zerod::claude::mcp_config(&resolved()).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&config).unwrap();
    assert_eq!(parsed["mcpServers"]["cve-lookup"]["env"]["API_KEY"], "${ZERO_MCP_CVE_LOOKUP_API_KEY}", "a reference, not the secret");
    assert_eq!(parsed["mcpServers"]["docs"]["headers"]["Authorization"], "${ZERO_MCP_DOCS_AUTHORIZATION}");
    assert!(!config.contains("k-123") && !config.contains("Bearer t"), "no value on the command line");
    assert_eq!(
        env,
        [("ZERO_MCP_CVE_LOOKUP_API_KEY".to_string(), "k-123".to_string()), ("ZERO_MCP_DOCS_AUTHORIZATION".into(), "Bearer t".into())]
    );
    assert!(zerod::claude::mcp_config(&[]).is_none());
}

#[test]
fn codex_and_opencode_are_given_them_with_their_thread() {
    let codex = zerod::codex::mcp_config(&resolved());
    assert_eq!(codex["mcp_servers.cve-lookup"]["command"], "cve-mcp");
    assert_eq!(codex["mcp_servers.cve-lookup"]["env"]["API_KEY"], "k-123", "over stdin, not the command line");
    assert_eq!(codex["mcp_servers.docs"]["url"], "https://docs.example/mcp");
    assert_eq!(codex["mcp_servers.docs"]["http_headers"]["Authorization"], "Bearer t");
    let acp = zerod::acp::mcp_servers(&resolved());
    assert_eq!(
        acp[0],
        serde_json::json!({"name": "cve-lookup", "command": "cve-mcp", "args": ["--stdio"], "env": [{"name": "API_KEY", "value": "k-123"}]})
    );
    assert_eq!(
        acp[1],
        serde_json::json!({"type": "http", "name": "docs", "url": "https://docs.example/mcp", "headers": [{"name": "Authorization", "value": "Bearer t"}]})
    );
}

#[test]
fn a_server_that_starts_when_first_used_is_given_as_zerods_stand_in_for_it() {
    let lazy = McpServer { lazy: true, ..server("Icons", &[]) }.resolve(&|_, _| None);
    assert_eq!(lazy.command.as_deref(), std::env::current_exe().ok().as_deref().and_then(|p| p.to_str()));
    assert_eq!(lazy.args, ["mcp", "lazy", "cve-mcp", "--stdio"]);
    // A remote one has nothing to start.
    let remote =
        McpServer { lazy: true, command: None, args: vec![], url: Some("https://mcp.example/mcp".into()), ..server("Remote", &[]) };
    assert_eq!(remote.resolve(&|_, _| None).url.as_deref(), Some("https://mcp.example/mcp"));
    // Kept as set, and read as off from a file written before there was the setting.
    let old: McpServer = serde_json::from_str(r#"{"id": "a", "name": "A", "command": "x"}"#).unwrap();
    assert!(!old.lazy);
    assert_eq!(serde_json::to_value(McpServer { lazy: true, ..server("Icons", &[]) }).unwrap()["lazy"], true);
}

#[test]
fn what_a_cli_is_told_of_a_servers_values_is_kept_without_them() {
    use serde_json::json;
    let codex = json!({"id": 3, "method": "thread/start", "params": {"cwd": "/p", "config": zerod::codex::mcp_config(&resolved())}});
    let kept = redacted(&codex).expect("a thread's servers carry values");
    assert_eq!(kept["params"]["config"]["mcp_servers.cve-lookup"]["env"]["API_KEY"], HIDDEN);
    assert_eq!(kept["params"]["config"]["mcp_servers.docs"]["http_headers"]["Authorization"], HIDDEN);
    assert_eq!(kept["params"]["config"]["mcp_servers.docs"]["url"], "https://docs.example/mcp", "only the values");
    assert_eq!(kept["id"], 3);
    let acp =
        json!({"id": 1, "method": "session/resume", "params": {"sessionId": "s", "mcpServers": zerod::acp::mcp_servers(&resolved())}});
    let kept = redacted(&acp).unwrap();
    assert_eq!(kept["params"]["mcpServers"][0]["env"][0], json!({"name": "API_KEY", "value": HIDDEN}));
    assert_eq!(kept["params"]["mcpServers"][1]["headers"][0], json!({"name": "Authorization", "value": HIDDEN}));
    let claude = json!({"type": "control_request", "request_id": "r", "request": {"subtype": "mcp_set_servers", "servers":
        {"docs": {"type": "http", "url": "https://docs.example/mcp", "headers": {"Authorization": "Bearer t"}}}}});
    assert_eq!(redacted(&claude).unwrap()["request"]["servers"]["docs"]["headers"]["Authorization"], HIDDEN);
    // Claude's status of its servers says a remote one's headers back.
    let status = json!({"type": "control_response", "response": {"subtype": "success", "request_id": "z1", "response": {"mcpServers": [
        {"name": "docs", "status": "connected", "config": {"type": "http", "url": "https://docs.example/mcp", "headers": {"Authorization": "Bearer t"}}}]}}});
    assert_eq!(redacted(&status).unwrap()["response"]["response"]["mcpServers"][0]["config"]["headers"]["Authorization"], HIDDEN);
    for plain in [
        json!({"id": 4, "method": "turn/start", "params": {"input": [{"type": "text", "text": "env: API_KEY=k-123"}]}}),
        json!({"id": 5, "method": "thread/start", "params": {"cwd": "/p"}}),
        json!({"type": "user", "message": {"role": "user", "content": "hi"}}),
    ] {
        assert!(redacted(&plain).is_none(), "nothing to take out of {plain}");
    }
}

#[test]
fn a_server_changed_is_no_longer_taken_for_one_that_needs_signing_in_by_any_claude_home() {
    // Claude Code skips an HTTP server it found wanting a sign-in in the last 15 minutes, by its name alone: the
    // flag for the server as it was mustn't hide it as it is now. The homes share the user's file through a link.
    let home = temp_dir("mcp-needs-auth");
    let shared = home.join("dot-claude");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("mcp-needs-auth-cache.json"), r#"{"paper": {"timestamp": 1}, "amie": {"timestamp": 2}}"#).unwrap();
    let homes = home.join("claude-homes");
    for (name, own) in [("a", false), ("b", false), ("c", true)] {
        std::fs::create_dir_all(homes.join(name)).unwrap();
        let file = homes.join(name).join("mcp-needs-auth-cache.json");
        if own {
            std::fs::write(&file, r#"{"paper": {"timestamp": 3}}"#).unwrap();
        } else {
            std::os::unix::fs::symlink(shared.join("mcp-needs-auth-cache.json"), &file).unwrap();
        }
    }
    std::fs::create_dir_all(homes.join("d")).unwrap();
    clear_needs_auth(&homes, "paper");
    let read = |path: std::path::PathBuf| -> serde_json::Value { serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap() };
    assert_eq!(read(shared.join("mcp-needs-auth-cache.json")), serde_json::json!({"amie": {"timestamp": 2}}), "the rest kept");
    assert_eq!(read(homes.join("c").join("mcp-needs-auth-cache.json")), serde_json::json!({}));
    assert!(
        std::fs::symlink_metadata(homes.join("a").join("mcp-needs-auth-cache.json")).unwrap().file_type().is_symlink(),
        "still the user's"
    );
    assert!(!homes.join("d").join("mcp-needs-auth-cache.json").exists(), "none made where there was none");
}

#[test]
fn a_tasks_own_remote_server_is_zeros_to_sign_in_to_only_when_its_plain_http_under_its_own_name() {
    let listed = |name: &str, scope: &str, config: serde_json::Value| serde_json::json!({"name": name, "status": "needs-auth", "scope": scope, "config": config});
    let http = serde_json::json!({"type": "http", "url": "https://amie.example/mcp"});
    let user = adoptable(&listed("amie", "user", http.clone()), "work").expect("the user's own");
    assert_eq!((user.name.as_str(), user.url.as_deref(), user.workspaces.len()), ("amie", Some("https://amie.example/mcp"), 0));
    assert_eq!(
        adoptable(&listed("linear-server", "local", http.clone()), "work").unwrap().workspaces,
        ["work"],
        "a project's: its workspace's alone"
    );
    let url = "https://amie.example/mcp";
    for (name, scope, config) in [
        ("amie", "user", serde_json::json!({"type": "sse", "url": url})),
        ("amie", "user", serde_json::json!({"type": "http", "url": url, "headers": {"Authorization": "Bearer x"}})),
        ("amie", "user", serde_json::json!({"type": "http", "url": url, "headersHelper": "get-token"})),
        ("amie", "user", serde_json::json!({"type": "http", "url": url, "oauth": {"clientId": "c"}})),
        ("amie", "user", serde_json::json!({"type": "stdio", "command": "amie"})),
        ("amie", "dynamic", http.clone()),
        ("amie", "claudeai", http.clone()),
        ("Amie", "user", http.clone()),
        ("my_server", "user", http.clone()),
    ] {
        assert!(adoptable(&listed(name, scope, config.clone()), "work").is_none(), "{name} {scope} {config}");
    }
}

#[tokio::test]
async fn zeros_list_says_which_remote_servers_it_holds_a_sign_in_for_never_the_token() {
    let home = temp_dir("mcp-servers-signed-in");
    let tokens = serde_json::json!({"mcp": {"docs": {"resource": "https://docs.example/mcp", "access": "tok-41"},
                                            "amie": {"resource": "https://amie.example/mcp"}}});
    std::fs::write(home.join("secrets.json"), tokens.to_string()).unwrap();
    std::fs::write(home.join("mcp-asks.json"), r#"{"linear": {"at": 0, "not_now": true}}"#).unwrap();
    let quiet: zerod::daemon::Runtime =
        std::sync::Arc::new(|_, _, _| Ok(zerod::session::Transport::new(tokio::io::empty(), tokio::io::sink())));
    let daemon = zerod::daemon::Daemon::open(&home, quiet).unwrap();
    let integrations = zerod::integrations::Integrations::open(&home, std::sync::Arc::new(zerod::integrations::Commands::default()));
    zerod::server::mcp_sign_ins(&daemon, &integrations);
    let remote = |name: &str, url: &str| McpServer { command: None, args: vec![], url: Some(url.into()), ..server(name, &[]) };
    for saved in [
        remote("Docs", "https://docs.example/mcp"),
        remote("Amie", "https://amie.example/mcp"),
        remote("Linear", "https://linear.example/mcp"),
        remote("Open", "https://open.example/mcp"),
        McpServer {
            headers: vec![Value { name: "Authorization".into(), value: Some("Bearer own".into()), from: Source::File }],
            ..remote("Own", "https://own.example/mcp")
        },
        server("Local", &[]),
    ] {
        daemon.mcp_servers.save(saved).unwrap();
    }
    let listed = daemon.mcp_listed();
    let state = |id: &str| {
        let s = listed.iter().find(|s| s["id"] == id).unwrap();
        (s.get("signedIn").cloned(), s.get("waiting").cloned(), s.get("notNow").cloned())
    };
    let (yes, no) = (Some(serde_json::json!(true)), Some(serde_json::json!(false)));
    assert_eq!(state("docs"), (yes.clone(), no.clone(), no.clone()), "Zero holds its token");
    assert_eq!(state("amie"), (no.clone(), yes.clone(), no.clone()), "Zero waits for the user's sign-in");
    assert_eq!(state("linear"), (no.clone(), yes.clone(), yes.clone()), "asked, and the user said Not now");
    assert_eq!(state("open"), (no.clone(), no.clone(), no.clone()), "nothing known: maybe no sign-in at all");
    assert_eq!(state("own"), (None, None, None), "its own Authorization: not Zero's to sign in to");
    assert_eq!(state("local"), (None, None, None), "a command, no URL");
    let text = serde_json::Value::Array(listed).to_string();
    assert!(!text.contains("tok-41"), "Zero's sign-in stays Zero's: {text}");
}

/// A task parked between turns starts its CLI again for the user's next message, and Claude answers its MCP servers
/// only once it has connected them all: seconds, or far longer where a server's host doesn't resolve. The message is
/// the user's at once, shown as sent, one item however it goes on; one that never reaches the model says so.
#[tokio::test(start_paused = true)]
async fn the_users_message_shows_before_a_resumed_claude_has_its_mcp_servers() {
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    use zerod::model::{ItemKind, Provider};
    let home = temp_dir("mcp-servers-resume-echo");
    let user = home.join("user");
    let clis: Arc<Mutex<Vec<tokio::io::DuplexStream>>> = Arc::default();
    let runtime: zerod::daemon::Runtime = {
        let clis = clis.clone();
        Arc::new(move |_, _, _| {
            let (zero_side, cli_side) = tokio::io::duplex(1 << 16);
            clis.lock().unwrap().push(cli_side);
            let (read, write) = tokio::io::split(zero_side);
            Ok(zerod::session::Transport::new(read, write))
        })
    };
    let daemon = zerod::daemon::Daemon::open(&home.join("zerod"), runtime).unwrap();
    daemon.place(&user);
    daemon.mcp_servers.save(server("Docs", &[])).unwrap();
    let cwd = home.to_str().unwrap();
    let file = zerod::handoff::claude_folder(&user, cwd).join("t1.jsonl");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let line = serde_json::json!({"type": "user", "uuid": "u1", "message": {"role": "user", "content": "hi"}});
    std::fs::write(&file, format!("{line}\n")).unwrap();
    let id = daemon.adopt(Provider::Claude, "t1", cwd, zerod::daemon::Options::default()).unwrap();
    let session = daemon.session(&id).unwrap();
    let mine = |sent: &str| -> Vec<zerod::model::Item> {
        let items = session.snapshot().items;
        items.into_iter().filter(|i| matches!(&i.kind, ItemKind::User { sent: Some(s), .. } if s == sent)).collect()
    };
    let send = |sent: &'static str| {
        let (daemon, id) = (daemon.clone(), id.clone());
        tokio::spawn(async move {
            let message = zerod::session::Message { text: "and now?", sent: Some(sent), ..Default::default() };
            daemon.send(&id, message, Default::default()).await
        })
    };

    let sending = send("web-1");
    let mut cli = None;
    for _ in 0..100 {
        cli = clis.lock().unwrap().pop();
        if cli.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let (read, mut write) = tokio::io::split(cli.expect("the CLI started again"));
    let mut lines = tokio::io::BufReader::new(read).lines();
    let set: serde_json::Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(set["request"]["subtype"], "mcp_set_servers");
    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
    assert_eq!(mine("web-1").len(), 1, "the user's message is there while Claude connects its servers");
    assert!(!sending.is_finished());
    assert_eq!(session.summary().status, zerod::model::Status::Starting, "and its agent said to be getting ready");

    let answered = serde_json::json!({"type": "control_response", "response": {"subtype": "success", "request_id": set["request_id"], "response": {}}});
    write.write_all(format!("{answered}\n").as_bytes()).await.unwrap();
    sending.await.unwrap().unwrap();
    let user: serde_json::Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(user["type"], "user", "then it goes to Claude");
    let sent = mine("web-1");
    assert_eq!(sent.len(), 1, "one item for it: {:?}", session.snapshot().items);
    assert!(matches!(&sent[0].kind, ItemKind::User { delivery: Some(d), .. } if d.written > 0 && d.lost.is_none()), "{sent:?}");
    let users = |items: Vec<zerod::model::Item>| -> Vec<(String, String, Option<String>)> {
        let user = |i: zerod::model::Item| match i.kind {
            ItemKind::User { text, sent, .. } => Some((i.id, text, sent)),
            _ => None,
        };
        items.into_iter().filter_map(user).collect()
    };
    let again = zerod::daemon::Daemon::open(&home.join("zerod"), Arc::new(|_, _, _| Err(std::io::ErrorKind::Other.into()))).unwrap();
    assert_eq!(users(again.get(&id).unwrap().items), users(session.snapshot().items), "read back as it was live");

    // Its CLI gone before taking it: the message the user saw is marked as never reaching the model.
    drop((lines, write));
    session.stop();
    for _ in 0..100 {
        if !session.is_attached() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let failing = send("web-2");
    for _ in 0..100 {
        if let Some(cli) = clis.lock().unwrap().pop() {
            drop(cli);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(failing.await.unwrap().is_err(), "the send fails");
    assert_eq!(session.summary().status, zerod::model::Status::Offline, "not getting ready any more");
    let lost = mine("web-2");
    assert_eq!(lost.len(), 1);
    assert!(matches!(&lost[0].kind, ItemKind::User { delivery: Some(d), .. } if d.lost.is_some()), "{lost:?}");
}
