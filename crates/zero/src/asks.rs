//! The commands on zero.sock: asks, notes, done and blocked, and Claude Code's hooks (prompt, permission, question).

use serde_json::{Map, Value, json};

use crate::wire::{self, Socket, env, now, quote};
use crate::{fail, fail_with, flag, flags, positional, usage};

/// Minutes from --ttl, as seconds; 0 lets Zero apply its default expiry.
fn ttl() -> f64 {
    flag("ttl").and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0) * 60.0
}

fn is_async() -> bool {
    flag("async").is_some()
}

fn agent_identity(session: Option<&str>) -> Value {
    let name = flag("agent").or_else(|| env("ZERO_AGENT")).unwrap_or_else(|| format!("shell-{}", crate::sys::parent_id()));
    let host = crate::sys::host_name().unwrap_or_else(|| "mac".into());
    let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut agent = json!({"name": name, "host": host, "cwd": cwd});
    if let Some(ticket) = flag("ticket") {
        agent["ticket"] = json!(ticket);
    }
    if let Some(session) = session {
        agent["session"] = json!(session);
    }
    if let Some(session) = env("ZERO_SESSION") {
        agent["runtime"] = json!("zerod");
        agent["ref"] = json!(session);
    }
    agent
}

/// An ask as Zero's Ask encodes, made now and ending `ttl` seconds from now.
fn new_ask(kind: &str, title: &str, body: &str, options: &[String], ttl: f64) -> Map<String, Value> {
    let made = now();
    let mut ask = json!({
        "id": wire::new_id(), "kind": kind, "title": title, "body": body, "options": options, "agent": agent_identity(None),
        "createdAt": wire::iso(made as i64), "expiresAt": wire::iso((made + ttl) as i64), "state": "waiting", "output": "",
    });
    std::mem::take(ask.as_object_mut().unwrap())
}

fn set(ask: &mut Map<String, Value>, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        ask.insert(key.into(), value.into());
    }
}

/// A question or a request is the headline of its card; the reasoning behind it belongs in --body.
fn short_headline(text: &str) {
    // ponytail: counts chars where Swift counts graphemes; they differ only for combined characters.
    let count = text.chars().count();
    if count > 140 {
        fail(&format!(
            "zero: keep the question to one short line (about 12 words, ending in ?) and put the details in --body; this one is {count} characters"
        ));
    }
}

/// The text under a question is two or three plain sentences; anything longer goes in a file the agent links.
fn short_detail(text: Option<&str>, name: &str) {
    let count = text.map_or(0, |t| t.chars().count());
    if count > 280 {
        fail(&format!(
            "zero: keep --{name} to two or three plain sentences (280 characters; this is {count}): the problem, what you recommend and why. Put anything longer in a file and give its path"
        ));
    }
}

/// `path` with its "." and ".." taken out, as Foundation standardizes a URL's; `private`: and macOS's /private
/// before /var, /tmp and /etc when what's left is there, as standardizedFileURL does.
pub fn standard(path: &str, private: bool) -> String {
    let mut parts: Vec<&str> = vec![];
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let path = format!("/{}", parts.join("/"));
    let linked = &path["/private".len().min(path.len())..];
    let through_link = parts.len() > 1 && parts[0] == "private" && ["var", "tmp", "etc"].contains(&parts[1]);
    if private && cfg!(target_os = "macos") && through_link && std::path::Path::new(linked).exists() { linked.to_string() } else { path }
}

