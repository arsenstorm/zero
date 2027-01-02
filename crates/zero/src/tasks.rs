//! The commands on zerod.sock: sessions, workers, the board.

use serde_json::{Value, json};

use crate::wire::{self, Zerod, env, zerod};
use crate::{fail, flag, flags, positional, usage};

/// A session of zerod's: its ids are 16 hex digits, where an ask's are 6 letters and digits.
pub fn is_session(id: &str) -> bool {
    id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit())
}

/// The session a command is about: --session, else the one this runs in.
pub fn target_session() -> Option<String> {
    flag("session").or_else(|| env("ZERO_SESSION"))
}

fn cwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `zero mcp`: zerod's MCP server on stdio, zerod beside this program run in its place.
pub fn zerod_mcp(given: &[String]) -> ! {
    let me = std::env::current_exe().and_then(std::fs::canonicalize).unwrap_or_default();
    let zerod = me.with_file_name(if cfg!(windows) { "zerod.exe" } else { "zerod" });
    #[cfg(unix)]
    let _ = std::os::unix::process::CommandExt::exec(std::process::Command::new(&zerod).arg("mcp").args(given));
    // No exec on Windows: zerod runs as a child on this one's stdio, and its exit is this one's.
    #[cfg(windows)]
    if let Ok(status) = std::process::Command::new(&zerod).arg("mcp").args(given).status() {
        std::process::exit(status.code().unwrap_or(1))
    }
    fail(&format!("zero: no zerod at {}", zerod.display()))
}

pub fn spawn() -> ! {
    let mut prompt = positional().join(" ");
    // The loop heads the worker's brief: zerod gives its words in place of the name.
    if let Some(name) = flag("loop") {
        prompt = format!("@{name}") + &if prompt.is_empty() { String::new() } else { format!(" {prompt}") };
    }
    if let Some(brief) = flag("brief") {
        let expanded = crate::asks::expand_tilde(&brief);
        let full = if expanded.starts_with('/') { expanded } else { format!("{}/{expanded}", cwd()) };
        let path = crate::asks::standard(&full, false);
        if !std::path::Path::new(&path).exists() {
            fail(&format!("zero: no brief at {path}"));
        }
        // On another machine, which can't read this one's files: the brief's words themselves.
        let brief = match flag("on") {
            Some(_) => std::fs::read_to_string(&path).unwrap_or_else(|e| fail(&format!("zero: can't read the brief at {path}: {e}"))),
            None => format!("Read {path} and do what it says."),
        };
        prompt = brief + &if prompt.is_empty() { String::new() } else { format!(" {prompt}") };
    }
    if prompt.is_empty() {
        usage();
    }
    let provider = flag("provider");
    if provider.as_deref().is_some_and(|p| !["codex", "claude", "opencode"].contains(&p)) {
        fail("zero: --provider is codex, claude or opencode");
    }
    let permissions = flag("permissions");
    if permissions.as_deref().is_some_and(|p| !["auto", "unrestricted"].contains(&p)) {
        fail("zero: --permissions is auto or unrestricted");
    }
    if flag("on").is_some() && (env("ZERO_SESSION").is_none() || flag("lead").is_some()) {
        fail("zero: --on starts a worker of this task on another machine: from inside a task, with no --lead");
    }
    let mut link = Zerod::open();
    let started = |result: Value| result["session"].as_str().map(String::from).unwrap_or_else(|| fail("zero: zerod started no session"));
    let session = if let Some(lead) = env("ZERO_SESSION") {
        started(link.call(
            "spawn",
            json!({
                "session": lead, "provider": provider, "prompt": prompt, "cwd": flag("cwd"), "model": flag("model"),
                "effort": flag("effort"), "permissions": permissions, "label": flag("label"), "ticket": flag("ticket"),
                "workspace": flag("workspace"), "own": flag("lead").map(|_| true), "on": flag("on"),
            }),
        ))
    } else {
        let id = started(link.call(
            "start",
            json!({
                "provider": provider.unwrap_or_else(|| "claude".into()), "cwd": flag("cwd").unwrap_or_else(cwd), "prompt": prompt,
                "images": [], "model": flag("model"), "effort": flag("effort"),
                "permissions": permissions.unwrap_or_else(|| "auto".into()), "workspace": flag("workspace"),
            }),
        ));
        if flag("label").is_some() || flag("ticket").is_some() {
            link.call("label", json!({"session": id, "label": flag("label"), "ticket": flag("ticket")}));
        }
        id
    };
    println!("{session}");
    std::process::exit(0)
}

pub fn send() -> ! {
    let given = positional();
    if given.len() < 2 {
        usage();
    }
    let text = given[1..].join(" ");
    match env("ZERO_SESSION") {
        // From inside a task: another task's words, marked as its and given between turns, never passed off as the
        // user's. Held rather than given between its turns: said, so the sender doesn't take it as delivered.
        Some(me) if me != given[0] => {
            if let Some(held) = zerod("notify", json!({"session": given[0], "text": text, "from": me}))["held"].as_str() {
                println!("held: {} {held}", given[0]);
            }
        }
        _ => {
            zerod("send", json!({"session": given[0], "text": text, "images": []}));
        }
    }
    std::process::exit(0)
}

pub fn issue() -> ! {
    let given = positional();
    let session = target_session();
    let (Some(session), true) = (session, given.len() >= 2) else {
        fail(
            "zero: which issue, and who has it? (zero issue TICKET you|over|working|waiting|parked|done [\"where it stands\"] [--needs \"…\"] [--pr URL] [--field \"Name=value\"]... [--session ID])",
        )
    };
    let fields = flags("field");
    zerod(
        "issue",
        json!({
            "session": session, "ticket": given[0], "state": given[1], "text": given[2..].join(" "), "needs": flag("needs"),
            "pr": flag("pr"), "fields": if fields.is_empty() { Value::Null } else { json!(fields) },
        }),
    );
    std::process::exit(0)
}

