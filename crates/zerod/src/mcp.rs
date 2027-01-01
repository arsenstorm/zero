//! Zero's MCP server (`zerod mcp`, which `zero mcp` runs): JSON-RPC on stdio giving any agent Zero's scratchpads, the
//! browser and asks to the user as tools. It holds nothing itself; each call goes to the running zerod (started if it
//! isn't), which owns them.

use std::future::Future;
use std::path::Path;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const INSTRUCTIONS: &str = "Chrome, through Zero for Chrome: the browser_ tools act in the task's own tabs, which browser_tabs lists \
(call it first; createIfEmpty opens one). With more than one browser connected, browser_list names them and which this task uses; \
browser_select, or browser_tabs' browser, picks another. Read a page with browser_read (its elements' refs) or a screenshot (browser_computer), act with \
browser_computer, browser_form and browser_navigate, and close the tabs you opened when you're done. \
The Mac's other apps, through Zero.app: desktop_apps lists them (call it first), desktop_read gives a window's elements' refs \
and desktop_screenshot a picture, desktop_click, desktop_type, desktop_key, desktop_scroll and desktop_drag act in the background, \
desktop_record films a window. The user allows each app for the task on a card the first time. \
Zero's scratchpads: Markdown notes the user keeps in Zero, in folders, shared with every agent. File each pad where the \
user will look for it: in the folder of its subject (a workspace or project, as Acme), then by its kind inside it \
(Acme/Plans, Acme/Decisions, Acme/Reviews); never at the top, never a folder per date or batch (a date goes in the title), \
and never a new top folder beside one for the same subject: scratchpad_list shows the folders there are. A task's own \
working notes go in Tasks/<issue>. \
A pad's link is zero://pad/<id>; zero://pad/<id>#<section> is one heading's part (its anchor as GitHub makes them). When the \
user gives you such a link, read it with scratchpad_read. Read before you change a pad, and pass the revision you read to \
scratchpad_write or scratchpad_edit, so changes made since aren't lost; scratchpad_append needs none. Give the user links \
to what you wrote, as Markdown: [Title › Section](zero://pad/<id>#section). \
In a Zero task, anything you need from the user goes through zero_ask (a question, a choice), zero_run (a command they run on their \
Mac, its output coming back to you), zero_note (where the task stands), zero_mcp (an MCP server for the user to approve, live once they do), zero_done (the task done, confirmed in two steps) or zero_blocked (it can't go on at all, as \
confirmed), when \
the `zero` command can't reach Zero (a sandbox). zero_slack and zero_linear read Slack and Linear through the user's \
connections in Zero, no tokens needed.";