/// Space, tab and the other spaces, not line ends: Foundation's CharacterSet.whitespaces.
fn is_space(c: char) -> bool {
    c == '\t' || (c.is_whitespace() && !matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

/// --image "path|caption", repeated: pictures shown open on the card.
fn pictures() -> Option<Value> {
    let given = flags("image");
    let cwd = std::env::current_dir().unwrap_or_default();
    let pictures: Vec<Value> = given
        .iter()
        .map(|image| {
            let image = image.trim_start_matches('|');
            let (path, caption) = image.split_once('|').map_or((image, ""), |(p, c)| (p, c));
            let path = path.trim_matches(is_space);
            let caption = caption.trim_matches(is_space);
            let full = if path.starts_with('/') { path.to_string() } else { format!("{}/{path}", cwd.display()) };
            let mut picture = json!({"path": standard(&full, true)});
            if !caption.is_empty() {
                picture["caption"] = json!(caption);
            }
            picture
        })
        .collect();
    (!pictures.is_empty()).then(|| json!(pictures))
}

/// --about "#bench-plan": the heading of the agent's it's about, which zerod finds.
fn about() -> Option<Value> {
    flag("about").map(|anchor| json!({"item": "", "anchor": anchor, "title": "", "text": ""}))
}

/// Choices written into the question, `\((a|1)\).*\((b|2)\)` on one line.
fn choices_in(question: &str) -> bool {
    question.split(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']).any(|line| {
        let first = ["(a)", "(1)"].iter().filter_map(|m| line.find(m)).min();
        first.is_some_and(|at| ["(b)", "(2)"].iter().any(|m| line[at + 3..].contains(m)))
    })
}

pub fn ask() -> ! {
    let Some(question) = positional().first() else { usage() };
    let options = flags("option");
    if options.is_empty() && choices_in(question) {
        fail("zero: put the choices in --option, one each (the first is the one you recommend), not as (a)/(b) in the question");
    }
    short_headline(question);
    short_detail(flag("body").as_deref(), "body");
    let title = flag("title").or_else(|| flag("ticket")).unwrap_or_else(|| question.clone());
    let kind = if options.is_empty() { "question" } else { "choice" };
    let mut ask = new_ask(kind, &title, if title == *question { "" } else { question }, &options, ttl());
    set(&mut ask, "command", flag("code"));
    set(&mut ask, "detail", flag("body"));
    set(&mut ask, "why", flag("why"));
    set(&mut ask, "context", flag("context"));
    set(&mut ask, "images", pictures());
    set(&mut ask, "about", about());
    set(&mut ask, "blocks", flag("block").map(|_| true));
    create(ask, outcome)
}

pub fn approve() -> ! {
    let Some(what) = positional().first() else { usage() };
    short_headline(what);
    short_detail(flag("body").as_deref(), "body");
    let options = ["Yes", "Reject", "Something else…"].map(String::from);
    let mut ask = new_ask("approve", what, &flag("body").unwrap_or_default(), &options, ttl());
    set(&mut ask, "command", flag("code"));
    set(&mut ask, "about", about());
    set(&mut ask, "images", pictures());
    create(ask, outcome)
}

pub fn run() -> ! {
    let Some(shell) = positional().first() else { usage() };
    let why = flag("why").or_else(|| flag("body"));
    let Some(why) = why else { fail("zero run needs --why: say what you need the output for, so the user knows what they are running") };
    short_detail(Some(&why), "why");
    // How long it may go without output before Zero stops it: checked here, kept by zerod within its bounds.
    let expect = flag("expect").map(|span| {
        crate::tasks::clock::span(&span).unwrap_or_else(|| fail("zero run --expect: how long it may go without output, as 45m or 2h"))
    });
    // On another linked machine: its card made there, answered from any device, what came of it given to this task as
    // a message (as --async). Its folder there: --cwd, else that machine's home folder.
    if let Some(on) = flag("on") {
        let mut args = json!({"tool": "run", "command": shell, "why": why, "cwd": flag("cwd"), "on": on});
        if let Some(seconds) = expect {
            args["expect"] = json!(format!("{seconds}s"))
        }
        let made = wire::zerod("agentAsk", json!({"session": crate::tasks::target_session(), "args": args}));
        match (made["passed"].as_str(), made["id"].as_str()) {
            (Some(told), _) => {
                println!("{told}");
                std::process::exit(5)
            }
            (None, Some(id)) => {
                println!("{id}: asked on {}; what comes of it reaches you as a message", made["on"].as_str().unwrap_or(&on))
            }
            _ => fail("zero: zerod asked nothing"),
        }
        std::process::exit(0)
    }
    let folder = flag("cwd").unwrap_or_else(|| std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned());
    let title = flag("title").or_else(|| flag("ticket")).unwrap_or_else(|| "Run a command".into());
    let options = ["Run", "Reject", "Something else…"].map(String::from);
    let mut ask = new_ask("run", &title, &why, &options, ttl());
    ask.insert("command".into(), json!(shell));
    ask.insert("cwd".into(), json!(folder));
    set(&mut ask, "expect", expect);
    set(&mut ask, "card", flag("card").map(|_| true));
    set(&mut ask, "script", script(shell, &folder));
    set(&mut ask, "about", about());
    // zerod grants nothing for it (Inbox::create_as): said, so an agent told to use it writes what does work.
    if flag("allow").is_some() {
        fail(
            "zero run --allow is gone: the user's run rules decide. Write one plain command (--cwd for its folder, a file as an \
             argument; no cd, &&, <, | or ~) and it runs without a card when the user has a rule for its first words",
        );
    }
    create(ask, outcome)
}

/// The script a run command executes, when it is a readable file: `sh|bash|zsh <file> …` or `<file> …`.
fn script(command: &str, cwd: &str) -> Option<String> {
    let words: Vec<&str> = command.split(' ').filter(|w| !w.is_empty()).collect();
    let first = *words.first()?;
    let path = if ["sh", "bash", "zsh"].contains(&first) { words.get(1).copied().unwrap_or("") } else { first };
    if path.is_empty() || path.starts_with('-') {
        return None;
    }
    let expanded = expand_tilde(path);
    let full = if expanded.starts_with('/') { expanded } else { format!("{}/{expanded}", cwd.trim_end_matches('/')) };
    if !std::path::Path::new(&full).is_file() {
        return None;
    }
    let text = std::fs::read_to_string(&full).ok()?;
    // A compiled program isn't something to read; a script is, at least its first screens of it.
    Some(if text.chars().count() > 6000 { text.chars().take(6000).collect::<String>() + "\n…" } else { text })
}

/// "~" and "~/…" from $HOME.
pub fn expand_tilde(path: &str) -> String {
    match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => wire::home() + rest,
        _ => path.to_string(),
    }
}

