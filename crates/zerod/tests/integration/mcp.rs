//! `zerod mcp`: Zero's MCP server on stdio, for any agent, giving it the scratchpads as tools. Each call goes to the
//! running zerod; here, straight to a store.

use crate::common::temp_dir;
use serde_json::{Value, json};
use std::sync::Arc;
use zerod::mcp::respond;
use zerod::pads::{Pads, call};

async fn ask(pads: &Pads, message: Value) -> Option<Value> {
    respond(&message, |tool, args| {
        let result = call(pads, &tool, &args, &|w: &str| w.to_string());
        async move { result }
    })
    .await
}

#[tokio::test]
async fn it_introduces_itself_and_lists_the_scratchpad_tools() {
    let pads = Pads::open(&temp_dir("mcp-hello"));
    let hello = ask(
        &pads,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}}}),
    )
    .await
    .unwrap();
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18", "the client's version, answered in kind");
    assert_eq!(hello["result"]["serverInfo"]["name"], "zero");
    assert!(hello["result"]["instructions"].as_str().unwrap().contains("zero://pad/"));
    assert_eq!(ask(&pads, json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).await, None, "notifications get no answer");
    let tools = ask(&pads, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await.unwrap();
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names[..11],
        [
            "scratchpad_list",
            "scratchpad_read",
            "scratchpad_create",
            "scratchpad_write",
            "scratchpad_append",
            "scratchpad_edit",
            "scratchpad_find",
            "scratchpad_rename",
            "scratchpad_move",
            "scratchpad_delete",
            "scratchpad_folder"
        ]
    );
    assert!(
        names[11..].iter().all(|n| n.starts_with("browser_") || n.starts_with("desktop_") || n.starts_with("zero_"))
            && names.contains(&"browser_computer"),
        "then Zero for Chrome's, the desktop's and Zero's own: {names:?}"
    );
    let takes_workspace = |at: usize| tools["result"]["tools"][at]["inputSchema"]["properties"]["workspace"].is_object();
    assert!(takes_workspace(0) && takes_workspace(2), "list and create name a workspace");
    let mv = &tools["result"]["tools"][8];
    assert!(mv["inputSchema"]["properties"]["workspace"].is_object() && mv["inputSchema"]["required"] == json!(["pad"]), "{mv}");
    let unknown = ask(&pads, json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list"})).await.unwrap();
    assert_eq!(unknown["error"]["code"], -32601);
}