/// Zero's own: what a task asks of the user, as `zero ask`, `zero run` and `zero note` do, for agents whose commands
/// can't reach Zero's socket.
fn zero_tools() -> Vec<Value> {
    let string = |about: &str| json!({"type": "string", "description": about});
    vec![
        json!({"name": "zero_ask", "description": "Asks the user, in Zero's inbox: a question, or a choice with options. End your turn with [zero: asked <id>]; the answer comes to you as a message. A worker's goes to its lead instead, as its message: the result says so.",
               "inputSchema": {"type": "object", "required": ["question"], "properties": {
                   "question": string("The question, one line."),
                   "options": {"type": "array", "items": {"type": "string"}, "description": "The choices, if it's one of a few, the one you recommend first. \"Label|what it leads to\" says, in a line, what picking it does."},
                   "body": string("What the user needs to answer it: context, a recommendation."),
                   "why": string("Why you recommend the first option, in a line."),
                   "context": string("What more the user may want to read before deciding, folded under Details."),
                   "images": {"type": "array", "items": {"type": "string"}, "description": "Up to 4 images the decision is about (before and after, option A and B), shown open on the card: full paths, each \"path|caption\" to name it."},
                   "code": string("A command or snippet the question is about, shown as code."),
                   "about": string("The heading of yours it's about, as \"#bench-plan\" (GitHub's anchor); left out, your words just before it."),
                   "block": {"type": "boolean", "description": "You can't go on without the answer: Zero holds your other events until it's answered."}}}}),
        json!({"name": "zero_run", "description": "Asks the user to run a command on their Mac (their credentials, their access); its output comes back to you as a message. End your turn with [zero: asked <id>]. A worker's goes to its lead instead, as its message: the result says so. Zero may run it at once with no card, by the user's rule or when Zero's reviewer judges it safe for the task: its outcome then starts \"Zero ran your command\" and says by what. Only one plain command can (letters, digits, spaces, quotes, _ - . / : , @ % + = alone; no leading NAME=; a leading cd <absolute folder> && is read as the folder; plain commands joined by && only when the user's rules allow each), never a shell, interpreter or launcher (sh, python, env, sudo…) nor git told to run a program (-c, -C, config, rebase…); a build tool (make, npm, cargo, docker…) only by the user's rule. The reviewer judges only commands in the task's own folder, git only in the repository the task started in, for a task on Claude Code; a run without a card has git's hooks off, so a rule's git commit skips the user's hooks. The reviewer reads the command alone, never why.",
               "inputSchema": {"type": "object", "required": ["command", "why"], "properties": {
                   "command": string("The command."), "why": string("What you need its output for."), "cwd": string("Where to run it; left out, the task's folder."),
                   "card": {"type": "boolean", "description": "Ask the user on a card even where their rule or Zero's reviewer would run it without one: for a command whose git a run without a card can't use."},
                   "expect": string("How long it may go without output, as 45m or 2h, for a quiet command that takes long; left out, Zero stops it after 30 minutes with no output (SIGINT, then SIGTERM, then SIGKILL). A run still printing is never stopped."),
                   "on": string("Another linked machine to run it on, by its name (zero tasks shows each task's machine); left out, the task's own. The card shows there and is answered from any device.")}}}),
        json!({"name": "zero_mcp", "description": "Proposes an MCP server for the user to approve in Zero: a new one, or a change of the one there of that name (zero_mcp_list shows them). Once approved, Zero keeps it for the workspaces it names (by default: a new one for this task's, a changed one for its own) and gives it to their running tasks at once (Codex at its next turn); the answer names its tools. End your turn with [zero: asked <id>].",
               "inputSchema": {"type": "object", "required": ["name", "why"], "properties": {
                   "name": string("Its name, as its tools will be named after (mcp__<name>__<tool> in Claude Code); an existing server's name or id changes that one."),
                   "command": string("A local server: the program that runs it."), "args": {"type": "array", "items": {"type": "string"}, "description": "The program's arguments."},
                   "url": string("A remote server: where it is (instead of command)."),
                   "lazy": {"type": "boolean", "description": "A local server started when first used rather than with every task."},
                   "env": {"type": "array", "items": {"type": "string"}, "description": "The names of environment variables it needs; the user sets their values in Zero."},
                   "headers": {"type": "array", "items": {"type": "string"}, "description": "The names of HTTP headers a remote one needs; the user sets their values in Zero."},
                   "workspaces": string("Which workspaces' tasks get it: \"all\", or workspace ids or names, comma-separated. Default: a new server is for your task's workspace, a changed one keeps its own."),
                   "why": string("What it's for, so the user knows what they're adding.")}}}),
        json!({"name": "zero_mcp_list", "description": "Lists the MCP servers set up in Zero (without their values), to propose a change of one with zero_mcp.",
               "inputSchema": {"type": "object", "properties": {}}}),
        json!({"name": "zero_issue", "description": "Sets the row of one of the issues you lead, which the user reads coming back: who has it now, and what it needs. Set it whenever the issue's state changes. Zero shows the rows as one live board at the top of your conversation, with each issue's states over time: don't repost them as a table; say only what changed and what you decided.",
               "inputSchema": {"type": "object", "required": ["ticket", "state"], "properties": {
                   "ticket": string("The issue's ticket."), "state": string("you (on the user: a decision, access), over (done on your side, the user's step to take: a review, a merge), working, waiting (on someone else), parked or done."),
                   "text": string("On the user: what you need from them. Waiting: on whom. Parked: why. Else where it stands."),
                   "needs": string("What it needs from the user, in your words (\"check the bench tabs\"). Left out, it keeps what it was; empty takes it back."),
                   "pr": string("Its pull request, a link. Left out, kept; empty takes it back."),
                   "fields": {"type": "array", "items": {"type": "string"}, "description": "Columns of your own, each \"Name=value\" (\"Merge risk=Medium\"); \"Name=\" takes one back."}}}}),
        json!({"name": "zero_done", "description": "Marks the task done, in two steps: called with what's done, it's refused with what done means and a token; if it is so (the user said it's done, or it's finished end to end: merged, deployed and checked), call again with confirm: the token, within 5 minutes. Unsure: ask: true asks the user, and their answer decides: until they say Done, confirm is refused.",
               "inputSchema": {"type": "object", "required": ["text"], "properties": {
                   "text": string("What's done, one line."), "confirm": string("The token the first call gave."),
                   "ask": {"type": "boolean", "description": "Ask the user whether it's done instead; end your turn with [zero: asked <id>]."}}}}),
        json!({"name": "zero_blocked", "description": "Marks the task blocked (red), in two steps as zero_done: only when it can't go on at all until something outside you and the user changes (an outage, another team's access). Waiting on a review or CI is zero_note's waiting; what the user can give is zero_ask.",
               "inputSchema": {"type": "object", "required": ["text"], "properties": {
                   "text": string("What blocks it, one line."), "confirm": string("The token the first call gave.")}}}),
        json!({"name": "zero_archive", "description": "Archives tasks, a line each: archived or why not. No task: your own, once this turn ends. Your workers at once. Another task only once it is done (zero done marked it); any other state is the user's to archive, and is the reason.",
               "inputSchema": {"type": "object", "properties": {"tasks": {"type": "array", "items": {"type": "string"}, "description": "Their ids (yours by name too); left out, your own task."}}}}),
        json!({"name": "zero_slack", "description": "Calls Slack's Web API through the user's Slack connection in Zero (no token needed): read methods such as conversations.history, conversations.replies, conversations.info, search.messages, users.info. Slack's JSON comes back; page with its response_metadata.next_cursor as cursor. A write (chat.postMessage…) works only if the user lets agents post, and is asked first: approve it, then call again with approval: the ask's id.",
               "inputSchema": {"type": "object", "required": ["method"], "properties": {
                   "method": string("The Web API method, as conversations.history."),
                   "params": {"type": "object", "description": "Its arguments, as {\"channel\": \"C0123\", \"limit\": 20}."},
                   "workspace": string("The workspace's name, id or domain; left out, the first connected."),
                   "approval": string("For a write: the id of the ask the user approved it in.")}}}),
        json!({"name": "zero_linear", "description": "Sends a GraphQL query to Linear's API through the user's Linear connection in Zero (no key needed); Linear's JSON comes back. Keep queries small (first: 50) for Linear's complexity limit. A mutation works only if the user lets agents make changes, and is asked first: approve it, then call again with approval: the ask's id.",
               "inputSchema": {"type": "object", "required": ["query"], "properties": {
                   "query": string("The GraphQL document, as query($id: String!) { issue(id: $id) { title state { name } } }."),
                   "variables": {"type": "object", "description": "Its variables, as {\"id\": \"ENG-123\"}."},
                   "approval": string("For a mutation: the id of the ask the user approved it in.")}}}),
        json!({"name": "zero_note", "description": "Says where the task stands, on its row in Zero.",
               "inputSchema": {"type": "object", "required": ["text"], "properties": {
                   "text": string("Where it stands, one line."), "state": string("waiting (on someone else); left out, working. Done is zero_done's."), "needs": string("What it needs from the user, if anything.")}}}),
    ]
}