pub fn note() -> ! {
    let Some(text) = positional().first() else { usage() };
    let mut socket = Socket::asks();
    let title = flag("ticket").unwrap_or_else(|| "Update".into());
    let mut note = new_ask("note", &title, text, &[], 3600.0);
    // --merged, as agents said it before: completed.
    let status = ["blocked", "done", "completed", "merged", "waiting"]
        .into_iter()
        .find(|s| flag(s).is_some())
        .map(|s| if s == "merged" { "completed" } else { s });
    set(&mut note, "status", status);
    set(&mut note, "needs", flag("needs"));
    short_detail(flag("needs").as_deref(), "needs");
    // With --needs it's over to the user, as documented: the warning is for a note that says done alone.
    if flag("needs").is_none() && matches!(status, Some("done" | "completed")) {
        eprintln!("zero: a note's --done doesn't mark the task done; zero done does (it asks you to confirm)");
    }
    socket.send(&json!({"op": "create", "ask": note, "wait": false}));
    if socket.reply().is_none_or(|r| r["op"] != "created") {
        fail("zero: no reply from Zero.app");
    }
    std::process::exit(0)
}

/// `zero done`: refused at first with what done means and a token; with --confirm TOKEN, done; with --ask, the user asked.
pub fn done() -> ! {
    let Some(text) = positional().first() else { usage() };
    if flag("needs").is_some() {
        fail("zero: a step left to the user isn't done: zero note \"what's done\" --needs \"their step\" shows Over to you");
    }
    let mut socket = Socket::asks();
    let mut request = json!({"op": "done", "ask": new_ask("note", "Update", text, &[], 3600.0)});
    if let Some(token) = flag("confirm") {
        request["id"] = json!(token);
    }
    if flag("ask").is_some() {
        request["text"] = json!("ask");
    }
    socket.send(&request);
    let Some(reply) = socket.reply() else { fail("zero: no reply from Zero.app") };
    let id = reply["id"].as_str().unwrap_or("");
    match reply["op"].as_str() {
        Some("marked") => println!("Marked done. End your turn with [zero: done]."),
        Some("created") => println!("Asked as {id}. End your turn with [zero: asked {id}]."),
        Some("notDone") => {
            println!("{}", reply["message"].as_str().unwrap_or("Not marked done yet."));
            std::process::exit(1)
        }
        _ => fail(&format!("zero: {}", reply["message"].as_str().unwrap_or("no reply"))),
    }
    std::process::exit(0)
}