#[tokio::test]
async fn an_agent_writes_a_pad_and_reads_one_section_by_its_link() {
    let pads = Pads::open(&temp_dir("mcp-calls"));
    let tool = |id: u64, name: &str, arguments: Value| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": arguments}});
    let created = ask(
        &pads,
        tool(
            1,
            "scratchpad_create",
            json!({"title": "Plan", "folder": "Work", "content": "# Plan\n\n## Steps\n\n1. Ship\n\n## Later\n\nMore."}),
        ),
    )
    .await
    .unwrap();
    let pad: Value = serde_json::from_str(created["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let link = format!("{}#steps", pad["link"].as_str().unwrap());
    let read = ask(&pads, tool(2, "scratchpad_read", json!({"pad": link}))).await.unwrap();
    let text = read["result"]["content"][0]["text"].as_str().unwrap();
    // The text itself as Markdown, under one line saying what it is and how to write back.
    assert!(
        text.starts_with(&format!(
            "<!-- Plan · Work · id {} · revision {} · sections: plan, steps, later -->\n",
            pad["id"].as_str().unwrap(),
            pad["revision"].as_str().unwrap()
        )),
        "{text}"
    );
    assert!(text.ends_with("\n## Steps\n\n1. Ship\n"), "{text}");
    let stale = ask(
        &pads,
        tool(3, "scratchpad_edit", json!({"pad": pad["id"], "section": "later", "content": "Less.", "revision": "000000000000"})),
    )
    .await
    .unwrap();
    assert_eq!(stale["result"]["isError"], true);
    assert!(stale["result"]["content"][0]["text"].as_str().unwrap().contains("read it again"));
}

#[tokio::test]
async fn an_agent_asks_runs_and_notes_through_zeros_tools() {
    let list = respond(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}), |_, _| async { Ok(json!({})) }).await.unwrap();
    let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(["zero_ask", "zero_run", "zero_note"].iter().all(|n| names.contains(n)), "{names:?}");
    // A run on another linked machine (`zero run --on`), as the command takes it.
    let run = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "zero_run").unwrap();
    assert!(run["inputSchema"]["properties"]["on"].is_object(), "{run}");
    // Each goes to zerod as it is; an ask or a run comes back with the ending that waits on it.
    let heard = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let call = |name: &str, arguments: Value| {
        let heard = heard.clone();
        let message = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": arguments}});
        async move {
            respond(&message, |tool, args| {
                heard.lock().unwrap().push((tool, args));
                async { Ok(json!({"id": "a1"})) }
            })
            .await
            .unwrap()
        }
    };
    let asked = call("zero_ask", json!({"question": "Which?", "options": ["A", "B"]})).await;
    assert!(asked["result"]["content"][0]["text"].as_str().unwrap().contains("[zero: asked a1]"), "{asked}");
    assert_eq!(heard.lock().unwrap()[0], ("zero_ask".to_string(), json!({"question": "Which?", "options": ["A", "B"]})));
    let noted = call("zero_note", json!({"text": "Blocked on CI", "state": "blocked"})).await;
    assert!(!noted["result"]["content"][0]["text"].as_str().unwrap().contains("asked"), "a note waits on nothing");
    // An MCP server proposed waits on the user as an ask does; the list comes back as zerod gave it.
    let proposed = call("zero_mcp", json!({"name": "paper", "command": "paper", "why": "designs"})).await;
    assert!(proposed["result"]["content"][0]["text"].as_str().unwrap().contains("[zero: asked a1]"), "{proposed}");
    let listed = call("zero_mcp_list", json!({})).await;
    assert!(listed["result"]["content"][0]["text"].as_str().unwrap().contains("\"id\": \"a1\""), "{listed}");
    assert!(names.contains(&"zero_mcp") && names.contains(&"zero_mcp_list"));
    // Archiving (`zero archive`): zerod's rows as it gave them, a line each.
    let archived = call("zero_archive", json!({"tasks": ["a1"]})).await;
    assert!(archived["result"]["content"][0]["text"].as_str().unwrap().contains("\"id\": \"a1\""), "{archived}");
}

/// zerod down and the socket not the app's own: the call fails at once, and no zerod is started as this server's
/// child (it would inherit its caller's process tree, Chrome's quarantine with it: every file its agents made blocked).
#[tokio::test]
async fn a_server_whose_zerod_is_down_doesnt_start_one_itself() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let dir = temp_dir("mcp-down");
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
        .args(["mcp", "--home", &dir.join("zerod").to_string_lossy(), "--socket", &dir.join("none.sock").to_string_lossy()])
        .env("HOME", &dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "scratchpad_list", "arguments": {}}});
    child.stdin.as_mut().unwrap().write_all(format!("{call}\n").as_bytes()).await.unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let line =
        tokio::time::timeout(std::time::Duration::from_secs(2), lines.next_line()).await.expect("an answer at once").unwrap().unwrap();
    let answer: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    assert!(!dir.join(".zero").exists(), "a zerod was started in the server's home");
}

#[tokio::test]
async fn agents_without_a_shell_read_slack_and_linear_through_zeros_tools() {
    let list = respond(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}), |_, _| async { Ok(json!({})) }).await.unwrap();
    let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"zero_slack") && names.contains(&"zero_linear"), "{names:?}");
    let message = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "zero_slack", "arguments": {"method": "users.info", "params": {"user": "U1"}}}});
    let heard = std::sync::Arc::new(std::sync::Mutex::new(None));
    let seen = heard.clone();
    let answer = respond(&message, |tool, args| {
        *seen.lock().unwrap() = Some((tool, args));
        async { Ok(json!({"ok": true, "user": {"name": "ada"}})) }
    })
    .await
    .unwrap();
    assert_eq!(heard.lock().unwrap().clone().unwrap().0, "zero_slack");
    let text = answer["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(serde_json::from_str::<Value>(text).unwrap()["user"]["name"], "ada", "Slack's answer as JSON");
    let refused = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "zero_linear", "arguments": {"query": "mutation { x }"}}});
    let answer = respond(&refused, |_, _| async { Err("Asked the user (ask abc123)".to_string()) }).await.unwrap();
    assert_eq!(answer["result"]["isError"], true);
}