/// `zero wait <session>…`: until they stop working. If zerod goes away mid-wait (a graceful restart, say), waits again
/// on a new link for up to ten minutes, as an ask's follow does.
// ponytail: --timeout counts again from each new link; carry the time left if a restart's few seconds ever matter.
pub fn wait() -> ! {
    let timeout = flag("timeout").and_then(|t| t.parse::<i64>().ok()).map(|m| m * 60);
    let request = json!({"sessions": positional(), "any": flag("any").is_some(), "timeout": timeout});
    let mut link = crate::wire::Zerod::open();
    let mut lost: Option<std::time::Instant> = None;
    let settled = loop {
        match link.try_call("wait", request.clone()) {
            Ok(settled) => break settled,
            Err(error) if error != crate::wire::CLOSED => fail(&format!("zero: {error}")),
            Err(_) => loop {
                if lost.get_or_insert_with(std::time::Instant::now).elapsed().as_secs() >= 600 {
                    fail("zero: Zero's daemon isn't running (open Zero)");
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
                if let Some(again) = crate::wire::Zerod::try_open() {
                    (link, lost) = (again, None);
                    break;
                }
            },
        }
    };
    for session in settled.as_array().cloned().unwrap_or_default() {
        println!("{}", describe(&session));
    }
    std::process::exit(0)
}

/// A settled session as `zero wait` prints it: how it ended, then its answer or what's wrong.
fn describe(session: &Value) -> String {
    let text = |key: &str| session[key].as_str().map(String::from);
    let name = text("label").map(|l| format!("{l} ")).unwrap_or_default();
    let detail = text("answer").or_else(|| text("error")).or_else(|| text("stalled")).unwrap_or_default();
    let head = format!("{name}{} {}", text("id").unwrap_or("?".into()), text("attention").unwrap_or("?".into()));
    if detail.is_empty() { head } else { format!("{head}:\n{detail}") }
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or("").to_string()
}

fn list_of(value: &Value) -> Vec<Value> {
    value.as_array().cloned().unwrap_or_default()
}

/// JSON as Foundation's JSONSerialization pretty-prints it, so `zero slack`, `linear` and `mcp list` read the same.
pub fn print_json(value: &Value) {
    fn write(value: &Value, indent: usize, out: &mut String) {
        let pad = "  ".repeat(indent + 1);
        let close = "  ".repeat(indent);
        match value {
            Value::Object(map) if map.is_empty() => out.push_str("{\n\n}"),
            Value::Array(items) if items.is_empty() => out.push_str("[\n\n]"),
            Value::Object(map) => {
                out.push_str("{\n");
                for (n, (key, item)) in map.iter().enumerate() {
                    out.push_str(&format!("{pad}{} : ", Value::String(key.clone())));
                    write(item, indent + 1, out);
                    out.push_str(if n + 1 < map.len() { ",\n" } else { "\n" });
                }
                out.push_str(&close);
                out.push('}');
            }
            Value::Array(items) => {
                out.push_str("[\n");
                for (n, item) in items.iter().enumerate() {
                    out.push_str(&pad);
                    write(item, indent + 1, out);
                    out.push_str(if n + 1 < items.len() { ",\n" } else { "\n" });
                }
                out.push_str(&close);
                out.push(']');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut out = String::new();
    write(value, 0, &mut out);
    println!("{out}");
}

pub fn notify() -> ! {
    let given = positional();
    if given.len() < 2 {
        usage();
    }
    zerod("notify", json!({"session": given[0], "text": given[1..].join(" ")}));
    std::process::exit(0)
}

pub fn result() -> ! {
    let Some(session) = positional().first() else { usage() };
    match zerod("result", json!({"session": session}))["answer"].as_str() {
        Some(answer) => println!("{answer}"),
        None => crate::fail_with(&format!("zero: {session} has no answer yet"), 3),
    }
    std::process::exit(0)
}

pub fn close() -> ! {
    if positional().is_empty() {
        usage();
    }
    for session in positional() {
        zerod("archive", json!({"session": session}));
    }
    std::process::exit(0)
}

/// `zero archive [task...]`: a line per task, archived or why not (none named: this task, once its turn ends). Exits 1
/// when one was refused.
pub fn archive() -> ! {
    let Some(by) = target_session() else { fail("zero: archive runs inside a task (or with --session ID)") };
    let mut refused = false;
    for row in list_of(&zerod("archiveTasks", json!({"session": by, "sessions": positional()}))) {
        let task = row["task"].as_str().unwrap_or("?");
        let why = row["why"].as_str().unwrap_or("not archived");
        match row["archived"] == true {
            // With a word on it: its machine is away, and it goes when it's back.
            true => match row["why"].as_str() {
                Some(note) => println!("zero: archived {task}: {note}"),
                None => println!("zero: archived {task}"),
            },
            false => {
                refused |= !why.ends_with("turn ends");
                println!("zero: {task}: {why}")
            }
        }
    }
    std::process::exit(i32::from(refused))
}

/// `zero move [task] --to MACHINE [--path DIR] [--folder DIR]...`: the task (else this one) to another machine. An
/// agent's makes a card; the user's Yes moves it. With no --to, `--path DIR` points it at another clone here.
pub fn move_task() -> ! {
    let (to, path) = (flag("to"), flag("path"));
    if to.is_none() && path.is_none() {
        usage()
    }
    // A folder here: as the shell has it. On another machine it's that machine's, so absolute already.
    let path = match to {
        None => path.map(|p| std::path::absolute(&p).map_or(p, |a| a.to_string_lossy().into_owned())),
        Some(_) => path,
    };
    let own = env("ZERO_SESSION");
    let Some(task) = positional().first().cloned().or_else(|| own.clone()) else { usage() };
    let args = json!({"task": task, "to": to, "path": path, "folders": flags("folder")});
    let answer = zerod("move", json!({"session": own.unwrap_or_else(|| task.clone()), "args": args}));
    let said = answer["said"].as_str().unwrap_or("Moved");
    match (answer["id"].as_str(), answer["device"].is_string()) {
        (Some(ask), _) => println!("Asked the user (ask {ask}): it moves on their Yes. End your turn [zero: asked {ask}]."),
        (None, true) => println!("{said}: the task there is {}", answer["session"].as_str().unwrap_or("")),
        (None, false) => println!("{said}"),
    }
    std::process::exit(0)
}

pub fn pause(command: &str) -> ! {
    let done: Vec<String> =
        list_of(&zerod(command, json!({"sessions": positional()}))).iter().filter_map(|s| s.as_str().map(String::from)).collect();
    if done.is_empty() {
        println!("zero: nothing to {command}");
    } else {
        println!("zero: {command}d {}", done.join(" "));
    }
    std::process::exit(0)
}

/// A task's name as Zero shows it: its label, its title, its first prompt's gist, else its CLI and folder.
fn task_name(task: &Value) -> String {
    for key in ["label", "title"] {
        if let Some(name) = task[key].as_str().filter(|n| !n.is_empty()) {
            return name.into();
        }
    }
    for item in list_of(&task["items"]) {
        if item["kind"]["type"] == "user"
            && let Some(gist) = item["kind"]["text"].as_str().and_then(gist)
        {
            return gist;
        }
    }
    let provider = match task["provider"].as_str() {
        Some("codex") => "Codex",
        Some("opencode") => "OpenCode",
        _ => "Claude Code",
    };
    // ponytail: the folder's last name, where the Mac uses the names the user gave projects in Zero.
    let cwd = text(task, "cwd");
    format!("{provider} in {}", cwd.rsplit('/').find(|p| !p.is_empty()).unwrap_or("/"))
}

/// A prompt's first line as a name: its first five words, when it has at least three.
fn gist(prompt: &str) -> Option<String> {
    // ponytail: ASCII punctuation and the common typographic marks, where Foundation takes every Unicode one.
    let punctuation = |c: char| (c.is_ascii_punctuation() && !"$+<=>^`|~'".contains(c)) || "…“”‘’—–«»¿¡·".contains(c);
    let line = prompt.split(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}', '\x0b', '\x0c']).find(|l| !l.is_empty()).unwrap_or("");
    let words: Vec<&str> = line.split(' ').map(|w| w.trim_matches(punctuation)).filter(|w| !w.is_empty()).collect();
    if words.len() < 3 {
        return None;
    }
    let kept = words[..words.len().min(5)].join(" ");
    let mut chars = kept.chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
    Some(first + chars.as_str() + if words.len() > 5 { "…" } else { "" })
}

pub fn workers() -> ! {
    let Some(lead) = target_session() else { fail("zero: workers of which session? (--session ID)") };
    for worker in list_of(&zerod("workers", json!({"session": lead}))) {
        // As the board says it: an ending that waits (on CI, on its own worker) is Waiting; Blocked is `zero blocked`'s.
        let attention = text(&worker, "attention");
        let state = if attention == "blocked" { "waiting".into() } else { attention };
        let ticket = worker["ticket"].as_str().map(|t| format!("  ({t})")).unwrap_or_default();
        println!("{}  {state:<9}  {}{ticket}", text(&worker, "id"), task_name(&worker));
    }
    std::process::exit(0)
}

pub fn adopt() -> ! {
    let (Some(target), Some(lead)) = (positional().first(), target_session()) else {
        fail("zero: adopt which task, into which session? (zero adopt ID, from inside a session or with --session ID)")
    };
    let by = env("ZERO_SESSION").map(|by| json!({"by": by}));
    let result = zerod("adopt", json!({"session": lead, "thread": target, "args": by}));
    println!("{}", result["session"].as_str().unwrap_or_else(|| fail("zero: zerod adopted nothing")));
    std::process::exit(0)
}

pub fn detach() -> ! {
    let Some(target) = positional().first() else { fail("zero: detach which worker? (zero detach ID)") };
    zerod("detach", json!({"thread": target, "session": target_session()}));
    println!("zero: {target} is a task of its own");
    std::process::exit(0)
}

pub fn migrate() -> ! {
    let Some(thread) = positional().first() else {
        fail("zero: migrate which session? (zero migrate ID: a Claude Code, Codex or OpenCode session's id)")
    };
    let result = zerod("migrate", json!({"thread": thread, "label": flag("label"), "workspace": flag("workspace")}));
    println!("{}", result["session"].as_str().unwrap_or_else(|| fail("zero: zerod migrated nothing")));
    std::process::exit(0)
}

pub fn tasks() -> ! {
    let home = wire::account_home();
    // Every linked machine's tasks too, as if all were on one.
    for task in list_of(&zerod("list", json!({"macs": true}))) {
        let cwd = text(&task, "cwd");
        // Its folder last: what another task needs to tell whether this one works on what it touches.
        let folder = match cwd.strip_prefix(&home) {
            Some(rest) if !home.is_empty() && home != "/" && (rest.is_empty() || rest.starts_with('/')) => format!("~{rest}"),
            _ => cwd.clone(),
        };
        let columns = [
            text(&task, "id"),
            text(&task, "status"),
            task["parent"].as_str().map_or("lead".into(), |p| format!("under {p}")),
            task["ticket"].as_str().unwrap_or("-").into(),
            task["thread"].as_str().unwrap_or("-").into(),
            task_name(&task),
            // Where it runs: here, or a linked machine (its id then suffixed with it, which `zero send` takes).
            task["deviceName"].as_str().map_or("here".into(), |machine| format!("on {machine}")),
            folder,
        ];
        println!("{}", columns.join("  "));
    }
    std::process::exit(0)
}

pub fn workspaces() -> ! {
    for workspace in list_of(&zerod("workspaces", json!({}))) {
        println!("{}  {}", text(&workspace, "id"), text(&workspace, "name"));
    }
    std::process::exit(0)
}

pub fn loops() -> ! {
    for found in list_of(&zerod("loops", json!({}))) {
        let children: Vec<String> = list_of(&found["children"]).iter().filter_map(|c| c.as_str().map(|c| format!("@{c}"))).collect();
        let tail = if children.is_empty() { String::new() } else { format!("  → {}", children.join(" ")) };
        println!("{}  {}{tail}", text(&found, "name"), text(&found, "description"));
    }
    std::process::exit(0)
}

/// `zero loop <name>`: its description, a blank line, its body, the shape `zero loop save --file` reads. `zero loop save`
/// and `zero loop remove`: a card for the user, the loop saved or removed once they approve.
pub fn show_loop() -> ! {
    let given = positional();
    match (given.first().map(String::as_str), given.get(1)) {
        (Some("save"), Some(name)) => {
            let Some(text) = artifact() else { fail("zero loop save needs --file FILE (or --file - for stdin)") };
            let mut args = json!({"tool": "loop_save", "name": name, "text": text});
            if let Some(description) = flag("description") {
                args["description"] = json!(description);
            }
            crate::asks::propose(args)
        }
        (Some("remove"), Some(name)) => crate::asks::propose(json!({"tool": "loop_remove", "name": name})),
        (Some(name), _) => {
            let found = zerod("loop", json!({"name": name}));
            println!("{}\n\n{}", text(&found, "description"), text(&found, "body"));
            std::process::exit(0)
        }
        _ => usage(),
    }
}

pub fn label() -> ! {
    let Some(session) = target_session() else { fail("zero: label which session? (--session ID)") };
    // --where alone names where it runs and leaves its name and ticket be. Each on a link of its own, as the Swift zero.
    if let Some(place) = flag("where") {
        zerod("place", json!({"session": session, "place": place}));
    }
    if flag("where").is_none() || !positional().is_empty() || flag("ticket").is_some() {
        let name = (!positional().is_empty()).then(|| positional().join(" "));
        zerod("label", json!({"session": session, "label": name, "ticket": flag("ticket")}));
    }
    std::process::exit(0)
}

pub fn table() -> ! {
    let Some(session) = target_session() else { fail("zero: a table of which session? (--session ID)") };
    let mut title = positional().join(" ");
    let mut columns = flags("column");
    let trim = |cell: &str| {
        cell.trim_matches(|c: char| c == '\t' || (c.is_whitespace() && !"\n\r\x0b\x0c\u{85}\u{2028}\u{2029}".contains(c))).to_string()
    };
    let mut rows: Vec<Vec<String>> = flags("row").iter().map(|row| row.split('|').map(trim).collect()).collect();
    if columns.is_empty() {
        let mut input = vec![];
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut input);
        if let Ok(given @ Value::Object(_)) = serde_json::from_slice::<Value>(&input) {
            title = given["title"].as_str().map_or(title, String::from);
            columns = list_of(&given["columns"]).iter().filter_map(|c| c.as_str().map(String::from)).collect();
            rows = list_of(&given["rows"])
                .iter()
                .map(|row| list_of(row).iter().map(|cell| cell.as_str().map_or_else(|| cell.to_string(), String::from)).collect())
                .collect();
        }
    }
    if columns.is_empty() {
        fail("zero: a table needs columns (--column NAME, or JSON on stdin)");
    }
    zerod("table", json!({"session": session, "title": title, "columns": columns, "rows": rows}));
    std::process::exit(0)
}

pub fn attr() -> ! {
    let (Some(name), Some(session)) = (positional().first(), target_session()) else {
        fail("zero: which attribute, of which session? (zero attr NAME [VALUE] [--session ID])")
    };
    let value = positional()[1..].join(" ");
    zerod("attr", json!({"session": session, "name": name, "value": (!value.is_empty()).then_some(value)}));
    std::process::exit(0)
}

pub fn expect() -> ! {
    let (Some(span), Some(session)) = (positional().first(), target_session()) else {
        fail("zero: how long, for which session? (zero expect 20m \"what\" [--session ID])")
    };
    zerod("expect", json!({"session": session, "value": span, "text": positional()[1..].join(" ")}));
    std::process::exit(0)
}

pub fn board() -> ! {
    if flag("watch").is_none() {
        println!("{}", zerod("board", json!({})));
        std::process::exit(0)
    }
    let Ok(mut socket) = wire::Socket::connect(&wire::daemon_socket()) else { fail("zero: zerod isn't running") };
    // Lazy: the board's changes alone, not every session's.
    socket.send(&json!({"id": 1, "op": "subscribe", "lazy": true}));
    while let Some(line) = socket.line() {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        if message["event"] == "board" && message.get("rows").is_some() {
            use std::io::Write;
            println!("{}", message["rows"]);
            let _ = std::io::stdout().flush();
        }
    }
    std::process::exit(0)
}

pub fn follow() -> ! {
    let Some(session) = target_session().filter(|_| !positional().is_empty()) else { usage() };
    let about: Vec<String> =
        flags("about").iter().flat_map(|a| a.split(',').map(|w| w.trim().to_string())).filter(|w| !w.is_empty()).collect();
    let mut link = Zerod::open();
    let mut failed = false;
    for topic in positional() {
        match link.try_call("follow", json!({"session": session, "topic": topic, "mine": flag("mine").is_some(), "about": about})) {
            Ok(followed) => {
                let new = followed["new"] == true;
                println!("✓ {} {}", if new { "following" } else { "already following" }, text(&followed, "topic"));
                for line in [text(&followed, "summary"), text(&followed, "detail")] {
                    if !line.is_empty() {
                        println!("    {line}");
                    }
                }
            }
            Err(error) => {
                eprintln!("✗ {topic}: {error}");
                failed = true;
            }
        }
    }
    println!("\nYou'll be told what changes between your turns; end your turn rather than poll.");
    std::process::exit(i32::from(failed))
}

pub fn unfollow() -> ! {
    let Some(session) = target_session().filter(|_| !positional().is_empty() || flag("all").is_some()) else { usage() };
    let request =
        if flag("all").is_some() { json!({"session": session, "all": true}) } else { json!({"session": session, "topics": positional()}) };
    let removed = zerod("unfollow", request)["removed"].as_i64().unwrap_or(0);
    println!("zero: {removed} follow{} taken back", if removed == 1 { "" } else { "s" });
    std::process::exit(0)
}

pub fn following() -> ! {
    let session = target_session();
    let followed = list_of(&zerod("following", json!({"session": session})));
    if followed.is_empty() {
        println!(
            "{}",
            if session.is_none() {
                "zero: nothing is followed"
            } else {
                "zero: this session follows nothing; zero follow <url> to hear of a pull request, issue or thread"
            }
        );
    }
    for f in followed {
        let mut filter = vec![];
        if f["mine"] == true {
            filter.push("--mine".to_string());
        }
        let about: Vec<String> = list_of(&f["about"]).iter().filter_map(|a| a.as_str().map(String::from)).collect();
        if !about.is_empty() {
            filter.push(format!("--about {}", about.join(",")));
        }
        let filter = if filter.is_empty() { String::new() } else { format!("  {}", filter.join(" ")) };
        let whose = if session.is_none() { format!("  ({})", text(&f, "session")) } else { String::new() };
        println!("{}{filter}{whose}", text(&f, "topic"));
        if !text(&f, "summary").is_empty() {
            println!("    {}", text(&f, "summary"));
        }
        if let Some(error) = f["error"].as_str() {
            println!("    ✗ polling fails: {error}");
        }
    }
    std::process::exit(0)
}

/// A path as zerod finds it: from this folder, standardized.
pub fn full_path(path: &str) -> String {
    let expanded = crate::asks::expand_tilde(path);
    let full = if expanded.starts_with('/') { expanded } else { format!("{}/{expanded}", cwd()) };
    crate::asks::standard(&full, true)
}

pub fn later() -> ! {
    let given = positional();
    let sub = given.first().map_or("list", String::as_str);
    let rest = given.get(1..).unwrap_or_default();
    let attach: Vec<String> = flags("attach")
        .iter()
        .map(|p| crate::asks::standard(&if p.starts_with('/') { p.clone() } else { format!("{}/{p}", cwd()) }, true))
        .collect();
    let call = |tool: &str, args: Value| zerod("later", json!({"tool": tool, "args": args, "session": env("ZERO_SESSION")}));
    let version = |item: &Value| item["version"].as_i64().unwrap_or(1);
    match sub {
        "save" => {
            let note = rest.join(" ");
            if note.is_empty() {
                usage();
            }
            let item = call(
                "save",
                json!({"note": note, "artifact": artifact().unwrap_or_default(), "links": flags("link"), "files": attach, "asked": flag("asked").is_some()}),
            );
            println!("zero: saved for later as {}", item["link"].as_str().unwrap_or("?"));
        }
        "edit" | "done" | "open" => {
            let Some(id) = rest.first() else { usage() };
            let mut args = json!({"item": id, "links": flags("link"), "files": attach});
            if let Some(note) = flag("note") {
                args["note"] = json!(note);
            }
            if let Some(text) = artifact() {
                args["artifact"] = json!(text);
            }
            if sub != "edit" {
                args["done"] = json!(sub == "done");
            }
            let item = call("edit", args);
            let done = if item["done"] == true { ", done" } else { "" };
            println!("zero: {} is at version {}{done}", item["link"].as_str().unwrap_or(id), version(&item));
        }
        "view" => {
            let Some(id) = rest.first() else { usage() };
            let mut args = json!({"item": id});
            if let Some(v) = flag("version").and_then(|v| v.parse::<i64>().ok()) {
                args["version"] = json!(v);
            }
            let item = call("view", args);
            let id = item["id"].as_str().unwrap_or("?");
            println!("{}  v{}{}", item["link"].as_str().unwrap_or(id), version(&item), if item["done"] == true { "  (done)" } else { "" });
            println!("{}", text(&item, "note"));
            if let Some(task) = item["task"].as_str() {
                println!("From: {task}{}", item["from"].as_str().map(|f| format!(" ({f})")).unwrap_or_default());
            }
            for link in list_of(&item["links"]) {
                println!("Link: {}", link.as_str().unwrap_or(""));
            }
            for file in list_of(&item["files"]) {
                println!("File: {}", file.as_str().unwrap_or(""));
            }
            if let Some(artifact) = item["artifact"].as_str().filter(|a| !a.is_empty()) {
                println!("\n{artifact}");
            }
        }
        "delete" => {
            let Some(id) = rest.first() else { usage() };
            call("delete", json!({"item": id}));
            println!("zero: deleted {id}");
        }
        "list" => {
            let items = list_of(&call("list", json!({"query": rest.join(" ")})));
            if items.is_empty() {
                println!("zero: nothing saved for later");
            }
            for item in items {
                let done = if item["done"] == true { "done  " } else { "" };
                let task = item["task"].as_str().map(|t| format!("  ({t})")).unwrap_or_default();
                println!("{}  {done}{}{task}", item["id"].as_str().unwrap_or("?"), text(&item, "note"));
            }
        }
        _ => usage(),
    }
    std::process::exit(0)
}

/// --file's text, "-" being stdin.
fn artifact() -> Option<String> {
    let file = flag("file")?;
    if file == "-" {
        let mut input = vec![];
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut input);
        return Some(String::from_utf8_lossy(&input).into_owned());
    }
    Some(std::fs::read_to_string(&file).unwrap_or_else(|_| fail(&format!("zero: can't read {file}"))))
}

pub fn browser() -> ! {
    let Some(name) = positional().first() else { usage() };
    let tool = if name.starts_with("browser_") { name.clone() } else { format!("browser_{name}") };
    let input = positional()[1..].join(" ");
    let args = if input.is_empty() {
        json!({})
    } else {
        serde_json::from_str::<Value>(&input)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| fail("zero: the input is a JSON object, such as '{\"url\": \"example.com\"}'"))
    };
    let result = zerod("browserCall", json!({"session": target_session(), "tool": tool, "args": args}));
    // Each image a file of its own: one answer can have several (browser_compare's, one per browser).
    for (index, part) in list_of(&result["content"]).iter().enumerate() {
        if let Some(text) = part["text"].as_str() {
            println!("{text}");
        }
        if let Some(data) = part["data"].as_str().and_then(base64) {
            let kind = if part["mimeType"] == "image/png" { "png" } else { "jpg" };
            let file = std::env::temp_dir().join(format!("zero-screenshot-{}-{index}.{kind}", (wire::now() * 1000.0) as i64));
            let _ = std::fs::write(&file, data);
            println!("[image: {}]", file.display());
        }
    }
    std::process::exit(0)
}

/// Base64, as Foundation's Data(base64Encoded:) reads it: None for anything else.
fn base64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = vec![];
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().rev().take_while(|c| **c == b'=').count();
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n <<= 6;
            if i < 4 - pad {
                n |= u32::from(value(*c)?);
            }
        }
        out.extend(&n.to_be_bytes()[1..4 - pad]);
    }
    Some(out)
}