pub fn blocked() -> ! {
    let Some(text) = positional().first() else { usage() };
    let mut socket = Socket::asks();
    let mut request = json!({"op": "blocked", "ask": new_ask("note", "Update", text, &[], 3600.0)});
    if let Some(token) = flag("confirm") {
        request["id"] = json!(token);
    }
    socket.send(&request);
    let Some(reply) = socket.reply() else { fail("zero: no reply from Zero.app") };
    match reply["op"].as_str() {
        Some("marked") => println!("Marked blocked. End your turn with [zero: blocked]."),
        Some("notBlocked") => {
            println!("{}", reply["message"].as_str().unwrap_or("Not marked blocked yet."));
            std::process::exit(1)
        }
        _ => fail(&format!("zero: {}", reply["message"].as_str().unwrap_or("no reply"))),
    }
    std::process::exit(0)
}

pub fn withdraw() -> ! {
    let Some(id) = positional().first() else { usage() };
    let mut socket = Socket::asks();
    let mut request = json!({"op": "withdraw", "id": id});
    if let Some(reason) = flag("reason") {
        request["text"] = json!(reason);
    }
    socket.send(&request);
    if socket.reply().is_none_or(|r| r["op"] != "withdrawn") {
        fail("zero: no reply from Zero.app");
    }
    std::process::exit(0)
}

pub fn wait() -> ! {
    let Some(id) = positional().first() else { usage() };
    let mut socket = Socket::asks();
    socket.send(&json!({"op": "wait", "id": id}));
    follow(socket, id, outcome)
}

pub fn status() -> ! {
    let Some(id) = positional().first() else { usage() };
    let mut socket = Socket::asks();
    socket.send(&json!({"op": "status", "id": id}));
    let Some(reply) = socket.reply() else { fail("zero: no reply") };
    if reply["op"] == "error" {
        fail(&format!("zero: {}", reply["message"].as_str().unwrap_or("error")));
    }
    let Some(state) = reply["ask"]["state"].as_str() else { fail("zero: malformed reply") };
    match reply["ask"]["answer"].as_str() {
        Some(answer) => println!("{state} {answer}"),
        None => println!("{state}"),
    }
    std::process::exit(0)
}

pub fn say() -> ! {
    let given = positional();
    if given.len() < 2 {
        usage();
    }
    let mut socket = Socket::asks();
    socket.send(&json!({"op": "message", "agent": given[0], "text": given[1..].join(" ")}));
    if socket.reply().is_none_or(|r| r["op"] != "created") {
        let next = socket.reply();
        fail(&format!("zero: {}", next.as_ref().and_then(|r| r["message"].as_str()).unwrap_or("no reply from Zero.app")));
    }
    std::process::exit(0)
}

/// Exactly `width` characters: cut, or padded with spaces.
fn padded(text: &str, width: usize) -> String {
    format!("{:width$}", text.chars().take(width).collect::<String>())
}

pub fn list() -> ! {
    let mut socket = Socket::asks();
    let mut request = json!({"op": "list"});
    // Open ones unless --all: every ask ever made is hundreds of kilobytes to decode.
    if flag("all").is_none() {
        request["open"] = json!(true);
    }
    socket.send(&request);
    let reply = socket.reply();
    let Some(asks) = reply.as_ref().and_then(|r| r["asks"].as_array()) else { fail("zero: no reply") };
    for ask in asks {
        let text = |key: &str| ask[key].as_str().unwrap_or("").to_string();
        println!(
            "{}  {}  {}  {}  {}",
            text("id"),
            padded(&text("state"), 8),
            padded(&text("kind"), 8),
            ask["agent"]["name"].as_str().unwrap_or(""),
            text("title")
        );
    }
    std::process::exit(0)
}

/// A change for the user to approve that zerod makes the card of (`zero loop save`, `zero loop remove`): followed to its
/// end, what Zero did printed; with --async, its id printed instead and the answer comes as a message.
pub fn propose(args: Value) -> ! {
    let made = wire::zerod("agentAsk", json!({"session": crate::tasks::target_session(), "args": args}));
    if let Some(told) = made["passed"].as_str() {
        println!("{told}");
        std::process::exit(5)
    }
    let Some(id) = made["id"].as_str() else { fail("zero: Zero made no ask of it") };
    if is_async() {
        println!("Asked as {id}. End your turn with [zero: asked {id}]; the answer comes to you as a message.");
        std::process::exit(0)
    }
    eprintln!("zero: waiting on ask {id}");
    let mut socket = Socket::asks();
    socket.send(&json!({"op": "wait", "id": id}));
    follow(socket, id, proposed)
}