/// zerod's hint on an ask (Inbox::unsaid) reaches the agent under the ending it's told to use.
#[tokio::test]
async fn an_asks_hint_comes_back_with_it() {
    let hint = "You wrote the user nothing this turn: put your answer in your final message, above [zero: asked a1].";
    let message =
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "zero_ask", "arguments": {"question": "Which?"}}});
    let asked = respond(&message, |_, _| async move { Ok(json!({"id": "a1", "hint": hint})) }).await.unwrap();
    let text = asked["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("Asked as a1.") && text.ends_with(hint), "{text}");
}

fn pad_tool(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
}

#[tokio::test]
async fn an_agents_pad_made_at_the_top_is_made_and_told_the_folders_to_move_it_to() {
    let pads = Pads::open(&temp_dir("mcp-top"));
    for folder in ["Acme/Plans", "Acme/Reviews/2026", "Garden"] {
        pads.make_folder(folder).unwrap();
    }
    let made = ask(&pads, pad_tool(1, "scratchpad_create", json!({"title": "Loose", "content": "# Loose"}))).await.unwrap();
    assert_eq!(made["result"]["isError"], false, "{made}");
    let pad: Value = serde_json::from_str(made["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(pad["folder"], "", "made where it was asked for");
    assert!(pad.get("hint").is_none(), "the pad alone in the first block: {pad}");
    let hint = made["result"]["content"][1]["text"].as_str().unwrap();
    assert!(hint.contains("Acme, Acme/Plans, Acme/Reviews, Garden"), "the top two levels: {hint}");
    assert!(!hint.contains("2026"), "not the third: {hint}");
    assert!(hint.contains("scratchpad_move") && hint.contains("Tasks/<issue>"), "{hint}");
    let filed = ask(&pads, pad_tool(2, "scratchpad_create", json!({"title": "Filed", "folder": "Acme/Plans"}))).await.unwrap();
    assert_eq!(filed["result"]["content"].as_array().unwrap().len(), 1, "a filed pad gets no hint: {filed}");
}

#[tokio::test]
async fn an_agents_new_top_folder_close_to_one_there_is_refused_with_its_name() {
    let pads = Pads::open(&temp_dir("mcp-close"));
    for folder in ["Northwind Traders", "Delegate", "Plans", "Security", "Verify", "Work", "Zero"] {
        pads.make_folder(folder).unwrap();
    }
    let loose = pads.create("Loose", "", "").unwrap();
    let refused = [
        ("scratchpad_folder", json!({"folder": "NT"}), "Northwind Traders"),
        ("scratchpad_folder", json!({"folder": "N.T."}), "Northwind Traders"),
        ("scratchpad_create", json!({"title": "A", "folder": "northwind traders/Plans"}), "Northwind Traders"),
        ("scratchpad_create", json!({"title": "A", "folder": "Traders, Northwind"}), "Northwind Traders"),
        ("scratchpad_create", json!({"title": "A", "folder": "Northwind Traders Notes"}), "Northwind Traders"),
        ("scratchpad_folder", json!({"folder": "Delegation 2026-10-27"}), "Delegate"),
        ("scratchpad_move", json!({"pad": loose.id, "folder": "zero"}), "Zero"),
        ("scratchpad_move", json!({"pad": loose.id, "folder": "Work 2026-12-16/Batch"}), "Work"),
    ];
    for (n, (tool, args, existing)) in refused.into_iter().enumerate() {
        let answer = ask(&pads, pad_tool(n as u64, tool, args.clone())).await.unwrap();
        assert_eq!(answer["result"]["isError"], true, "{tool} {args}: {answer}");
        assert_eq!(answer["result"]["content"][0]["text"], format!("{existing} exists: use it, or a folder inside it"), "{args}");
    }
    let folders = pads.folders();
    assert!(!folders.iter().any(|f| f.starts_with("NT") || f.contains("2026")), "nothing made: {folders:?}");
    let allowed = [
        ("scratchpad_folder", json!({"folder": "Northwind Traders/Reviews"})),
        ("scratchpad_folder", json!({"folder": "Garden"})),
        ("scratchpad_folder", json!({"folder": "Workshop"})),
        ("scratchpad_folder", json!({"folder": "Planning"})),
        ("scratchpad_create", json!({"title": "Notes", "folder": "Tasks/ENG-1"})),
        ("scratchpad_move", json!({"pad": loose.id, "folder": "Zero"})),
    ];
    for (n, (tool, args)) in allowed.into_iter().enumerate() {
        let answer = ask(&pads, pad_tool(100 + n as u64, tool, args.clone())).await.unwrap();
        assert_eq!(answer["result"]["isError"], false, "{tool} {args}: {answer}");
    }
    // The user's own, from Zero's pages, aren't agents': their folder is theirs to name.
    call(&pads, "folder", &json!({"folder": "NT"}), &|w: &str| w.to_string()).unwrap();
    assert!(pads.folders().contains(&"NT".to_string()));
}

#[tokio::test]
async fn the_scratchpad_tools_say_how_to_file_a_pad() {
    let pads = Pads::open(&temp_dir("mcp-filing"));
    let hello = ask(&pads, json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})).await.unwrap();
    let instructions = hello["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("never at the top") && instructions.contains("Tasks/<issue>"), "{instructions}");
    let tools = ask(&pads, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await.unwrap();
    let create = &tools["result"]["tools"][2];
    assert!(create["description"].as_str().unwrap().contains("subject"), "{create}");
    assert!(tools["result"]["tools"][10]["inputSchema"]["properties"]["remove"].is_object(), "the folder tool removes an empty one");
    let all = tools.to_string();
    assert!(!all.contains("Work/2026"), "no folder per date in the examples");
}

/// A stand-in zerod whose first connection reads its request and closes unanswered, as a restart's exec cuts one off,
/// and whose next ones answer. Gives its socket and how many requests it read.
async fn cut_once(name: &str) -> (std::path::PathBuf, Arc<std::sync::atomic::AtomicUsize>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let socket = temp_dir(name).join("zerod.sock");
    let mut listener = zerod::ipc::Listener::bind(&socket).await.unwrap();
    let read = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = read.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else { return };
            let (reader, mut writer) = tokio::io::split(stream);
            let mut lines = BufReader::new(reader).lines();
            let Ok(Some(_)) = lines.next_line().await else { continue };
            if counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                let _ = writer.write_all(b"{\"id\":1,\"ok\":true,\"result\":{\"pads\":[]}}\n").await;
            }
        }
    });
    (socket, read)
}