/// An argument: its name, what it is, whether it's needed.
type Arg = (&'static str, &'static str, bool);

/// Each tool: its name after scratchpad_, what it does, its arguments.
const TOOLS: &[(&str, &str, &[Arg])] = &[
    (
        "list",
        "Every scratchpad, the latest changed first, and the folders. Each pad has an id and a zero://pad/ link.",
        &[
            ("query", "Only pads whose title or text has this.", false),
            ("folder", "Only this folder's pads. Tasks' own pads (Tasks/<issue>) are listed only this way.", false),
            (
                "workspace",
                "The workspace whose pads to list, by its name or id; left out, your task's. The list says which there are.",
                false,
            ),
        ],
    ),
    (
        "read",
        "A pad's Markdown, or one section of it, with its revision and its sections' anchors.",
        &[
            ("pad", "Its id or zero://pad/ link; a link with #section reads that section.", true),
            ("section", "A section's anchor, to read that part alone.", false),
        ],
    ),
    (
        "create",
        "A new pad, filed in the folder of its subject (a workspace or project), by its kind inside it: Acme/Plans, \
         Acme/Decisions, Acme/Reviews. Never at the top, never in a folder per date or batch. Its title is a file name, so no \
         slashes.",
        &[
            ("title", "Its title; left out, the content's first heading's.", false),
            (
                "folder",
                "Its folder, like Acme/Plans: one there if it fits (scratchpad_list shows them); a task's own notes, \
                 Tasks/<issue>. Left out, the top, which is no place to keep it.",
                false,
            ),
            ("content", "Its Markdown.", false),
            ("workspace", "Its workspace, by its name or id; left out, your task's.", false),
        ],
    ),
    (
        "write",
        "Replaces a pad's whole text.",
        &[
            ("pad", "Its id or link.", true),
            ("content", "The new Markdown.", true),
            ("revision", "The revision you read; refused if it has changed since.", true),
        ],
    ),
    (
        "append",
        "Adds Markdown at the end of a pad, or of one of its sections.",
        &[
            ("pad", "Its id or link.", true),
            ("content", "The Markdown to add.", true),
            ("section", "The section's anchor, to add at its end.", false),
        ],
    ),
    (
        "edit",
        "Replaces one section (its heading to the next as high). Content without a heading goes under the section's own.",
        &[
            ("pad", "Its id or link.", true),
            ("section", "The section's anchor.", true),
            ("content", "The section's new Markdown.", true),
            ("revision", "The revision you read; refused if it has changed since.", true),
        ],
    ),
    ("find", "Lines with this text across every pad, with the pad, section and line.", &[("query", "The text, case aside.", true)]),
    ("rename", "Gives a pad a new title.", &[("pad", "Its id or link.", true), ("title", "The new title.", true)]),
    (
        "move",
        "Moves a pad to another folder, or to another of the user's workspaces (the pad is listed in its workspace's \
         scratchpads only); its link stays the same. Give a folder, a workspace or both.",
        &[
            ("pad", "Its id or link.", true),
            ("folder", "The folder; empty for the top; left out, it stays in its own.", false),
            ("workspace", "The workspace, by its name or id; left out, it stays in its own.", false),
        ],
    ),
    ("delete", "Moves a pad to the scratchpads' trash.", &[("pad", "Its id or link.", true)]),
    (
        "folder",
        "Makes a folder, or removes an empty one: one for a subject (a workspace or project), or for a kind of pad \
         inside one. A new top folder close to one there (the same words, their initials, a date added) is refused: use \
         that one.",
        &[
            ("folder", "Its path, like Acme/Decisions.", true),
            ("remove", "\"true\" removes the folder instead: only an empty one, no pad or file in it.", false),
        ],
    ),
];