/// A proposal's end: what Zero did once the user approved (exit 1 if it couldn't), else as any ask's.
fn proposed(ask: &Value) {
    if ask["state"] != "answered" {
        return outcome(ask);
    }
    if ask["status"] == "failed" {
        fail(ask["output"].as_str().unwrap_or("zero: not done"))
    }
    println!("{}", ask["output"].as_str().unwrap_or(""));
    std::process::exit(0)
}

/// Sends the ask and follows it to its end: with --async, its id printed instead.
fn create(ask: Map<String, Value>, finish: impl Fn(&Value)) -> ! {
    let mut socket = Socket::asks();
    socket.send(&json!({"op": "create", "ask": ask, "wait": !is_async()}));
    let Some(reply) = socket.reply() else { fail("zero: no reply from Zero.app") };
    // Refused by Zero (text under it too long, an --about heading that isn't there): what to fix, not "no reply".
    if reply["op"] == "error" {
        fail(&format!("zero: {}", reply["message"].as_str().unwrap_or("Zero refused the ask")));
    }
    // A worker's ask, given to its lead instead: where it went and how the turn ends.
    if reply["op"] == "passed" {
        println!("{}", reply["message"].as_str().unwrap_or("Zero gave this to your lead."));
        std::process::exit(5)
    }
    let Some(id) = reply["id"].as_str().filter(|_| reply["op"] == "created") else { fail("zero: no reply from Zero.app") };
    // zerod's hint (no words to the user this turn): on stderr, so `id=$(zero ask … --async)` keeps the id alone.
    if let Some(hint) = reply["message"].as_str() {
        eprintln!("{hint}")
    }
    if is_async() {
        println!("{id}");
        std::process::exit(0)
    }
    eprintln!("zero: waiting on ask {id}");
    follow(socket, id, finish)
}

/// Prints the ask's progress and ends with its outcome. If Zero goes away mid-wait (it was restarted, say), reconnects
/// for up to ten minutes and waits on the same ask, since Zero keeps open asks across a relaunch.
/// `finish` ends the program; returning, it ends with 0.
fn follow(mut socket: Socket, id: &str, finish: impl Fn(&Value)) -> ! {
    let mut lost: Option<std::time::Instant> = None;
    // What it printed of a run's output: waiting again, only the rest comes, never a line twice.
    let mut printed = 0;
    loop {
        let Some(response) = socket.reply() else {
            let since = *lost.get_or_insert_with(std::time::Instant::now);
            if since.elapsed().as_secs() >= 600 {
                fail("zero: Zero.app closed the connection");
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
            if let Ok(again) = Socket::connect(&wire::ask_socket()) {
                socket = again;
                socket.send(&json!({"op": "wait", "id": id, "from": printed}));
            }
            continue;
        };
        lost = None;
        match response["op"].as_str() {
            Some("output") => {
                if let Some(chunk) = response["chunk"].as_str() {
                    use std::io::Write;
                    let mut out = std::io::stdout();
                    let _ = out.write_all(chunk.as_bytes());
                    let _ = out.flush();
                    printed += chunk.len();
                }
            }
            Some("done") if response["ask"].is_object() => {
                finish(&response["ask"]);
                std::process::exit(0)
            }
            Some("done") => fail("zero: malformed reply"),
            Some("error") => fail(&format!("zero: {}", response["message"].as_str().unwrap_or("error"))),
            _ => {}
        }
    }
}

/// The CLI's answer for a finished ask: stdout and the exit code agents read.
fn outcome(ask: &Value) {
    match ask["state"].as_str() {
        Some("answered") => {
            if ask["kind"] == "run" {
                if ask["status"] == "stopped" {
                    fail_with("zero: the user stopped the command while it ran", 4)
                }
                if ask["status"] == "timeout" {
                    let why = ask["endedBy"].as_str().unwrap_or("it ran past its time limit");
                    fail_with(&format!("zero: Zero stopped the command: {why}"), 4)
                }
                std::process::exit(ask["exitCode"].as_i64().unwrap_or(0) as i32)
            }
            println!("{}", ask["answer"].as_str().unwrap_or(""));
            std::process::exit(0)
        }
        Some("declined") => fail_with(&format!("declined{}", reason(ask).map(|r| format!(": {r}")).unwrap_or_default()), 2),
        Some("expired") => fail_with(if ask["status"] == "withdrawn" { "withdrawn" } else { "expired" }, 3),
        state => fail(&format!("zero: unexpected state {}", state.unwrap_or(""))),
    }
}

/// A text option answers as "label: text"; the agent gets just the text.
fn reason(ask: &Value) -> Option<String> {
    let options = ask["options"].as_array().cloned().unwrap_or_default();
    let labels = options.iter().map(|o| o.as_str().unwrap_or("").trim_matches(['…', '.', ' ']).to_string());
    let mut reason = ask["answer"].as_str().unwrap_or("").to_string();
    if let Some(label) = labels.clone().find(|l| reason.starts_with(l.as_str())) {
        reason = reason[label.len()..].trim_matches([':', ' ']).to_string();
    }
    (!reason.is_empty()).then_some(reason)
}

/// The hook's JSON answer to Claude Code, then exit 0.
fn hook_reply(answer: Value) -> ! {
    // Foundation's JSONSerialization escapes slashes; Claude Code reads either.
    println!("{}", answer.to_string().replace('/', "\\/"));
    std::process::exit(0)
}

fn stdin_json() -> Value {
    let mut input = vec![];
    let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut input);
    serde_json::from_slice(&input).unwrap_or(Value::Null)
}