async fn call_through(socket: &std::path::Path, tool: &str) -> Value {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let dir = socket.parent().unwrap();
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
        .args(["mcp", "--home", &dir.join("zerod").to_string_lossy(), "--socket", &socket.to_string_lossy()])
        .env("HOME", dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let call =
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": {"id": "a1", "content": "x"}}});
    child.stdin.as_mut().unwrap().write_all(format!("{call}\n").as_bytes()).await.unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let line = tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line()).await.expect("an answer").unwrap().unwrap();
    serde_json::from_str(&line).unwrap()
}

/// A call zerod's restart cut off: one that changes nothing is asked again of the new build, and answered.
#[tokio::test]
async fn a_read_cut_off_by_a_restart_is_asked_again() {
    let (socket, read) = cut_once("mcp-cut-read").await;
    let answer = call_through(&socket, "scratchpad_list").await;
    assert_ne!(answer["result"]["isError"], true, "{answer}");
    assert_eq!(read.load(std::sync::atomic::Ordering::SeqCst), 2, "asked again once");
}

/// One that may change something isn't asked again: it may have been done. The agent is told to look first.
#[tokio::test]
async fn a_write_cut_off_by_a_restart_is_never_asked_twice() {
    let (socket, read) = cut_once("mcp-cut-write").await;
    let answer = call_through(&socket, "scratchpad_write").await;
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    assert!(answer.to_string().contains("may have been done"), "{answer}");
    assert_eq!(read.load(std::sync::atomic::Ordering::SeqCst), 1, "asked once");
}