pub fn slack() -> ! {
    let Some(method) = positional().first() else { usage() };
    let mut params = serde_json::Map::new();
    for pair in &positional()[1..] {
        let Some((key, value)) = pair.split_once('=') else {
            fail(&format!("zero: Slack's arguments are key=value, such as channel=C0123 (got {pair})"))
        };
        params.insert(key.into(), json!(value));
    }
    let mut args = json!({"method": method, "params": params});
    if let Some(workspace) = flag("workspace") {
        args["workspace"] = json!(workspace);
    }
    if let Some(approval) = flag("approval") {
        args["approval"] = json!(approval);
    }
    print_json(&zerod("slack", json!({"session": target_session(), "args": args})));
    std::process::exit(0)
}

pub fn linear() -> ! {
    let mut query = positional().first().cloned().unwrap_or_else(|| "-".into());
    if query == "-" {
        let mut input = vec![];
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut input);
        query = String::from_utf8_lossy(&input).into_owned();
    }
    let mut args = json!({"query": query});
    if let Some(given) = flag("variables") {
        let variables = serde_json::from_str::<Value>(&given).ok().filter(Value::is_object);
        args["variables"] = variables.unwrap_or_else(|| fail("zero: --variables is a JSON object, such as '{\"id\": \"ENG-123\"}'"));
    }
    if let Some(approval) = flag("approval") {
        args["approval"] = json!(approval);
    }
    print_json(&zerod("linear", json!({"session": target_session(), "args": args})));
    std::process::exit(0)
}