/// Claude Code's PermissionRequest hook: the user's answer goes back as the hook's decision. If Zero can't be reached
/// or the ask expires, nothing is printed and Claude Code's own permission flow carries on.
pub fn permission() -> ! {
    let hook = stdin_json();
    // Claude Code's own questions are answered by the question hook, as questions, not as a permission.
    if hook["tool_name"] == "AskUserQuestion" {
        std::process::exit(0)
    }
    let Some(tool) = hook["tool_name"].as_str() else { fail("zero: no permission request on stdin") };
    let input = if hook["tool_input"].is_object() { hook["tool_input"].clone() } else { json!({}) };
    let text = |key: &str| input[key].as_str().unwrap_or("").to_string();
    let (what, code) = match tool {
        "Bash" => {
            let what = input["description"].as_str().map_or("Run a command".into(), |d| d.strip_suffix('?').unwrap_or(d).to_string());
            (what, text("command"))
        }
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => (
            format!("{} a file", if tool == "Write" { "Write" } else { "Edit" }),
            input["file_path"].as_str().or(input["notebook_path"].as_str()).unwrap_or("").to_string(),
        ),
        "WebFetch" => ("Fetch a page".into(), text("url")),
        _ => (format!("Use {tool}"), input.to_string().replace('/', "\\/")),
    };
    let why = hook["transcript_path"].as_str().and_then(last_words).unwrap_or_default();
    let suggestions = hook["permission_suggestions"].as_array().cloned().unwrap_or_default();
    // "Always allow" applies the rule Claude Code itself suggests for this request, so offered only with one.
    let options: Vec<String> = if suggestions.is_empty() {
        vec!["Allow", "Deny", "Deny, and say why…"]
    } else {
        vec!["Allow", "Always allow", "Deny", "Deny, and say why…"]
    }
    .into_iter()
    .map(String::from)
    .collect();
    let mut ask = new_ask("permission", &what, &why, &options, ttl());
    ask.insert("command".into(), json!(code.chars().take(2000).collect::<String>()));
    set(&mut ask, "cwd", hook["cwd"].as_str());
    create(ask, move |done| match done["state"].as_str() {
        Some("answered") => {
            let mut decision = json!({"behavior": "allow"});
            if done["answer"] == "Always allow" && !suggestions.is_empty() {
                decision["updatedPermissions"] = json!(suggestions);
            }
            hook_reply(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": decision}}))
        }
        Some("declined") => {
            let message = format!("The user said no in Zero{}", reason(done).map(|r| format!(": {r}")).unwrap_or_default());
            hook_reply(
                json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "deny", "message": message}}}),
            )
        }
        _ => {}
    })
}

/// The agent's last words before the tool call: the latest assistant text in its transcript, trimmed.
fn last_words(transcript: &str) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(transcript).ok()?;
    let size = file.seek(SeekFrom::End(0)).unwrap_or(0);
    file.seek(SeekFrom::Start(size.saturating_sub(400_000))).ok()?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes).ok()?;
    let tail = String::from_utf8_lossy(&bytes);
    for line in tail.split('\n').filter(|l| !l.is_empty()).rev() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        let Some(content) = entry["message"]["content"].as_array().filter(|_| entry["type"] == "assistant") else { continue };
        if !content.iter().all(Value::is_object) {
            continue;
        }
        let Some(text) = content.iter().rev().find(|c| c["type"] == "text").and_then(|c| c["text"].as_str()) else { continue };
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(if trimmed.chars().count() > 500 {
                trimmed.chars().take(500).collect::<String>() + "…"
            } else {
                trimmed.into()
            });
        }
    }
    None
}