/// The answer to one message, if it wants one. `call` runs a tool (a scratchpad's without scratchpad_) with its arguments.
pub async fn respond<F, Fut>(message: &Value, call: F) -> Option<Value>
where
    F: FnOnce(String, Value) -> Fut,
    Fut: Future<Output = Result<Value, String>>,
{
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "zero", "version": env!("CARGO_PKG_VERSION")},
            "instructions": INSTRUCTIONS,
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": TOOLS.iter().map(|(name, description, args)| json!({
            "name": format!("scratchpad_{name}"),
            "description": description,
            "inputSchema": {
                "type": "object",
                "properties": args.iter().map(|(arg, about, _)| (arg.to_string(), json!({"type": "string", "description": about}))).collect::<serde_json::Map<_, _>>(),
                "required": args.iter().filter(|(_, _, required)| *required).map(|(arg, _, _)| *arg).collect::<Vec<_>>(),
            },
        })).chain(crate::browser::tools()).chain(crate::desktop::tools()).chain(zero_tools()).collect::<Vec<_>>()}),
        // A browser tool's answer is already MCP content (text and screenshots), as the extension made it.
        "tools/call" if params["name"].as_str().is_some_and(|n| n.starts_with("browser_") || n.starts_with("desktop_")) => {
            match call(params["name"].as_str().unwrap_or_default().to_string(), params["arguments"].clone()).await {
                Ok(answer) => json!({"content": answer["content"], "isError": answer["isError"].as_bool().unwrap_or(false)}),
                Err(why) => json!({"content": [{"type": "text", "text": why}], "isError": true}),
            }
        }
        // Slack's and Linear's own JSON, as they answered; Zero's MCP servers as it keeps them.
        "tools/call" if matches!(params["name"].as_str(), Some("zero_slack" | "zero_linear" | "zero_mcp_list" | "zero_archive")) => {
            match call(params["name"].as_str().unwrap_or_default().to_string(), params["arguments"].clone()).await {
                Ok(answer) => {
                    json!({"content": [{"type": "text", "text": serde_json::to_string_pretty(&answer).unwrap_or_default()}], "isError": false})
                }
                Err(why) => json!({"content": [{"type": "text", "text": why}], "isError": true}),
            }
        }
        "tools/call" if params["name"].as_str().is_some_and(|n| n.starts_with("zero_")) => {
            let name = params["name"].as_str().unwrap_or_default().to_string();
            let note = name == "zero_note" || name == "zero_issue";
            match call(name, params["arguments"].clone()).await {
                Ok(_) if note => json!({"content": [{"type": "text", "text": "Noted."}], "isError": false}),
                Ok(made) if made["done"] == true => {
                    json!({"content": [{"type": "text", "text": "Marked done. End your turn with [zero: done]."}], "isError": false})
                }
                Ok(made) if made["passed"].is_string() => {
                    json!({"content": [{"type": "text", "text": made["passed"]}], "isError": false})
                }
                Ok(made) if made["blocked"] == true => {
                    json!({"content": [{"type": "text", "text": "Marked blocked. End your turn with [zero: blocked]."}], "isError": false})
                }
                Ok(made) => {
                    let id = made["id"].as_str().unwrap_or_default();
                    let mut text = format!("Asked as {id}. End your turn with [zero: asked {id}]; the answer comes to you as a message.");
                    if let Some(hint) = made["hint"].as_str() {
                        text = format!("{text} {hint}")
                    }
                    json!({"content": [{"type": "text", "text": text}], "isError": false})
                }
                Err(why) => json!({"content": [{"type": "text", "text": why}], "isError": true}),
            }
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let tool = name.strip_prefix("scratchpad_").unwrap_or(name).to_string();
            let read = tool == "read";
            // Marked as an agent's, so pads::call says where a pad belongs and refuses near-twin folders.
            let mut args = if params["arguments"].is_object() { params["arguments"].clone() } else { json!({}) };
            args["agent"] = json!(true);
            let (text, hint, failed) = match call(tool, args).await {
                Ok(pad) if read => (shown(&pad), None, false),
                Ok(mut result) => {
                    let hint = result.as_object_mut().and_then(|r| r.remove("hint"));
                    (serde_json::to_string_pretty(&result).unwrap_or_default(), hint, false)
                }
                Err(why) => (why, None, true),
            };
            // The hint after the pad, a block of its own, so the pad stays JSON and the hint isn't lost under its text.
            let content = std::iter::once(text).chain(hint.and_then(|h| h.as_str().map(String::from)));
            json!({"content": content.map(|text| json!({"type": "text", "text": text})).collect::<Vec<_>>(), "isError": failed})
        }
        other => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("No method {other}")}})),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// A read pad as Markdown, under one comment line with what an agent needs to write back.