/// `zero mcp add`, a server proposed for the user to approve; `zero mcp list`, the servers there are.
pub fn mcp() -> ! {
    let given = positional();
    if given.first().map(String::as_str) == Some("list") {
        print_json(&zerod("agentAsk", json!({"session": target_session(), "args": {"tool": "mcp_list"}})));
        std::process::exit(0)
    }
    if given.len() < 2 {
        usage();
    }
    let Some(why) = flag("why") else {
        fail("zero mcp add needs --why: say what the server is for, so the user knows what they are adding")
    };
    let run = &given[2..];
    if run.is_empty() == flag("url").is_none() {
        fail("zero mcp add takes a command after -- or a --url, one of them");
    }
    let mut args = json!({"tool": "mcp", "name": given[1], "why": why, "lazy": flag("lazy").is_some(), "env": flags("env"), "headers": flags("header")});
    if let Some(workspaces) = flag("workspaces") {
        args["workspaces"] = json!(workspaces);
    }
    match flag("url") {
        Some(url) => args["url"] = json!(url),
        None => {
            args["command"] = json!(run[0]);
            args["args"] = json!(run[1..]);
        }
    }
    let made = zerod("agentAsk", json!({"session": target_session(), "args": args}));
    let Some(id) = made["id"].as_str() else { fail("zero: Zero made no ask of it") };
    println!("Asked as {id}. End your turn with [zero: asked {id}]; the answer comes to you as a message.");
    std::process::exit(0)
}