/// Claude Code's PreToolUse hook for its AskUserQuestion tool: each question a Zero question, the answers going back
/// as the tool's input. Anything short of answers for all of them prints nothing, and the terminal asks as usual.
pub fn question() -> ! {
    let hook = stdin_json();
    let input = &hook["tool_input"];
    let Some(questions) = input["questions"].as_array().filter(|q| !q.is_empty() && q.iter().all(Value::is_object)) else {
        std::process::exit(0)
    };
    let mut answers = Map::new();
    for item in questions {
        let Some(question) = item["question"].as_str() else { std::process::exit(0) };
        let given = item["options"].as_array().filter(|o| o.iter().all(Value::is_object)).cloned().unwrap_or_default();
        let options: Vec<String> = given.iter().filter_map(|o| o["label"].as_str().map(String::from)).collect();
        let several = item["multiSelect"] == true;
        let mut all = options.clone();
        all.push(if several { "Several, or something else…" } else { "Something else…" }.into());
        let mut ask = new_ask("choice", item["header"].as_str().unwrap_or(question), question, &all, ttl());
        set(&mut ask, "cwd", hook["cwd"].as_str());
        let described: Vec<String> = given
            .iter()
            .filter_map(|o| Some(format!("{}: {}", o["label"].as_str()?, o["description"].as_str().filter(|d| !d.is_empty())?)))
            .collect();
        set(&mut ask, "detail", (!described.is_empty()).then(|| described.join("\n")));
        let Some(done) = ask_and_wait(ask) else { std::process::exit(0) };
        let Some(answer) = done["answer"].as_str().filter(|_| done["state"] == "answered") else { std::process::exit(0) };
        let answer = if options.iter().any(|o| o == answer) { answer.to_string() } else { reason(&done).unwrap_or(answer.into()) };
        answers.insert(question.into(), json!(answer));
    }
    let mut updated = input.clone();
    updated["answers"] = Value::Object(answers);
    hook_reply(json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "allow", "updatedInput": updated}}))
}

/// Asks one thing and waits for its end, without exiting; None when Zero can't be reached.
fn ask_and_wait(ask: Map<String, Value>) -> Option<Value> {
    let mut socket = Socket::connect(&wire::ask_socket()).ok()?;
    // A hook's: its answer goes back to Claude Code, so it's the user's even from a worker.
    socket.send(&json!({"op": "create", "ask": ask, "wait": true, "hook": true}));
    socket.reply().filter(|r| r["op"] == "created")?;
    while let Some(response) = socket.reply() {
        if response["op"] == "done" {
            return Some(response["ask"].clone());
        }
    }
    None
}

const HUMAN: &str = "The user typed this in the terminal and is at the keyboard: answer them here in the chat. This turn needs no Zero note and no [zero: …] ending, and anything you'd ask them, ask here.";
const WORKER: &str = "You were started from a brief by a lead agent: report to that lead as the brief says, not to the user. Don't post Zero notes and don't end turns with [zero: …]. In Zero, your zero ask, zero run and zero approve go to that lead, not the user: use them only for what you can't do or decide yourself.";