fn shown(pad: &Value) -> String {
    let folder = pad["folder"].as_str().filter(|f| !f.is_empty()).map(|f| format!(" · {f}")).unwrap_or_default();
    let sections: Vec<&str> = pad["sections"].as_array().into_iter().flatten().filter_map(|s| s["slug"].as_str()).collect();
    format!(
        "<!-- {}{folder} · id {} · revision {} · sections: {} -->\n{}",
        pad["title"].as_str().unwrap_or_default(),
        pad["id"].as_str().unwrap_or_default(),
        pad["revision"].as_str().unwrap_or_default(),
        sections.join(", "),
        pad["content"].as_str().unwrap_or_default()
    )
}

/// Serves stdin and stdout until stdin closes, each call through zerod's socket.
pub async fn serve(socket: &Path) {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut out = tokio::io::stdout();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(answer) = respond(&message, |tool, args| through(socket, tool, args)).await {
            let mut text = answer.to_string();
            text.push('\n');
            if out.write_all(text.as_bytes()).await.is_err() || out.flush().await.is_err() {
                return;
            }
        }
    }
}

/// zerod's socket. Nothing answering on the app's own, launchd starts the LaunchAgent's zerod, or without one the
/// Zero.app this program is in is opened through Launch Services, which starts zerod as it always does: started here,
/// zerod would be the caller's child and inherit its quarantine (Chrome's, for its native host), and every file its
/// agents made would be blocked. Any other socket (a test's) isn't started.
pub async fn connect(socket: &Path) -> Result<crate::ipc::Stream, String> {
    if let Ok(stream) = crate::ipc::connect(socket).await {
        return Ok(stream);
    }
    // An isolated build's socket is never the user's: nothing of theirs is started for it.
    if crate::own::isolated() || socket != crate::own::zero_home().join("zerod.sock") {
        return Err("Zero isn't running".into());
    }
    if tokio::task::spawn_blocking(crate::launchd::kickstart).await.unwrap_or(false) {
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if let Ok(stream) = crate::ipc::connect(socket).await {
                return Ok(stream);
            }
        }
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let Some(app) = exe.ancestors().find(|dir| dir.extension().is_some_and(|e| e == "app")) else {
        return Err("Zero isn't running".into());
    };
    let opened = tokio::process::Command::new("/usr/bin/open")
        .args(["-g", "-j"])
        .arg(app)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await;
    if !opened.is_ok_and(|status| status.success()) {
        return Err("Zero isn't running and didn't open".into());
    }
    // The app's launch, then zerod's.
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        if let Ok(stream) = crate::ipc::connect(socket).await {
            return Ok(stream);
        }
    }
    Err("Zero isn't running".into())
}