pub fn watch() -> ! {
    let given = positional();
    match given.first().map(String::as_str) {
        Some("list") => {
            let watches = list_of(&zerod("watches", json!({"session": target_session()})));
            if watches.is_empty() {
                println!("zero: nothing watched");
            }
            for watch in watches {
                let mut said: Vec<String> =
                    list_of(&watch["alerts"]).iter().filter_map(|a| a.as_str().map(|a| format!("alert \"{a}\""))).collect();
                if let Some(done) = watch["done"].as_str() {
                    said.push(format!("until \"{done}\""));
                }
                if let Some(quiet) = watch["quiet"].as_i64() {
                    said.push(format!("quiet {quiet}m"));
                }
                println!("{}  {}  {}", text(&watch, "id"), text(&watch, "file"), said.join(", "));
            }
        }
        Some("stop") => {
            if given.len() != 2 {
                usage();
            }
            zerod("unwatch", json!({"watch": given[1]}));
            println!("zero: stopped watching");
        }
        _ if flag("file").is_some() => {
            let Some(session) = target_session() else { usage() };
            let path = full_path(&flag("file").unwrap_or_default());
            let quiet = flag("quiet").and_then(|q| q.parse::<i64>().ok());
            let watch = json!({"file": path, "alerts": flags("alert"), "done": flag("until"), "quiet": quiet});
            let id = zerod("watchFile", json!({"session": session, "watch": watch}))["watch"].as_str().unwrap_or("").to_string();
            println!("zero: watching {path} ({id}); this session will be told when it prints what you're watching for");
        }
        _ => {
            let Some(session) = target_session().filter(|_| !given.is_empty()) else { usage() };
            zerod("watch", json!({"session": session, "command": given.join(" ")}));
            println!("zero: watching; this session will be told how it ends");
        }
    }
    std::process::exit(0)
}