/// The plugin's UserPromptSubmit hook. Works out who sent the prompt: a background result (machinery), Zero (an answer
/// or a message from the inbox), the lead (a worker's brief), or the user typing in the terminal. Records it for the
/// stop hook and tells the agent how to treat the turn.
pub fn prompt() -> ! {
    let input = stdin_json();
    let prompt = input["prompt"].as_str().unwrap_or("").trim().to_string();
    let session = input["session_id"].as_str().unwrap_or("").replace('/', "");
    let folder = wire::agent_dir().join("presence");
    let file = folder.join(if session.is_empty() { "unknown" } else { &session });
    // "<source> <unix time>": the stop hook reads the first word.
    let saved: Option<Vec<String>> =
        std::fs::read_to_string(&file).ok().map(|s| s.split(' ').filter(|w| !w.is_empty()).map(String::from).collect());
    let previous = saved.as_ref().and_then(|s| s.first().cloned());
    let typed_at = saved.as_ref().and_then(|s| s.get(1).cloned());
    let typed_recently =
        previous.as_deref() == Some("human") && typed_at.as_ref().and_then(|t| t.parse::<f64>().ok()).is_some_and(|t| now() - t < 600.0);
    let machinery = ["<task-notification>", "<system-reminder>", "Caveat:"].iter().any(|p| prompt.starts_with(p));
    let zero_said = [
        "The user answered your ask",
        "The user declined your ask",
        "The user ran your command",
        "The user rejected your command",
        "Your ask ",
    ]
    .iter()
    .any(|p| prompt.starts_with(p));
    let source = if previous.as_deref() == Some("worker") || names_brief(&prompt) {
        "worker".to_string()
    } else if machinery || zero_said {
        // A timer or Zero's answer arriving while the user is in the chat doesn't mean they left: within ten minutes
        // of their last typed prompt the turn stays theirs.
        if typed_recently { "human" } else { "zero" }.to_string()
    } else {
        source_zero_knows(&prompt, &session)
    };
    let _ = std::fs::create_dir_all(&folder);
    let stamp = if source == "human" && typed_recently && (machinery || zero_said) {
        typed_at.unwrap_or_default()
    } else {
        (now() as i64).to_string()
    };
    let temporary = file.with_file_name(format!("{}.{}.tmp", file.file_name().unwrap().to_string_lossy(), std::process::id()));
    if std::fs::write(&temporary, format!("{source} {stamp}")).is_ok() {
        let _ = std::fs::rename(&temporary, &file);
    }
    let context = match source.as_str() {
        "human" => HUMAN,
        "worker" => WORKER,
        _ => std::process::exit(0),
    };
    // In ZeroFront's order and escaping, byte for byte.
    println!("{{\"hookSpecificOutput\":{{\"hookEventName\":\"UserPromptSubmit\",\"additionalContext\":{}}}}}", quote(context));
    std::process::exit(0)
}

/// `\b(BRIEF|FIX|REVIEW|TEST)[\w.-]*\.md\b`.
fn names_brief(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let word = |c: char| c == '_' || c.is_alphanumeric();
    for start in 0..chars.len() {
        if start > 0 && word(chars[start - 1]) {
            continue;
        }
        for keyword in ["BRIEF", "FIX", "REVIEW", "TEST"] {
            let key: Vec<char> = keyword.chars().collect();
            if !chars[start..].starts_with(&key) {
                continue;
            }
            let mut end = start + key.len();
            while end < chars.len() && (word(chars[end]) || chars[end] == '.' || chars[end] == '-') {
                end += 1;
            }
            // Any end of that run that is ".md" before a non-word character or the end.
            let found = (start + key.len() + 3..=end)
                .any(|stop| chars[stop - 3..stop] == ['.', 'm', 'd'] && (stop == chars.len() || !word(chars[stop])));
            if found {
                return true;
            }
        }
    }
    false
}

/// Zero's own inbox messages look typed; Zero knows what it sent. Unknown without Zero: typed.
fn source_zero_knows(prompt: &str, session: &str) -> String {
    let Ok(mut socket) = Socket::connect(&wire::ask_socket()) else { return "human".into() };
    let mut message = new_ask("message", "Prompt", prompt, &[], 3600.0);
    message.insert("agent".into(), agent_identity((!session.is_empty()).then_some(session)));
    socket.send(&json!({"op": "prompt", "ask": message}));
    socket.reply().and_then(|r| r["message"].as_str().map(String::from)).unwrap_or_else(|| "human".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn briefs_are_named_as_the_pattern_has_it() {
        assert!(names_brief("Read build/BRIEF-linux.md and do it"));
        assert!(names_brief("FIX.md"));
        assert!(!names_brief("Read xBRIEF.md"));
        assert!(!names_brief("BRIEF.mdx"));
        assert!(names_brief("TEST.md.md"));
    }

    #[test]
    fn choices_in_the_question() {
        assert!(choices_in("Pick (a) one or (b) two"));
        assert!(!choices_in("Pick (a) one\nor (b) two"));
        assert!(!choices_in("(b) then (a)"));
    }

    #[test]
    fn paths_standardized() {
        assert_eq!(standard("/a/./b/../c/", false), "/a/c");
        assert_eq!(standard("/private/var/x", false), "/private/var/x");
    }
}