/// The tools that change nothing: one cut off with no answer (zerod's restart) is asked again, of the new build. Any
/// other may have been done before the cut, and asked again would be done twice. The scratchpads' by their names
/// without `scratchpad_`, as `respond` gives them.
const READS: [&str; 9] =
    ["read", "list", "find", "browser_read", "browser_text", "browser_list", "desktop_apps", "desktop_read", "desktop_screenshot"];

/// A call zerod closed the connection on before it answered.
const CUT: &str = "zerod closed the connection";

/// One tool call to zerod (`once`), asked again once if it changes nothing and was cut off unanswered.
async fn through(socket: &Path, tool: String, args: Value) -> Result<Value, String> {
    match once(socket, tool.clone(), args.clone()).await {
        Err(error) if error == CUT && READS.contains(&tool.as_str()) => once(socket, tool, args).await,
        Err(error) if error == CUT => {
            Err("Zero closed the connection during this call (a restart, say): it may have been done. Look before you call it again."
                .into())
        }
        answered => answered,
    }
}

/// One tool call to zerod: a scratchpad's (`pad`), a browser's (`browserCall`), the desktop's (`desktopCall`), an ask's (`agentAsk`), or Slack's or
/// Linear's (`slack`, `linear`), all but the first for the session this server runs in.
async fn once(socket: &Path, tool: String, args: Value) -> Result<Value, String> {
    let mut stream = connect(socket).await?;
    let session = std::env::var("ZERO_SESSION").ok();
    let request = if let Some(api) = tool.strip_prefix("zero_").filter(|t| *t == "slack" || *t == "linear") {
        json!({"id": 1, "op": api, "args": args, "session": session})
    } else if tool == "zero_archive" {
        json!({"id": 1, "op": "archiveTasks", "sessions": args["tasks"], "session": session})
    } else if let Some(own) = tool.strip_prefix("zero_") {
        let mut args = if args.is_object() { args } else { json!({}) };
        args["tool"] = json!(own);
        json!({"id": 1, "op": "agentAsk", "session": session.ok_or("zero_ tools are for Zero's tasks; elsewhere, use the zero command")?, "args": args})
    } else if tool.starts_with("desktop_") {
        json!({"id": 1, "op": "desktopCall", "tool": tool, "args": args, "session": session})
    } else if tool.starts_with("browser_") {
        json!({"id": 1, "op": "browserCall", "tool": tool, "args": args, "session": session})
    } else {
        json!({"id": 1, "op": "pad", "tool": tool, "args": args, "session": session})
    };
    let mut request = request.to_string();
    request.push('\n');
    stream.write_all(request.as_bytes()).await.map_err(|e| e.to_string())?;
    let mut lines = BufReader::new(stream).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let reply: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        if reply["id"] != 1 {
            continue;
        }
        return if reply["ok"] == true {
            Ok(reply["result"].clone())
        } else {
            Err(reply["error"].as_str().unwrap_or("zerod refused").to_string())
        };
    }
    Err(CUT.into())
}