pub fn schedule() -> ! {
    let session = target_session();
    let given = positional();
    match given.first().map(String::as_str) {
        Some("list") => {
            let list = list_of(&zerod("schedules", json!({"session": session})));
            if list.is_empty() {
                println!("zero: nothing scheduled");
            }
            for item in list {
                println!("{}  {}  {}", item["id"].as_str().unwrap_or("?"), when(item["at"].as_i64()), text(&item, "text"));
            }
        }
        Some("cancel") => {
            if given.len() != 2 {
                usage();
            }
            zerod("unschedule", json!({"item": given[1]}));
            println!("zero: {} won't wake it", given[1]);
        }
        _ => {
            let Some(session) = session.filter(|_| !given.is_empty()) else { usage() };
            let at = match (flag("at"), flag("in")) {
                (Some(at), _) => clock::at(&at),
                (None, Some(span)) => clock::span(&span).map(|s| wire::now() as i64 + s),
                (None, None) => fail("zero: when? --at 05:12, 05:12Z or 2026-11-05T05:12Z, or --in 90m"),
            };
            let Some(at) = at else { fail("zero: can't read that time: --at 05:12, 05:12Z or 2026-11-05T05:12Z, or --in 90m, 2h, 1d") };
            if (at as f64) <= wire::now() {
                fail("zero: that time has passed");
            }
            let saved = zerod("schedule", json!({"session": session, "at": at, "text": given.join(" ")}));
            println!("zero: scheduled as {} for {}", saved["id"].as_str().unwrap_or("?"), when(saved["at"].as_i64()));
        }
    }
    std::process::exit(0)
}

/// A moment as the user's Mac says it: "1 Dec 2026 at 5:12 (in 2 hours)".
// ponytail: one format, the user's Mac's (day month year, 24-hour); the Swift zero follows each Mac's locale.
fn when(at: Option<i64>) -> String {
    let Some(at) = at else { return "?".into() };
    let local = clock::local(at);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!(
        "{} {} {} at {} ({})",
        local.day,
        MONTHS[local.month as usize - 1],
        local.year,
        clock::short_time(at),
        clock::relative(at - wire::now() as i64)
    )
}

pub fn remind() -> ! {
    let given = positional();
    let minutes = given.first().and_then(|m| m.parse::<i64>().ok());
    let (Some(minutes), Some(session), true) = (minutes, target_session(), given.len() >= 2) else { usage() };
    zerod("remind", json!({"session": session, "minutes": minutes, "text": given[1..].join(" ")}));
    std::process::exit(0)
}

pub fn usage_command() -> ! {
    for row in list_of(&zerod("usage", json!({}))) {
        let usage = &row["usage"];
        let provider = match row["provider"].as_str() {
            Some("codex") => "Codex",
            Some("opencode") => "OpenCode",
            _ => "Claude Code",
        };
        let reset = usage["resetsAt"].as_i64().map(|t| format!(" until {}", clock::short_time(t))).unwrap_or_default();
        let windows: Vec<String> = list_of(&usage["windows"])
            .iter()
            .map(|w| format!("{} {}%", text(w, "name"), (w["used"].as_f64().unwrap_or(0.0) * 100.0).round() as i64))
            .collect();
        let state = if usage["limited"] == true { format!("limited{reset}") } else { "ok".into() };
        println!("{provider}  {state}  {}", windows.join(" · "));
    }
    std::process::exit(0)
}

pub fn mesh() -> ! {
    let mesh = zerod("mesh", json!({}));
    if mesh["on"] != true {
        println!("{MESH_OFF}");
        std::process::exit(0)
    }
    let me = mesh["identity"]["signing"].as_str();
    println!("this Mac: {}", me.unwrap_or("no keys"));
    if let Some(error) = mesh["error"].as_str() {
        println!("not open: {error}");
        std::process::exit(0)
    }
    println!("network: {}", text(&mesh, "network"));
    for member in list_of(&mesh["members"]).iter().filter_map(Value::as_str) {
        println!("  {member}{}", if Some(member) == me { "  (this Mac)" } else { "" });
    }
    std::process::exit(0)
}

/// The mesh off, said so a task doesn't take it for the machines being unreachable: linked ones work without it.
const MESH_OFF: &str =
    "off here (settings: mesh.node). Linked machines don't need it: `zero machines` lists the ones zero spawn --on, send and move reach";

pub fn machines() -> ! {
    let machines = zerod("machines", json!({}));
    // Linked zerod to zerod: what spawn --on, send and move reach, and the machines `zero tasks` names.
    for machine in list_of(&machines["linked"]) {
        let state = match (machine["me"] == true, machine["online"] == true) {
            (true, _) => "this machine",
            (_, true) => "linked, online",
            _ => "linked, offline",
        };
        println!("{}  {}  {state}", text(&machine, "name"), text(&machine, "id"));
    }
    let members = list_of(&machines["members"]);
    if !members.is_empty() {
        println!("mesh:");
    }
    let key = |v: &Value| v.as_str().unwrap_or("").chars().take(16).collect::<String>();
    for member in members {
        let state = if member["me"] == true {
            "this Mac"
        } else if member["linked"] == true {
            "linked"
        } else {
            "not linked"
        };
        println!("  {}  {}…  {state}", member["name"].as_str().unwrap_or("(no name yet)"), key(&member["machine"]));
    }
    for pairing in list_of(&machines["pairings"]) {
        println!("waiting: check code {} with {}…, confirm in Zero", text(&pairing, "check"), key(&pairing["machine"]));
    }
    std::process::exit(0)
}

pub fn open_terminal() -> ! {
    let Some(task) = positional().first().cloned().or_else(target_session) else { fail("zero: open which task? (zero open-terminal ID)") };
    let opened = zerod("openTerminal", json!({"session": task}));
    let Some(pid) = opened["terminal"].as_str() else { fail("zero: zerod opened no terminal") };
    println!("zero: {task} is open in the terminal (process {pid}); exit its CLI there to bring it back to Zero");
    std::process::exit(0)
}

/// Clock times as `zero schedule` reads and says them, in this machine's time zone.
pub(crate) mod clock {
    pub struct Local {
        pub year: i32,
        pub month: i32,
        pub day: i32,
        pub hour: i32,
        pub minute: i32,
    }

    pub fn local(at: i64) -> Local {
        let (year, month, day, hour, minute) = crate::sys::local(at);
        Local { year, month, day, hour, minute }
    }

    /// "5:12", "17:40".
    pub fn short_time(at: i64) -> String {
        let l = local(at);
        format!("{}:{:02}", l.hour, l.minute)
    }

    /// "in 2 hours", "tomorrow", "5 minutes ago": the largest unit, as RelativeDateTimeFormatter's named style says it.
    pub fn relative(seconds: i64) -> String {
        let units = [
            (86400 * 365, "year"),
            (86400 * 30, "month"),
            (86400 * 7, "week"),
            (86400, "day"),
            (3600, "hour"),
            (60, "minute"),
            (1, "second"),
        ];
        let (size, unit) = units.iter().find(|(size, _)| seconds.abs() >= *size).copied().unwrap_or((1, "second"));
        let n = seconds.abs() / size;
        match (unit, n, seconds >= 0) {
            ("second", 0, _) => "now".into(),
            ("day", 1, true) => "tomorrow".into(),
            ("day", 1, false) => "yesterday".into(),
            (unit, 1, true) => format!("next {unit}")
                .replace("next hour", "in 1 hour")
                .replace("next minute", "in 1 minute")
                .replace("next second", "in 1 second"),
            (unit, 1, false) => format!("last {unit}")
                .replace("last hour", "1 hour ago")
                .replace("last minute", "1 minute ago")
                .replace("last second", "1 second ago"),
            (unit, n, true) => format!("in {n} {unit}s"),
            (unit, n, false) => format!("{n} {unit}s ago"),
        }
    }

    /// "05:12" (the next time this clock says it), "05:12Z" or "05:12 UTC", or "2026-11-05T05:12Z" (seconds optional).
    pub fn at(text: &str) -> Option<i64> {
        let text = text.trim();
        if let Some(stamp) = iso(text) {
            return Some(stamp);
        }
        let utc = text.ends_with('Z') || text.to_uppercase().ends_with(" UTC");
        let clock = text.to_uppercase().replace(" UTC", "").replace('Z', "");
        let parts: Vec<i64> = clock.split(':').filter_map(|p| p.parse().ok()).collect();
        let [hour, minute] = parts[..] else { return None };
        if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
            return None;
        }
        let now = super::wire::now() as i64;
        // The next time the clock says it: today, or tomorrow if that's gone.
        let midnight = if utc {
            now - now.rem_euclid(86400)
        } else {
            let l = local(now);
            now - i64::from(l.hour) * 3600 - i64::from(l.minute) * 60 - now.rem_euclid(60)
        };
        let today = midnight + hour * 3600 + minute * 60;
        Some(if today > now { today } else { today + 86400 })
    }

    /// "2026-11-05T05:12Z" or with seconds, as seconds since 1970.
    fn iso(text: &str) -> Option<i64> {
        let text = text.strip_suffix('Z')?;
        let (date, time) = text.split_once('T')?;
        let d: Vec<i64> = date.split('-').map(|p| p.parse().ok()).collect::<Option<_>>()?;
        let t: Vec<i64> = time.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
        let ([y, m, day], [hh, mm, rest @ ..]) = (&d[..], &t[..]) else { return None };
        let ss = rest.first().copied().unwrap_or(0);
        let (y, m) = if *m <= 2 { (y - 1, m + 9) } else { (*y, m - 3) };
        let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + day - 719_469;
        Some(days * 86400 + hh * 3600 + mm * 60 + ss)
    }

    /// "90m", "2h", "1d", "1h30m": seconds.
    pub fn span(text: &str) -> Option<i64> {
        let (mut seconds, mut number) = (0, String::new());
        for c in text.to_lowercase().chars().filter(|c| *c != ' ') {
            if c.is_ascii_digit() {
                number.push(c);
                continue;
            }
            let unit = match c {
                's' => 1,
                'm' => 60,
                'h' => 3600,
                'd' => 86400,
                _ => return None,
            };
            seconds += number.parse::<i64>().ok()? * unit;
            number.clear();
        }
        (number.is_empty() && seconds > 0).then_some(seconds)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn times_read_as_the_usage_says() {
            assert_eq!(super::iso("2026-11-05T05:12Z"), Some(1_793_855_520));
            assert_eq!(super::iso("2026-11-05T05:12:30Z"), Some(1_793_855_550));
            assert_eq!(super::span("1h30m"), Some(5400));
            assert_eq!(super::span("90"), None);
            assert_eq!(super::relative(7200), "in 2 hours");
            assert_eq!(super::relative(-60), "1 minute ago");
        }
    }
}

/// `zero video`: a video as frames an agent can read, cut by ffmpeg (the Swift `zero` uses AVFoundation, the Mac's
/// alone): the same times, names and lines as it.
pub fn video() -> ! {
    let Some(given) = positional().first() else { usage() };
    let expanded = crate::asks::expand_tilde(given);
    let video = if expanded.starts_with('/') { expanded } else { format!("{}/{expanded}", cwd()) };
    let path = std::path::Path::new(&video);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !path.is_file() {
        fail(&format!("zero: no video at {video}"))
    }
    let probed = ffmpeg_tool("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .arg("stream=width,height,r_frame_rate:stream_side_data=rotation:format=duration")
        .args(["-of", "json"])
        .arg(&video)
        .output();
    let probed = match probed {
        Err(_) => fail("zero: video needs ffmpeg (brew install ffmpeg, or your system's package)"),
        Ok(out) => serde_json::from_slice::<Value>(&out.stdout).unwrap_or_default(),
    };
    let stream = &probed["streams"][0];
    let (Some(width), Some(height)) = (stream["width"].as_i64(), stream["height"].as_i64()) else {
        fail(&format!("zero: {name} has no video in it"))
    };
    let turned = stream["side_data_list"].as_array().into_iter().flatten().any(|d| d["rotation"].as_i64().is_some_and(|r| r.abs() == 90));
    let (width, height) = if turned { (height, width) } else { (width, height) };
    let seconds = probed["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.0);
    let fps = stream["r_frame_rate"]
        .as_str()
        .and_then(|r| r.split_once('/'))
        .and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?));
    let number = |key: &str| flag(key).and_then(|v| v.trim().parse::<f64>().ok());
    let times: Vec<f64> = if let Some(at) = flag("at") {
        at.split(',').filter_map(|t| t.trim().parse::<f64>().ok()).filter(|t| (0.0..=seconds).contains(t)).collect()
    } else if let Some(step) = number("every") {
        let (start, end) = (number("from").unwrap_or(0.0).max(0.0), number("to").unwrap_or(seconds).min(seconds));
        let times: Vec<f64> = match step > 0.0 {
            true => (0..).map(|i| start + f64::from(i) * step).take_while(|t| *t <= end).collect(),
            false => vec![],
        };
        if times.len() > 600 {
            fail(&format!("zero: that's {} frames; take a shorter stretch, or a larger --every", times.len()))
        }
        times
    } else {
        let count = number("frames").unwrap_or(12.0) as i32;
        match count > 0 && seconds > 0.0 {
            true => (0..count).map(|i| seconds * (f64::from(i) + 0.5) / f64::from(count)).collect(),
            false => vec![],
        }
    };
    let out = match flag("out") {
        Some(out) => {
            let out = crate::asks::expand_tilde(&out);
            if out.starts_with('/') { out } else { format!("{}/{out}", cwd()) }
        }
        None => {
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            wire::agent_dir().join(format!("video/{stem}-{now}")).to_string_lossy().into_owned()
        }
    };
    if let Err(error) = std::fs::create_dir_all(&out) {
        fail(&format!("zero: {error}"))
    }
    println!("{name}: {} long, {width}×{height}, {:.0} fps", stamp(seconds), fps.unwrap_or(0.0));
    for at in times {
        let file = format!("{}/frame-{at:08.3}.jpg", out.trim_end_matches('/'));
        // A frame of that name from an earlier run would read as cut.
        let _ = std::fs::remove_file(&file);
        let cut = ffmpeg_tool("ffmpeg")
            .args(["-v", "error", "-nostdin", "-y", "-ss", &at.to_string(), "-i", &video, "-frames:v", "1"])
            .args(["-vf", "scale='min(1600,iw)':'min(1600,ih)':force_original_aspect_ratio=decrease", "-q:v", "3", &file])
            .output();
        let made = std::path::Path::new(&file).exists();
        match cut {
            Err(_) => fail("zero: video needs ffmpeg (brew install ffmpeg, or your system's package)"),
            // A time after the last frame (the very end, or a stride landing on it) has none to cut: left out.
            Ok(_) if !made && at > seconds - 1.0 / fps.filter(|f| *f > 0.0).unwrap_or(1.0) => {}
            Ok(cut) if !cut.status.success() || !made => fail(&format!("zero: {}", String::from_utf8_lossy(&cut.stderr).trim())),
            Ok(_) => println!("{}  {file}", stamp(at)),
        }
    }
    std::process::exit(0)
}

/// ffprobe or ffmpeg, with nothing read from stdin.
fn ffmpeg_tool(name: &str) -> std::process::Command {
    let mut command = std::process::Command::new(name);
    command.stdin(std::process::Stdio::null());
    command
}

/// 1:05.250
fn stamp(seconds: f64) -> String {
    format!("{}:{:06.3}", (seconds as i64) / 60, seconds % 60.0)
}

/// `zero login`: a one-time code, as `gh auth login` gives one (zerod's `loginCode`: it registered the code's hash
/// with the account server), shown to the caller alone and copied where it can be; the page that takes it opened on
/// Enter at a screen of the machine's own, else named to open on any computer. Then the wait (`loginWait`), and what
/// the machine has once the page is done. `--link` and `--qr` give the one-time link instead, as does a zerod from
/// before the code, and an account server that refused it.
pub fn login() -> ! {
    if flag("link").is_some() || flag("qr").is_some() {
        login_link()
    }
    let given = match crate::wire::Zerod::open().try_call("loginCode", json!({})) {
        Ok(given) => given,
        Err(e) if e.starts_with("Unknown op") || e.contains("isn't one of the agents' ops") => login_link(),
        // The account server refused the code, or the console can't reach this machine's relay: the link.
        Err(e) if e.contains("account server") || e.contains("isn't Zero's own") => {
            eprintln!("zero: {e}\nzero: a one-time link instead:");
            login_link()
        }
        Err(e) => fail(&format!("zero: {e}")),
    };
    let code = text(&given, "code");
    let url = text(&given, "url");
    let shown = format!("{}-{}", &code[..code.len().min(4)], &code[code.len().min(4)..]);
    let screen = at_a_screen();
    let copied = if screen && cfg!(target_os = "macos") { piped("pbcopy", &shown) } else { osc52(&shown) };
    println!("First, copy your one-time code: {shown}{}", if copied { " (copied)" } else { "" });
    if screen {
        println!("Press Enter to open {}…", url.trim_start_matches("https://"));
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).is_ok_and(|n| n > 0) {
            opened(&url);
        }
    } else {
        println!("Then open {url} in a browser on any computer and enter it. It works once, for 5 minutes.");
    }
    if given["allow"] == true {
        println!("A browser that pairs with it waits for the user's Allow in Zero: this machine has an account or sign-ins.");
    }
    println!("Waiting for a browser to pair…");
    let came = zerod("loginWait", json!({"args": {"code": code}}));
    let names = |key: &str| came[key].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
    println!("{} paired with this machine.", text(&came, "paired"));
    if let Some(account) = came["account"].as_str() {
        println!("It's in the Zero account {account}.");
    }
    match names("linked") {
        none if none.is_empty() => println!("Linked to no other machine."),
        linked => println!("Linked to: {linked}."),
    }
    match names("signins") {
        none if none.is_empty() => println!("No sign-ins came."),
        signins => println!("Sign-ins that came: {signins}."),
    }
    std::process::exit(0)
}

/// `text` written to `program`'s stdin (pbcopy): whether it took it.
fn piped(program: &str, text: &str) -> bool {
    use std::io::Write;
    let quiet = std::process::Stdio::null;
    let Ok(mut child) = std::process::Command::new(program).stdin(std::process::Stdio::piped()).stdout(quiet()).stderr(quiet()).spawn()
    else {
        return false;
    };
    let wrote = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
    child.wait().is_ok_and(|s| s.success()) && wrote
}

/// `text` put on the clipboard of the terminal this prints to (OSC 52, which reaches the user's own over ssh), when
/// it prints to one: a task's output never carries it.
fn osc52(text: &str) -> bool {
    use std::io::IsTerminal;
    if !std::io::stdout().is_terminal() || env("ZERO_SESSION").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    const SYMBOLS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::new();
    for chunk in text.as_bytes().chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            encoded.push(if i <= chunk.len() { SYMBOLS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    print!("\x1b]52;c;{encoded}\x07");
    true
}

/// `zero login --link`: a one-time link that pairs a browser with this machine (zerod's, once, for 5 minutes), shown
/// to the caller alone: opened in the default browser where this runs at a screen of the machine's own, else printed
/// to open on any computer; `--qr` prints it as a QR code too, for a phone's camera. With the short code the console
/// shows beside it, against phishing.
fn login_link() -> ! {
    let given = zerod("login", json!({}));
    let check = text(&given, "check");
    // A relay other than Zero's own: the hosted console can't reach it, so the pair link itself, never opened.
    let hosted = given["console"].as_str();
    let link = hosted.map_or_else(|| text(&given, "link"), String::from);
    let qr = flag("qr").is_some();
    if hosted.is_some() && !qr && at_a_screen() && opened(&link) {
        println!("zero: opened Zero's console in your browser to pair it with this machine (the link works once, for 5 minutes)");
        println!("zero: check that the console shows {check}");
        std::process::exit(0)
    }
    if qr {
        use qrcode::render::unicode::Dense1x2;
        let code = qrcode::QrCode::new(&link).unwrap_or_else(|e| fail(&format!("zero: no QR code for the link: {e}")));
        // Light modules filled, as qrencode's UTF8 draws them: a dark terminal shows dark modules on light.
        println!("{}", code.render::<Dense1x2>().dark_color(Dense1x2::Light).light_color(Dense1x2::Dark).build());
    }
    match hosted {
        Some(_) => println!("Open this link in a browser on any computer to pair it with this machine:\n{link}"),
        None => println!("Pair a browser with this machine with this link, in a page that reaches its relay:\n{link}"),
    }
    let page = if hosted.is_some() { "the console" } else { "the page" };
    println!("It works once, for 5 minutes. Check that {page} shows {check}.");
    if given["allow"] == true {
        println!("A browser that pairs with it waits for the user's Allow in Zero: this machine has an account or sign-ins.");
    }
    std::process::exit(0)
}

/// Whether this runs where the machine's own screen is: not over ssh, and off macOS a display to open a browser on.
/// A task's `zero login` never opens the user's browser: the link is its caller's, printed.
fn at_a_screen() -> bool {
    let ssh = ["SSH_CONNECTION", "SSH_TTY", "ZERO_SESSION"].iter().any(|name| env(name).is_some_and(|v| !v.is_empty()));
    let display = cfg!(target_os = "macos") || ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|name| env(name).is_some_and(|v| !v.is_empty()));
    !ssh && display && cfg!(unix)
}

/// The link opened in the default browser, by the system's opener.
fn opened(link: &str) -> bool {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let quiet = std::process::Stdio::null;
    std::process::Command::new(opener).arg(link).stdout(quiet()).stderr(quiet()).status().is_ok_and(|s| s.success())
}
