//! The `zero` command, one test per command: run against a test Zero (both sockets, recording every line and answering
//! as zerod does), what it sends and what it prints are checked. Where the Swift `zero` is at hand (ZERO_SWIFT_BIN, the
//! folder with its zero and zero-full), the same input is run through it too and must give the same.

#![cfg(unix)]
//! Unix only for now: the test Zero listens on Unix sockets (plan-windows.md, (a2) brings it over).

#[path = "../../zerod/tests/integration/common/temp.rs"]
mod temp;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

/// What the test Zero answers a request with: the lines it writes back, given which socket ("asks" or "zerod").
type Answer = Arc<dyn Fn(&str, &Value) -> Vec<Value> + Send + Sync>;

/// A test Zero: zero.sock and zerod.sock in a folder of its own, its HOME beside them.
struct Zero {
    dir: PathBuf,
    seen: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Zero {
    fn new(name: &str, answer: impl Fn(&str, &Value) -> Vec<Value> + Send + Sync + 'static) -> Zero {
        let dir = temp::root().join(format!("cli-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::create_dir_all(dir.join("cwd")).unwrap();
        let seen = Arc::new(Mutex::new(vec![]));
        let answer: Answer = Arc::new(answer);
        for socket in ["asks", "zerod"] {
            let listener = UnixListener::bind(dir.join(format!("{socket}.sock"))).unwrap();
            let (seen, answer) = (seen.clone(), answer.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (seen, answer) = (seen.clone(), answer.clone());
                    std::thread::spawn(move || {
                        let mut writer = stream.try_clone().unwrap();
                        for line in BufReader::new(stream).lines().map_while(Result::ok) {
                            let request: Value = serde_json::from_str(&line).unwrap_or(Value::String(line));
                            seen.lock().unwrap().push((socket.to_string(), request.clone()));
                            for reply in answer(socket, &request) {
                                // "<close>": the connection ends there, as zerod's does when it stops.
                                if reply == "<close>" {
                                    let _ = writer.shutdown(std::net::Shutdown::Both);
                                    return;
                                }
                                let _ = writer.write_all(format!("{reply}\n").as_bytes());
                            }
                        }
                    });
                }
            });
        }
        Zero { dir, seen }
    }

    /// The Rust `zero`, then the Swift one where it's at hand, given the same: what each did, which must be the same.
    /// ZERO_TEST_BIN runs another `zero` in its place: the Swift one, to check what these tests expect.
    fn run(&self, args: &[&str], env: &[(&str, &str)], stdin: &str) -> Ran {
        let program = std::env::var_os("ZERO_TEST_BIN").map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_zero")), PathBuf::from);
        let mut ran = self.run_with(&program, args, env, stdin);
        match std::env::var_os("ZERO_SWIFT_BIN") {
            Some(folder) => {
                let swift = self.run_with(&PathBuf::from(folder).join("zero"), args, env, stdin);
                // Foundation writes a JSON object's keys in no set order: such output is compared as JSON.
                let json = |text: &str| serde_json::from_str::<Value>(text).ok();
                if ran.stdout != swift.stdout && json(&ran.stdout).is_some() && json(&ran.stdout) == json(&swift.stdout) {
                    ran.stdout.clone_from(&swift.stdout);
                }
                assert_eq!(ran, swift, "the Rust zero against the Swift one, for {args:?}");
            }
            None => eprintln!("zero {args:?}: not compared with the Swift zero (ZERO_SWIFT_BIN isn't set)"),
        }
        // The test's folder, by its real path or the one a link gives (macOS's /var is /private/var), is "<dir>".
        let real = std::fs::canonicalize(&self.dir).unwrap();
        for (_, request) in &mut ran.sent {
            let text = request.to_string().replace(&*real.to_string_lossy(), "<dir>").replace(&*self.dir.to_string_lossy(), "<dir>");
            *request = serde_json::from_str(&text).unwrap();
        }
        ran
    }

    fn run_with(&self, program: &Path, args: &[&str], env: &[(&str, &str)], stdin: &str) -> Ran {
        self.seen.lock().unwrap().clear();
        let mut child = Command::new(program)
            .args(args)
            .env_clear()
            .env("HOME", self.dir.join("home"))
            .env("ZERO_SOCKET", self.dir.join("asks.sock"))
            .env("ZERO_DAEMON", self.dir.join("zerod.sock"))
            .envs(env.iter().copied())
            .current_dir(self.dir.join("cwd"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        // A run that waits on an answer it never gets (one it can't read, say) fails here rather than holding the test.
        let read = |mut from: Box<dyn std::io::Read + Send>| {
            std::thread::spawn(move || {
                let mut bytes = vec![];
                let _ = from.read_to_end(&mut bytes);
                bytes
            })
        };
        let (stdout, stderr) = (read(Box::new(child.stdout.take().unwrap())), read(Box::new(child.stderr.take().unwrap())));
        let started = std::time::Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if started.elapsed().as_secs() > 20 {
                let _ = child.kill();
                panic!("{} {args:?} ran over 20 seconds", program.display());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let output = std::process::Output { status, stdout: stdout.join().unwrap(), stderr: stderr.join().unwrap() };
        // The test Zero records a line as it reads it: a moment for the last to land.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let sent = self.seen.lock().unwrap().iter().map(|(socket, request)| (socket.clone(), normal(request.clone()))).collect();
        Ran {
            sent,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            code: output.status.code(),
        }
    }

    fn path(&self, relative: &str) -> String {
        self.dir.join(relative).to_string_lossy().into_owned()
    }
}

#[derive(Debug, PartialEq)]
struct Ran {
    sent: Vec<(String, Value)>,
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

/// A request with what differs from run to run made the same: an ask's random id, its times (its expiry kept as
/// seconds after it was made), this machine's name and the caller's pid.
fn normal(mut request: Value) -> Value {
    if let Some(ask) = request.get_mut("ask").and_then(Value::as_object_mut) {
        if ask.contains_key("id") {
            ask.insert("id".into(), json!("<id>"));
        }
        let time = |key: &str| ask.get(key).and_then(Value::as_str).map(seconds);
        if let (Some(made), Some(ends)) = (time("createdAt"), time("expiresAt")) {
            ask.insert("createdAt".into(), json!("<now>"));
            ask.insert("expiresAt".into(), json!(format!("<now+{}>", ends - made)));
        }
        if let Some(agent) = ask.get_mut("agent").and_then(Value::as_object_mut) {
            agent.insert("host".into(), json!("<host>"));
            if agent["name"].as_str().is_some_and(|n| n.starts_with("shell-")) {
                agent.insert("name".into(), json!("shell-<ppid>"));
            }
        }
    }
    request
}

/// "2026-12-01T00:28:05Z" as seconds since 1970.
fn seconds(iso: &str) -> i64 {
    let n = |range: std::ops::Range<usize>| iso[range].parse::<i64>().unwrap();
    let (y, m, d) = (n(0..4), n(5..7), n(8..10));
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 719_469;
    days * 86400 + n(11..13) * 3600 + n(14..16) * 60 + n(17..19)
}

/// An ask as the test Zero receives it, normalised: `fields` over the parts every ask has.
fn ask(kind: &str, title: &str, body: &str, expires: i64, agent: Value, fields: Value) -> Value {
    let mut ask = json!({
        "id": "<id>", "kind": kind, "title": title, "body": body, "options": [], "agent": agent, "createdAt": "<now>",
        "expiresAt": format!("<now+{expires}>"), "state": "waiting", "output": "",
    });
    ask.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    ask
}

/// The agent an ask is from, run from a shell in the test's folder.
fn shell() -> Value {
    json!({"name": "shell-<ppid>", "host": "<host>", "cwd": "<dir>/cwd"})
}

/// An agent of zerod's session `id`.
fn session(id: &str) -> Value {
    json!({"name": "zerod-s1", "host": "<host>", "cwd": "<dir>/cwd", "runtime": "zerod", "ref": id})
}

fn created(_: &str, request: &Value) -> Vec<Value> {
    match request["op"].as_str() {
        Some("create" | "prompt") => vec![json!({"op": "created", "id": "abc234", "message": "zero"})],
        _ => vec![],
    }
}

fn ok(_: &str, request: &Value) -> Vec<Value> {
    vec![json!({"id": request["id"], "ok": true, "result": null})]
}

const AGENT: [(&str, &str); 2] = [("ZERO_AGENT", "zerod-s1"), ("ZERO_SESSION", "01a2000000000001")];

#[test]
fn note_says_where_the_agent_is_without_waiting() {
    let zero = Zero::new("note", created);
    let ran = zero.run(&["note", "tests pass", "--waiting", "--needs", "merge it"], &AGENT, "");
    let note = ask("note", "Update", "tests pass", 3600, session("01a2000000000001"), json!({"status": "waiting", "needs": "merge it"}));
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "create", "ask": note, "wait": false}))]);
    assert_eq!((ran.stdout.as_str(), ran.stderr.as_str(), ran.code), ("", "", Some(0)));

    let ran = zero.run(&["note", "shipped", "--merged", "--ticket", "T-1"], &[], "");
    let mut agent = shell();
    agent["ticket"] = json!("T-1");
    let note = ask("note", "T-1", "shipped", 3600, agent, json!({"status": "completed"}));
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "create", "ask": note, "wait": false}))]);
    assert_eq!(ran.stderr, "zero: a note's --done doesn't mark the task done; zero done does (it asks you to confirm)\n");
}

#[test]
fn note_without_zero_or_with_too_long_needs_fails_saying_why() {
    let zero = Zero::new("note-fails", created);
    let ran = zero.run(&["note", "x", "--needs", &"a".repeat(281)], &[], "");
    assert_eq!(ran.code, Some(1));
    assert!(ran.stderr.starts_with("zero: keep --needs to two or three plain sentences (280 characters; this is 281)"), "{}", ran.stderr);
    let ran = zero.run(&["note", "x"], &[("ZERO_SOCKET", &zero.path("none.sock"))], "");
    let message = format!("zero: Zero.app is not running (connect {}: No such file or directory)\n", zero.path("none.sock"));
    assert_eq!((ran.stderr, ran.code), (message, Some(1)));
}

#[test]
fn done_is_refused_then_marked_with_its_token_or_asked() {
    let zero = Zero::new("done", |_, request| {
        vec![match (request["id"].as_str(), request["text"].as_str()) {
            (Some("tok"), _) => json!({"op": "marked"}),
            (_, Some("ask")) => json!({"op": "created", "id": "q2w3e4"}),
            _ => json!({"op": "notDone", "message": "Done means merged and deployed. Token: tok"}),
        }]
    });
    let said = ask("note", "Update", "all merged", 3600, session("01a2000000000001"), json!({}));
    let ran = zero.run(&["done", "all merged"], &AGENT, "");
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "done", "ask": said}))]);
    assert_eq!((ran.stdout.as_str(), ran.code), ("Done means merged and deployed. Token: tok\n", Some(1)));
    let ran = zero.run(&["done", "all merged", "--confirm", "tok"], &AGENT, "");
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "done", "ask": said, "id": "tok"}))]);
    assert_eq!((ran.stdout.as_str(), ran.code), ("Marked done. End your turn with [zero: done].\n", Some(0)));
    let ran = zero.run(&["done", "all merged", "--ask"], &AGENT, "");
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "done", "ask": said, "text": "ask"}))]);
    assert_eq!(ran.stdout, "Asked as q2w3e4. End your turn with [zero: asked q2w3e4].\n");
    let ran = zero.run(&["done", "x", "--needs", "merge"], &AGENT, "");
    assert_eq!(
        (ran.stderr.as_str(), ran.code),
        ("zero: a step left to the user isn't done: zero note \"what's done\" --needs \"their step\" shows Over to you\n", Some(1))
    );
}

#[test]
fn withdraw_takes_an_ask_back() {
    let zero = Zero::new("withdraw", |_, _| vec![json!({"op": "withdrawn"})]);
    let ran = zero.run(&["withdraw", "abc234", "--reason", "fixed it"], &AGENT, "");
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "withdraw", "id": "abc234", "text": "fixed it"}))]);
    assert_eq!((ran.stdout.as_str(), ran.stderr.as_str(), ran.code), ("", "", Some(0)));
}

#[test]
fn status_prints_an_asks_state_and_answer() {
    let zero = Zero::new("status", |_, request| {
        vec![match request["id"].as_str() {
            Some("abc234") => json!({"op": "ask", "ask": {
                "id": "abc234", "kind": "choice", "title": "Ship?", "body": "", "options": ["Yes", "No"],
                "agent": {"name": "a", "host": "h"}, "createdAt": "2026-12-01T00:00:00Z", "expiresAt": "2026-12-01T01:00:00Z",
                "state": "answered", "answer": "Yes", "output": "",
            }}),
            _ => json!({"op": "error", "message": "no ask nope"}),
        }]
    });
    let ran = zero.run(&["status", "abc234"], &[], "");
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "status", "id": "abc234"}))]);
    assert_eq!((ran.stdout.as_str(), ran.code), ("answered Yes\n", Some(0)));
    let ran = zero.run(&["status", "nope"], &[], "");
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: no ask nope\n", Some(1)));
}

/// Claude Code's UserPromptSubmit hook input.
fn hook(prompt: &str) -> String {
    json!({"prompt": prompt, "session_id": "c0ffee", "hook_event_name": "UserPromptSubmit"}).to_string()
}

#[test]
fn prompt_tells_who_sent_the_prompt_and_keeps_it_for_the_stop_hook() {
    let zero = Zero::new("prompt", |_, request| {
        let from = if request["ask"]["body"] == "hello" { "human" } else { "zero" };
        vec![json!({"op": "created", "message": from})]
    });
    let presence = zero.dir.join("presence/c0ffee");
    let ran = zero.run(&["prompt"], &[], &hook("  hello\n"));
    let mut agent = shell();
    agent["session"] = json!("c0ffee");
    let message = ask("message", "Prompt", "hello", 3600, agent, json!({}));
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "prompt", "ask": message}))]);
    let context = "The user typed this in the terminal and is at the keyboard: answer them here in the chat. This turn needs no Zero note and no [zero: …] ending, and anything you'd ask them, ask here.";
    let reply: Value = serde_json::from_str(&ran.stdout).unwrap();
    assert_eq!(reply, json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": context}}));
    assert!(std::fs::read_to_string(&presence).unwrap().starts_with("human "));

    // Zero's word within ten minutes of the user's typing stays theirs, and asks nothing.
    let ran = zero.run(&["prompt"], &[], &hook("The user answered your ask abc234: Yes"));
    assert!(ran.sent.is_empty());
    assert_eq!(serde_json::from_str::<Value>(&ran.stdout).unwrap()["hookSpecificOutput"]["additionalContext"], context);

    // A brief makes it a worker's, from then on.
    let ran = zero.run(&["prompt"], &[], &hook("Read build/BRIEF-linux.md and do it"));
    assert!(
        serde_json::from_str::<Value>(&ran.stdout).unwrap()["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .starts_with("You were started from a brief")
    );
    assert!(std::fs::read_to_string(&presence).unwrap().starts_with("worker "));

    // Zero's own message: nothing to add.
    std::fs::remove_file(&presence).unwrap();
    let ran = zero.run(&["prompt"], &[], &hook("from the inbox"));
    assert_eq!((ran.stdout.as_str(), ran.code), ("", Some(0)));
    assert!(std::fs::read_to_string(&presence).unwrap().starts_with("zero "));
}

#[test]
fn issue_sets_a_row_of_the_board() {
    let zero = Zero::new("issue", ok);
    let ran = zero.run(&["issue", "T-1", "over", "PR", "open", "--pr", "https://x/1", "--field", "Merge risk=Low"], &AGENT, "");
    let request = json!({"op": "issue", "id": 1, "session": "01a2000000000001", "ticket": "T-1", "state": "over", "text": "PR open",
        "pr": "https://x/1", "fields": ["Merge risk=Low"]});
    assert_eq!(ran.sent, [("zerod".into(), request)]);
    assert_eq!((ran.stdout.as_str(), ran.stderr.as_str(), ran.code), ("", "", Some(0)));
    let ran = zero.run(&["issue", "T-1"], &AGENT, "");
    assert!(ran.stderr.starts_with("zero: which issue, and who has it?"));
}

#[test]
fn send_from_a_task_is_that_tasks_and_said_when_held() {
    let zero = Zero::new("send", |_, request| {
        let result = if request["op"] == "notify" { json!({"held": "until it's unpaused"}) } else { Value::Null };
        vec![json!({"id": request["id"], "ok": true, "result": result})]
    });
    let ran = zero.run(&["send", "01a2000000000002", "look", "here"], &AGENT, "");
    let request = json!({"op": "notify", "id": 1, "session": "01a2000000000002", "text": "look here", "from": "01a2000000000001"});
    assert_eq!(ran.sent, [("zerod".into(), request)]);
    assert_eq!(ran.stdout, "held: 01a2000000000002 until it's unpaused\n");
    let ran = zero.run(&["send", "01a2000000000002", "hi"], &[], "");
    let request = json!({"op": "send", "id": 1, "session": "01a2000000000002", "text": "hi", "images": []});
    assert_eq!(ran.sent, [("zerod".into(), request)]);
}

#[test]
fn a_zerod_refusal_is_said_in_its_words() {
    let zero = Zero::new("refused", |_, request| vec![json!({"id": request["id"], "ok": false, "error": "No session nope"})]);
    let ran = zero.run(&["send", "nope", "hi"], &[], "");
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: No session nope\n", Some(1)));
    let ran = zero.run(&["send", "nope", "hi"], &[("ZERO_DAEMON", &zero.path("none.sock"))], "");
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: Zero's daemon isn't running (open Zero)\n", Some(1)));
}

#[test]
fn ask_waits_for_the_answer_and_exits_as_it_ended() {
    let zero = Zero::new("ask", |_, request| {
        let asked = &request["ask"];
        let done = |state: &str, answer: &str| {
            let mut ask = asked.clone();
            ask["state"] = json!(state);
            ask["answer"] = json!(answer);
            json!({"op": "done", "ask": ask})
        };
        match asked["title"].as_str() {
            Some("Ship it?") => vec![json!({"op": "created", "id": "abc234"}), done("answered", "Yes")],
            Some("Drop it?") => vec![json!({"op": "created", "id": "abc234"}), done("declined", "Something else: keep it")],
            Some("Late?") => vec![json!({"op": "created", "id": "abc234"}), done("expired", "")],
            _ => vec![json!({"op": "error", "message": "--about #nope isn't a heading of yours"})],
        }
    });
    let ran = zero.run(
        &[
            "ask",
            "Ship it?",
            "--option",
            "Yes",
            "--option",
            "No",
            "--body",
            "CI is green.",
            "--why",
            "it's tested",
            "--block",
            "--about",
            "#plan",
            "--ttl",
            "30",
        ],
        &AGENT,
        "",
    );
    let fields = json!({"options": ["Yes", "No"], "detail": "CI is green.", "why": "it's tested", "blocks": true,
        "about": {"item": "", "anchor": "#plan", "title": "", "text": ""}});
    let expected = ask("choice", "Ship it?", "", 1800, session("01a2000000000001"), fields);
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "create", "ask": expected, "wait": true}))]);
    assert_eq!((ran.stdout.as_str(), ran.stderr.as_str(), ran.code), ("Yes\n", "zero: waiting on ask abc234\n", Some(0)));

    let ran = zero.run(&["ask", "Drop it?", "--option", "Yes", "--option", "Something else…"], &AGENT, "");
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: waiting on ask abc234\ndeclined: keep it\n", Some(2)));
    let ran = zero.run(&["ask", "Late?", "--ttl", "1"], &AGENT, "");
    assert_eq!(ran.code, Some(3));
    let ran = zero.run(&["ask", "Where?", "--about", "#nope", "--async"], &AGENT, "");
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: --about #nope isn't a heading of yours\n", Some(1)));
    let ran = zero.run(&["ask", "Pick (a) one or (b) two"], &AGENT, "");
    assert!(ran.stderr.starts_with("zero: put the choices in --option"));
    assert!(ran.sent.is_empty());
}

/// A worker's ask, given to its lead: zerod's words printed, nothing waited on.
#[test]
fn a_workers_ask_passed_to_its_lead_says_so() {
    let zero = Zero::new("ask-passed", |_, _| vec![json!({"op": "passed", "message": "Zero gave this to your lead."})]);
    let ran = zero.run(&["run", "make bench", "--why", "To time it."], &[], "");
    assert_eq!((ran.stdout.as_str(), ran.code), ("Zero gave this to your lead.\n", Some(5)), "nothing ran");
}

#[test]
fn ask_async_prints_the_id_and_returns() {
    let zero = Zero::new("ask-async", created);
    let image = zero.dir.join("cwd/shot.png");
    std::fs::write(&image, b"png").unwrap();
    let ran = zero.run(&["ask", "Which one?", "--title", "Layout", "--image", "./shot.png|before", "--async"], &[], "");
    let fields = json!({"images": [{"path": "<dir>/cwd/shot.png", "caption": "before"}]});
    let expected = ask("question", "Layout", "Which one?", 0, shell(), fields);
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "create", "ask": expected, "wait": false}))]);
    assert_eq!((ran.stdout.as_str(), ran.code), ("abc234\n", Some(0)));
}

#[test]
fn spawn_starts_a_worker_of_this_task_or_a_new_task_outside_one() {
    let zero = Zero::new("spawn", |_, request| {
        let result = if request["op"] == "label" { Value::Null } else { json!({"session": "01a2000000000009"}) };
        vec![json!({"id": request["id"], "ok": true, "result": result})]
    });
    std::fs::write(zero.dir.join("cwd/BRIEF.md"), "do it").unwrap();
    let ran = zero.run(&["spawn", "--brief", "BRIEF.md", "--loop", "issue", "T-1", "--provider", "codex", "--lead"], &AGENT, "");
    let request = json!({"op": "spawn", "id": 1, "session": "01a2000000000001", "provider": "codex", "own": true,
        "prompt": "Read <dir>/cwd/BRIEF.md and do what it says. @issue T-1"});
    assert_eq!(ran.sent, [("zerod".into(), request)]);
    assert_eq!((ran.stdout.as_str(), ran.code), ("01a2000000000009\n", Some(0)));

    let ran = zero.run(&["spawn", "look around", "--label", "scout"], &[], "");
    let start = json!({"op": "start", "id": 1, "provider": "claude", "cwd": "<dir>/cwd", "prompt": "look around", "images": [],
        "permissions": "auto"});
    let label = json!({"op": "label", "id": 2, "session": "01a2000000000009", "label": "scout"});
    assert_eq!(ran.sent, [("zerod".into(), start), ("zerod".into(), label)]);

    // On another machine: the brief's words go, as it can't read this one's files.
    let ran = zero.run(&["spawn", "--brief", "BRIEF.md", "--on", "Lab Mac"], &AGENT, "");
    let request = json!({"op": "spawn", "id": 1, "session": "01a2000000000001", "prompt": "do it", "on": "Lab Mac"});
    assert_eq!(ran.sent, [("zerod".into(), request)]);
    let ran = zero.run(&["spawn", "x", "--on", "Lab Mac"], &[], "");
    assert_eq!(ran.code, Some(1), "{}", ran.stderr);
    assert!(ran.stderr.contains("--on starts a worker of this task"), "{}", ran.stderr);
    let ran = zero.run(&["spawn", "x", "--provider", "gpt"], &AGENT, "");
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: --provider is codex, claude or opencode\n", Some(1)));
    let ran = zero.run(&["spawn", "--brief", "NONE.md"], &AGENT, "");
    let brief = std::fs::canonicalize(&zero.dir).unwrap().join("cwd/NONE.md");
    assert_eq!(ran.stderr, format!("zero: no brief at {}\n", brief.display()));
}

/// The help: the short help for a person, a page per command, the full reference for agents. The Rust zero's own
/// (the Swift one printed the whole reference), so never compared with it.
#[test]
fn help_and_bad_arguments_print_the_usage() {
    let zero = Zero::new("usage", created);
    let run = |args: &[&str]| zero.run_with(Path::new(env!("CARGO_BIN_EXE_zero")), args, &[], "");
    let reference = include_str!("../src/usage.txt");
    let short = include_str!("../src/help.txt");

    // The short help stays short: a screen, in 80 columns, and it says where the rest is.
    assert!(short.lines().count() <= 30, "the short help is {} lines", short.lines().count());
    assert!(short.lines().all(|l| l.chars().count() <= 80), "{short}");
    assert!(short.contains("zero help <command>") && short.contains("zero help --all"));
    for args in [&["--help"][..], &["-h"], &["help"]] {
        assert_eq!((run(args).stdout.as_str(), run(args).code), (short, Some(0)), "{args:?}");
    }
    let ran = run(&[]);
    assert_eq!((ran.stdout.as_str(), ran.stderr.as_str(), ran.code), ("", short, Some(1)));

    // The agents' reference, whole.
    assert_eq!(run(&["help", "--all"]).stdout, reference);

    // Every command in it has a page: its summary, its entries in the reference, an example.
    let commands: std::collections::BTreeSet<&str> =
        reference.lines().filter_map(|l| l.strip_prefix("  zero ")?.split_whitespace().next()).collect();
    assert!(commands.len() > 40 && commands.contains("login") && commands.contains("open-terminal"));
    // The commands the short help lists: each one in the reference, its page written for people.
    let people: Vec<&str> =
        short.lines().filter_map(|l| l.strip_prefix("  ")?.split_whitespace().next()).filter(|c| *c != "zero").collect();
    assert!(people.len() >= 10 && people.iter().all(|c| commands.contains(c)), "{people:?}");
    for command in &commands {
        let ran = run(&["help", command]);
        assert_eq!(ran.code, Some(0), "zero help {command}: {}", ran.stderr);
        let page = ran.stdout;
        let summary = page.lines().next().unwrap_or("");
        assert!(summary.ends_with('.') && summary.starts_with(char::is_uppercase), "zero help {command}: {page}");
        let entries: Vec<&str> =
            reference.lines().filter(|l| l.strip_prefix("  zero ").and_then(|r| r.split_whitespace().next()) == Some(command)).collect();
        if people.contains(command) {
            // Written for people: short lines, and every flag of the command's first lines in the reference.
            assert!(page.lines().all(|l| l.chars().count() <= 80), "zero help {command}: {page}");
            for flag in entries.iter().flat_map(|e| e.split(|c: char| !(c.is_alphanumeric() || c == '-'))).filter(|w| w.starts_with("--")) {
                assert!(page.contains(flag), "zero help {command} lacks {flag}");
            }
        } else {
            for entry in entries {
                assert!(page.contains(entry), "zero help {command} lacks {entry:?}");
            }
        }
        let example = page.split("\nExample:\n").nth(1).and_then(|e| e.lines().next()).unwrap_or("");
        assert!(example.starts_with(&format!("  zero {command}")), "zero help {command}'s example: {page}");
        assert_eq!(run(&[command, "--help"]).stdout, page, "zero {command} --help");
    }
    assert!(run(&["help", "ask"]).stdout.contains("\nexit: 0 answered"));

    // A command given wrong: its page. One there isn't: the short help, named.
    let ran = run(&["note"]);
    assert_eq!((ran.stderr, ran.code), (run(&["help", "note"]).stdout, Some(1)));
    let ran = run(&["note", "x", "--needs"]);
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: missing value for --needs\n", Some(1)));
    for args in [&["frobnicate"][..], &["help", "frobnicate"]] {
        let ran = run(args);
        assert_eq!((ran.stderr, ran.code), (format!("zero: no command frobnicate\n\n{short}"), Some(1)), "{args:?}");
    }
    // A --help after `--` is the command's own (here, with no session to watch for, watch's page).
    let ran = run(&["watch", "--", "cargo", "--help"]);
    assert_eq!((ran.stdout.as_str(), ran.stderr, ran.code), ("", run(&["help", "watch"]).stdout, Some(1)));
}

/// A test zerod answering each op with `results[op]` (null when it has none), and Zero's inbox with `replies[op]`.
fn daemon(name: &str, results: Value, replies: Value) -> Zero {
    Zero::new(name, move |socket, request| {
        let op = request["op"].as_str().unwrap_or("");
        if socket == "asks" {
            return replies.get(op).map(|r| r.as_array().cloned().unwrap_or_else(|| vec![r.clone()])).unwrap_or_default();
        }
        vec![json!({"id": request["id"], "ok": true, "result": results.get(op).cloned().unwrap_or(Value::Null)})]
    })
}

/// A finished ask as Zero sends it back: every field the Swift `zero` needs to read one.
fn done_ask(fields: Value) -> Value {
    let mut ask = json!({"id": "abc234", "kind": "question", "title": "t", "body": "", "options": [], "agent": {"name": "a", "host": "h"},
        "createdAt": "2026-12-01T00:00:00Z", "expiresAt": "2026-12-01T00:00:00Z", "state": "answered", "output": ""});
    ask.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    ask
}

fn zerod_sent(ran: &Ran) -> Vec<Value> {
    ran.sent.iter().filter(|(socket, _)| socket == "zerod").map(|(_, r)| r.clone()).collect()
}

#[test]
fn run_asks_to_run_a_command_and_exits_with_its_code() {
    let zero = daemon(
        "run",
        json!({}),
        json!({"create": [{"op": "created", "id": "abc234"}, {"op": "output", "chunk": "hi\n"},
        {"op": "done", "ask": done_ask(json!({"kind": "run", "state": "answered", "exitCode": 4}))}]}),
    );
    std::fs::write(zero.dir.join("cwd/check.sh"), "echo hi\n").unwrap();
    let ran = zero.run(&["run", "sh check.sh", "--why", "to see it"], &AGENT, "");
    let fields =
        json!({"command": "sh check.sh", "cwd": "<dir>/cwd", "script": "echo hi\n", "options": ["Run", "Reject", "Something else…"]});
    let expected = ask("run", "Run a command", "to see it", 0, session("01a2000000000001"), fields);
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "create", "ask": expected, "wait": true}))]);
    assert_eq!((ran.stdout.as_str(), ran.code), ("hi\n", Some(4)));
    let ran = zero.run(&["run", "ls"], &AGENT, "");
    assert_eq!(ran.stderr, "zero run needs --why: say what you need the output for, so the user knows what they are running\n");
    // --allow is gone, and an agent told to use it learns what works instead.
    let ran = zero.run(&["run", "cat a", "--why", "x", "--allow", "cat"], &AGENT, "");
    assert!(ran.stderr.starts_with("zero run --allow is gone: the user's run rules decide."), "{}", ran.stderr);
    assert_eq!(ran.code, Some(1));
}

#[test]
fn run_the_user_stopped_exits_4() {
    let done = done_ask(json!({"kind": "run", "state": "answered", "status": "stopped", "exitCode": 143}));
    let zero = daemon("run-stopped", json!({}), json!({"create": [{"op": "created", "id": "abc234"}, {"op": "done", "ask": done}]}));
    let ran = zero.run(&["run", "sleep 60", "--why", "to wait"], &AGENT, "");
    assert!(ran.stderr.ends_with("\nzero: the user stopped the command while it ran\n"), "{}", ran.stderr);
    assert_eq!(ran.code, Some(4));
}

/// A run Zero stopped at its limit exits 4 with zerod's words of it; `--expect` goes as seconds, and a bad one is refused.
#[test]
fn run_zero_stopped_says_why_and_expect_goes_as_seconds() {
    let ended =
        "it printed nothing for 30 min (Zero's limit for a run without output), after 2 h in all. Zero sent it SIGINT, and it ended";
    let done = done_ask(json!({"kind": "run", "state": "answered", "status": "timeout", "endedBy": ended}));
    let zero = daemon("run-timeout", json!({}), json!({"create": [{"op": "created", "id": "abc234"}, {"op": "done", "ask": done}]}));
    let ran = zero.run(&["run", "make deploy", "--why", "to ship", "--expect", "1h30m"], &AGENT, "");
    assert!(ran.stderr.ends_with(&format!("\nzero: Zero stopped the command: {ended}\n")), "{}", ran.stderr);
    assert_eq!(ran.code, Some(4));
    assert_eq!(ran.sent[0].1["ask"]["expect"], json!(5400));
    let ran = zero.run(&["run", "make deploy", "--why", "to ship", "--card"], &AGENT, "");
    assert_eq!(ran.sent[0].1["ask"]["card"], json!(true));
    let ran = zero.run(&["run", "make deploy", "--why", "to ship", "--expect", "soon"], &AGENT, "");
    assert!(ran.stderr.starts_with("zero run --expect: how long"), "{}", ran.stderr);
    assert_eq!(ran.code, Some(1));
}

/// `zero video` runs ffprobe and ffmpeg from PATH: the Rust zero alone, as the Swift one reads video with AVFoundation.
fn video(zero: &Zero, args: &[&str], path: &str) -> Ran {
    let program = PathBuf::from(env!("CARGO_BIN_EXE_zero"));
    zero.run_with(&program, &[&["video"], args].concat(), &[("PATH", path)], "")
}

#[test]
fn video_without_ffmpeg_names_its_install() {
    let zero = daemon("video-none", json!({}), json!({}));
    std::fs::write(zero.dir.join("cwd/clip.mp4"), "").unwrap();
    let ran = video(&zero, &["clip.mp4"], &zero.path("home"));
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: video needs ffmpeg (brew install ffmpeg, or your system's package)\n", Some(1)));
    assert!(ran.sent.is_empty());
}

#[test]
fn video_cuts_frames_with_ffmpeg() {
    let path = format!("/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:{}", std::env::var("PATH").unwrap_or_default());
    let has = |tool: &str| Command::new(tool).arg("-version").env("PATH", &path).output().is_ok_and(|o| o.status.success());
    if !has("ffmpeg") || !has("ffprobe") {
        eprintln!("video_cuts_frames_with_ffmpeg: skipped, ffmpeg or ffprobe isn't on PATH to make the clip");
        return;
    }
    let zero = daemon("video", json!({}), json!({}));
    let clip = zero.dir.join("cwd/clip.mp4");
    let made = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=duration=4:size=320x240:rate=25", "-pix_fmt", "yuv420p"])
        .arg(&clip)
        .env("PATH", &path)
        .status()
        .unwrap();
    assert!(made.success());
    let out = zero.dir.join("frames");
    let ran = video(&zero, &["clip.mp4", "--frames", "2", "--out", &out.to_string_lossy()], &path);
    let first = out.join("frame-0001.000.jpg");
    let second = out.join("frame-0003.000.jpg");
    let expected = format!("clip.mp4: 0:04.000 long, 320×240, 25 fps\n0:01.000  {}\n0:03.000  {}\n", first.display(), second.display());
    assert_eq!((ran.stdout.as_str(), ran.stderr.as_str(), ran.code), (expected.as_str(), "", Some(0)));
    assert!(std::fs::read(&first).unwrap().starts_with(&[0xff, 0xd8]), "a JPEG");
    let ran = video(&zero, &["clip.mp4", "--at", "0.5,4,9", "--out", &out.to_string_lossy()], &path);
    // 4, the very end, has no frame left to cut: left out, not a failure.
    assert_eq!(ran.stdout.lines().skip(1).collect::<Vec<_>>(), [format!("0:00.500  {}", out.join("frame-0000.500.jpg").display())]);
    assert_eq!((ran.stderr.as_str(), ran.code), ("", Some(0)));
    let ran = video(&zero, &["clip.mp4", "--every", "0.00390625"], &path);
    assert_eq!(ran.stderr, "zero: that's 1025 frames; take a shorter stretch, or a larger --every\n");
    let ran = video(&zero, &["clip.mp4", "--at", "2"], &path);
    let folder = zero.dir.join("video");
    let made: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(made.len() == 1 && made[0].starts_with("clip-"), "{made:?} in the agent's folder");
    assert!(ran.stdout.ends_with(&format!("{}\n", folder.join(&made[0]).join("frame-0002.000.jpg").display())), "{}", ran.stdout);
    let ran = video(&zero, &["gone.mp4"], &path);
    assert_eq!(
        ran.stderr,
        format!("zero: no video at {}\n", std::fs::canonicalize(zero.dir.join("cwd")).unwrap().join("gone.mp4").display())
    );
    std::fs::write(zero.dir.join("cwd/text.mp4"), "not a video").unwrap();
    let ran = video(&zero, &["text.mp4"], &path);
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: text.mp4 has no video in it\n", Some(1)));
}

#[test]
fn approve_asks_yes_or_no() {
    let zero = daemon("approve", json!({}), json!({"create": {"op": "created", "id": "abc234"}}));
    let ran = zero.run(&["approve", "Merge it", "--body", "CI is green", "--code", "gh pr merge", "--async"], &AGENT, "");
    let fields = json!({"command": "gh pr merge", "options": ["Yes", "Reject", "Something else…"]});
    let expected = ask("approve", "Merge it", "CI is green", 0, session("01a2000000000001"), fields);
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "create", "ask": expected, "wait": false}))]);
    assert_eq!(ran.stdout, "abc234\n");
}

#[test]
fn blocked_wait_say_and_list_speak_to_the_inbox() {
    let listed = json!({"id": "abc234", "kind": "question", "title": "Ship?", "body": "", "options": [], "agent": {"name": "w1", "host": "h"},
        "createdAt": "2026-12-01T00:00:00Z", "expiresAt": "2026-12-01T00:00:00Z", "state": "waiting", "output": ""});
    let zero = daemon(
        "inbox",
        json!({}),
        json!({
            "blocked": {"op": "notBlocked", "message": "Blocked means… Token: t"},
            "wait": {"op": "done", "ask": done_ask(json!({"state": "answered", "answer": "Yes"}))},
            "message": {"op": "created"},
            "list": {"op": "asks", "asks": [listed]},
        }),
    );
    let ran = zero.run(&["blocked", "the API is down"], &AGENT, "");
    assert_eq!((ran.stdout.as_str(), ran.code), ("Blocked means… Token: t\n", Some(1)));
    assert_eq!(ran.sent[0].1["ask"]["body"], "the API is down");
    let ran = zero.run(&["wait", "abc234"], &AGENT, "");
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "wait", "id": "abc234"}))]);
    assert_eq!(ran.stdout, "Yes\n");
    let ran = zero.run(&["say", "w1", "hello", "there"], &AGENT, "");
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "message", "agent": "w1", "text": "hello there"}))]);
    let ran = zero.run(&["list"], &AGENT, "");
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "list", "open": true}))]);
    assert_eq!(ran.stdout, "abc234  waiting   question  w1  Ship?\n");
}

#[test]
fn permission_hook_asks_and_answers_claude_code() {
    let zero = daemon(
        "permission",
        json!({}),
        json!({"create": [{"op": "created", "id": "abc234"},
        {"op": "done", "ask": done_ask(json!({"kind": "permission", "state": "answered", "answer": "Always allow"}))}]}),
    );
    let transcript = zero.dir.join("t.jsonl");
    std::fs::write(
        &transcript,
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "  Cleaning up.  "}]}}).to_string() + "\n",
    )
    .unwrap();
    let hook = json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf build", "description": "Remove the build?"}, "cwd": "/w",
        "transcript_path": transcript, "permission_suggestions": [{"type": "addRules"}]});
    let ran = zero.run(&["permission"], &[], &hook.to_string());
    let fields = json!({"command": "rm -rf build", "cwd": "/w", "options": ["Allow", "Always allow", "Deny", "Deny, and say why…"]});
    let expected = ask("permission", "Remove the build", "Cleaning up.", 0, shell(), fields);
    assert_eq!(ran.sent, [("asks".into(), json!({"op": "create", "ask": expected, "wait": true}))]);
    let decision = json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "allow", "updatedPermissions": [{"type": "addRules"}]}}});
    assert_eq!(serde_json::from_str::<Value>(&ran.stdout).unwrap(), decision);
    let ran = zero.run(&["permission"], &[], &json!({"tool_name": "AskUserQuestion"}).to_string());
    assert_eq!((ran.stdout.as_str(), ran.code, ran.sent.len()), ("", Some(0), 0));
}

#[test]
fn question_hook_turns_each_question_into_an_ask() {
    let zero = daemon(
        "question",
        json!({}),
        json!({"create": [{"op": "created", "id": "abc234"},
        {"op": "done", "ask": done_ask(json!({"kind": "choice", "state": "answered", "answer": "Something else: blue", "options": ["Red", "Something else…"]}))}]}),
    );
    let input =
        json!({"questions": [{"question": "Which colour?", "header": "Colour", "options": [{"label": "Red", "description": "warm"}]}]});
    let ran = zero.run(&["question"], &[], &json!({"tool_input": input, "cwd": "/w"}).to_string());
    let fields = json!({"cwd": "/w", "options": ["Red", "Something else…"], "detail": "Red: warm"});
    assert_eq!(
        ran.sent,
        [(
            "asks".into(),
            json!({"op": "create", "ask": ask("choice", "Colour", "Which colour?", 0, shell(), fields), "wait": true, "hook": true})
        )]
    );
    let mut updated = input.clone();
    updated["answers"] = json!({"Which colour?": "blue"});
    let reply = json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "allow", "updatedInput": updated}});
    assert_eq!(serde_json::from_str::<Value>(&ran.stdout).unwrap(), reply);
}

#[test]
fn task_commands_send_zerod_their_requests_and_print_its_answers() {
    let task = json!({"id": "01a2000000000002", "provider": "codex", "cwd": "/nowhere/code/app", "status": "idle", "parent": "01a2000000000001",
        "ticket": "T-1", "items": [{"id": "i", "kind": {"type": "user", "text": "fix the login page, please"}, "status": "done"}], "attention": "blocked",
        "permissions": "auto", "approvals": [], "questions": [], "seq": 1});
    let zero = daemon(
        "tasks",
        json!({
            "workers": [task], "list": [task], "adopt": {"session": "01a2000000000003"}, "migrate": {"session": "01a2000000000004"},
            "workspaces": [{"id": "w1", "name": "Work", "glyph": "", "color": ""}],
            "loops": [{"name": "issue", "description": "One issue", "body": "", "children": ["fix"], "uses": []}],
            "loop": {"name": "issue", "description": "", "body": "Do the issue.", "children": [], "uses": []}, "result": {"answer": "All done."}, "pause": ["01a2000000000002"],
            "board": [{"id": "x"}], "unfollow": {"removed": 1},
            "follow": {"session": "s", "topic": "github/o/r/1", "mine": true, "about": [], "summary": "Fix it · open", "new": true, "detail": "", "at": 1, "lastPoll": 1},
            "following": [{"session": "s", "topic": "github/o/r/1", "mine": true, "about": ["a", "b"], "summary": "Fix it", "at": 1, "lastPoll": 1, "new": false, "detail": ""}],
            "openTerminal": {"terminal": "123"}, "usage": [{"provider": "codex", "usage": {"limited": false, "windows": [{"name": "5h", "used": 0.42}]}}],
            "mesh": {"on": true, "identity": {"signing": "k1"}, "network": "n", "members": ["k1", "k2"]},
            "machines": {"members": [{"name": "m", "machine": "0123456789abcdef0123", "linked": true}], "pairings": [],
                "linked": [{"name": "Mini", "id": "aa11bb22", "online": true, "me": true}, {"name": "compute", "id": "72897a6a", "online": false, "me": false}]},
            "move": {"id": "k2m4p6"},
            "archiveTasks": [{"task": "01a2000000000002", "archived": true, "why": null},
                {"task": "01a2000000000001", "archived": false, "why": "archived once this turn ends"}],
        }),
        json!({}),
    );
    let home = zero.dir.join("home").to_string_lossy().into_owned();
    let cases: &[(&[&str], Value, &str)] = &[
        (
            &["workers"],
            json!({"op": "workers", "session": "01a2000000000001"}),
            "01a2000000000002  waiting    Fix the login page please  (T-1)\n",
        ),
        (
            &["tasks"],
            json!({"op": "list", "macs": true}),
            "01a2000000000002  idle  under 01a2000000000001  T-1  -  Fix the login page please  here  /nowhere/code/app\n",
        ),
        (
            &["adopt", "x"],
            json!({"op": "adopt", "session": "01a2000000000001", "thread": "x", "args": {"by": "01a2000000000001"}}),
            "01a2000000000003\n",
        ),
        (&["detach", "x"], json!({"op": "detach", "thread": "x", "session": "01a2000000000001"}), "zero: x is a task of its own\n"),
        (&["migrate", "abc", "--label", "L"], json!({"op": "migrate", "thread": "abc", "label": "L"}), "01a2000000000004\n"),
        (&["workspaces"], json!({"op": "workspaces"}), "w1  Work\n"),
        (&["loops"], json!({"op": "loops"}), "issue  One issue  → @fix\n"),
        (&["loop", "issue"], json!({"op": "loop", "name": "issue"}), "\n\nDo the issue.\n"),
        (&["result", "01a2000000000002"], json!({"op": "result", "session": "01a2000000000002"}), "All done.\n"),
        (&["close", "01a2000000000002"], json!({"op": "archive", "session": "01a2000000000002"}), ""),
        (
            &["archive", "01a2000000000002", "01a2000000000001"],
            json!({"op": "archiveTasks", "session": "01a2000000000001", "sessions": ["01a2000000000002", "01a2000000000001"]}),
            "zero: archived 01a2000000000002\nzero: 01a2000000000001: archived once this turn ends\n",
        ),
        (
            &["move", "--to", "compute", "--folder", "/a", "--folder", "/b"],
            json!({"op": "move", "session": "01a2000000000001",
                "args": {"task": "01a2000000000001", "to": "compute", "path": null, "folders": ["/a", "/b"]}}),
            "Asked the user (ask k2m4p6): it moves on their Yes. End your turn [zero: asked k2m4p6].\n",
        ),
        (&["pause", "01a2000000000002"], json!({"op": "pause", "sessions": ["01a2000000000002"]}), "zero: paused 01a2000000000002\n"),
        (&["board"], json!({"op": "board"}), "[{\"id\":\"x\"}]\n"),
        (&["attr", "PR", "https://x/1"], json!({"op": "attr", "session": "01a2000000000001", "name": "PR", "value": "https://x/1"}), ""),
        (
            &["expect", "20m", "the", "suite"],
            json!({"op": "expect", "session": "01a2000000000001", "value": "20m", "text": "the suite"}),
            "",
        ),
        (&["notify", "01a2000000000002", "hi"], json!({"op": "notify", "session": "01a2000000000002", "text": "hi"}), ""),
        (&["remind", "5", "look"], json!({"op": "remind", "session": "01a2000000000001", "minutes": 5, "text": "look"}), ""),
        (
            &["unfollow", "github/o/r/1"],
            json!({"op": "unfollow", "session": "01a2000000000001", "topics": ["github/o/r/1"]}),
            "zero: 1 follow taken back\n",
        ),
        (&["following"], json!({"op": "following", "session": "01a2000000000001"}), "github/o/r/1  --mine --about a,b\n    Fix it\n"),
        (
            &["follow", "github/o/r/1", "--mine"],
            json!({"op": "follow", "session": "01a2000000000001", "topic": "github/o/r/1", "mine": true, "about": []}),
            "✓ following github/o/r/1\n    Fix it · open\n\nYou'll be told what changes between your turns; end your turn rather than poll.\n",
        ),
        (
            &["open-terminal"],
            json!({"op": "openTerminal", "session": "01a2000000000001"}),
            "zero: 01a2000000000001 is open in the terminal (process 123); exit its CLI there to bring it back to Zero\n",
        ),
        (&["usage"], json!({"op": "usage"}), "Codex  ok  5h 42%\n"),
        (&["mesh"], json!({"op": "mesh"}), "this Mac: k1\nnetwork: n\n  k1  (this Mac)\n  k2\n"),
        (
            &["machines"],
            json!({"op": "machines"}),
            "Mini  aa11bb22  this machine\ncompute  72897a6a  linked, offline\nmesh:\n  m  0123456789abcdef…  linked\n",
        ),
        (
            &["label", "Login", "--ticket", "T-1"],
            json!({"op": "label", "session": "01a2000000000001", "label": "Login", "ticket": "T-1"}),
            "",
        ),
        (
            &["table", "Risks", "--column", "PR", "--column", "Risk", "--row", "1 | low"],
            json!({"op": "table", "session": "01a2000000000001", "title": "Risks", "columns": ["PR", "Risk"], "rows": [["1", "low"]]}),
            "",
        ),
    ];
    for (args, request, stdout) in cases {
        let ran = zero.run(args, &AGENT, "");
        let mut sent = zerod_sent(&ran);
        sent.iter_mut().for_each(|r| {
            r.as_object_mut().unwrap().remove("id");
        });
        assert_eq!(sent, std::slice::from_ref(request), "zero {args:?}");
        assert_eq!((ran.stdout.replace(&home, "<home>"), ran.code), (stdout.to_string(), Some(0)), "zero {args:?}: {}", ran.stderr);
    }
}

/// `zero archive` of a task that isn't done: its line says why, the others still go, and it exits 1.
#[test]
fn archive_says_why_a_task_stays_and_exits_1() {
    let rows = json!([{"task": "a1", "archived": true, "why": null}, {"task": "b2", "archived": false, "why": "it is blocked"}]);
    let zero = daemon("archive-refused", json!({"archiveTasks": rows}), json!({}));
    let ran = zero.run(&["archive", "a1", "b2"], &AGENT, "");
    assert_eq!((ran.stdout.as_str(), ran.code), ("zero: archived a1\nzero: b2: it is blocked\n", Some(1)), "{}", ran.stderr);
}

/// `zero archive` of a task whose machine is away: archived, with zerod's word that it goes when that machine is back.
#[test]
fn archive_of_a_task_on_an_away_machine_says_it_goes_when_its_back() {
    let rows = json!([{"task": "a1@b1", "archived": true, "why": "Box is away: archived when it's back"}]);
    let zero = daemon("archive-held", json!({"archiveTasks": rows}), json!({}));
    let ran = zero.run(&["archive", "a1@b1"], &AGENT, "");
    assert_eq!(
        (ran.stdout.as_str(), ran.code),
        ("zero: archived a1@b1: Box is away: archived when it's back\n", Some(0)),
        "{}",
        ran.stderr
    );
}

#[test]
fn integrations_and_watches_go_through_zerod() {
    let zero = daemon(
        "integrations",
        json!({
            "slack": {"ok": true}, "linear": {"data": {"issue": null}}, "agentAsk": {"id": "m1"}, "watchFile": {"watch": "w1"},
            "watches": [{"id": "w1", "file": "/f", "alerts": ["error"], "quiet": 5}], "schedules": [], "schedule": {"id": "s1"},
            "later": {"link": "zero://later/l1", "version": 2}, "browserCall": {"content": [{"type": "text", "text": "Tab 1"}]},
        }),
        json!({}),
    );
    let cases: &[(&[&str], Value, &str)] = &[
        (
            &["slack", "conversations.history", "channel=C1"],
            json!({"op": "slack", "session": "01a2000000000001", "args": {"method": "conversations.history", "params": {"channel": "C1"}}}),
            "{\n  \"ok\" : true\n}\n",
        ),
        (
            &["linear", "{ viewer { id } }", "--variables", "{\"a\":1}"],
            json!({"op": "linear", "session": "01a2000000000001", "args": {"query": "{ viewer { id } }", "variables": {"a": 1}}}),
            "{\n  \"data\" : {\n    \"issue\" : null\n  }\n}\n",
        ),
        (
            &["mcp", "add", "docs", "--why", "the docs", "--url", "https://d"],
            json!({"op": "agentAsk", "session": "01a2000000000001", "args": {"tool": "mcp", "name": "docs", "why": "the docs", "lazy": false,
                "env": [], "headers": [], "url": "https://d"}}),
            "Asked as m1. End your turn with [zero: asked m1]; the answer comes to you as a message.\n",
        ),
        (
            &["loop", "save", "triage", "--file", "/dev/null", "--description", "Bugs first", "--async"],
            json!({"op": "agentAsk", "session": "01a2000000000001", "args": {"tool": "loop_save", "name": "triage", "text": "", "description": "Bugs first"}}),
            "Asked as m1. End your turn with [zero: asked m1]; the answer comes to you as a message.\n",
        ),
        (
            &["loop", "remove", "triage", "--async"],
            json!({"op": "agentAsk", "session": "01a2000000000001", "args": {"tool": "loop_remove", "name": "triage"}}),
            "Asked as m1. End your turn with [zero: asked m1]; the answer comes to you as a message.\n",
        ),
        (
            &["watch", "--file", "log.txt", "--alert", "error"],
            json!({"op": "watchFile", "session": "01a2000000000001", "watch": {"file": "<dir>/cwd/log.txt", "alerts": ["error"], "done": null, "quiet": null}}),
            "zero: watching <dir>/cwd/log.txt (w1); this session will be told when it prints what you're watching for\n",
        ),
        (&["watch", "list"], json!({"op": "watches", "session": "01a2000000000001"}), "w1  /f  alert \"error\", quiet 5m\n"),
        (&["watch", "stop", "w1"], json!({"op": "unwatch", "watch": "w1"}), "zero: stopped watching\n"),
        (
            &["watch", "--", "gh", "pr", "checks"],
            json!({"op": "watch", "session": "01a2000000000001", "command": "gh pr checks"}),
            "zero: watching; this session will be told how it ends\n",
        ),
        (&["schedule", "list"], json!({"op": "schedules", "session": "01a2000000000001"}), "zero: nothing scheduled\n"),
        (&["schedule", "cancel", "s1"], json!({"op": "unschedule", "item": "s1"}), "zero: s1 won't wake it\n"),
        (
            &["later", "edit", "l1", "--note", "n"],
            json!({"op": "later", "tool": "edit", "session": "01a2000000000001",
            "args": {"item": "l1", "links": [], "files": [], "note": "n"}}),
            "zero: zero://later/l1 is at version 2\n",
        ),
        (
            &["browser", "tabs", "{\"createIfEmpty\": true}"],
            json!({"op": "browserCall", "session": "01a2000000000001", "tool": "browser_tabs", "args": {"createIfEmpty": true}}),
            "Tab 1\n",
        ),
    ];
    let real = std::fs::canonicalize(&zero.dir).unwrap().to_string_lossy().into_owned();
    for (args, request, stdout) in cases {
        let ran = zero.run(args, &AGENT, "");
        let mut sent = zerod_sent(&ran);
        sent.iter_mut().for_each(|r| {
            r.as_object_mut().unwrap().remove("id");
        });
        assert_eq!(sent, std::slice::from_ref(request), "zero {args:?}");
        let stdout_seen = ran.stdout.replace(&real, "<dir>").replace(&*zero.dir.to_string_lossy(), "<dir>");
        assert_eq!((stdout_seen, ran.code), (stdout.to_string(), Some(0)), "zero {args:?}: {}", ran.stderr);
    }
    let ran = zero.run(&["schedule", "look", "--in", "90"], &AGENT, "");
    assert_eq!(ran.stderr, "zero: can't read that time: --at 05:12, 05:12Z or 2026-11-05T05:12Z, or --in 90m, 2h, 1d\n");
    let ran = zero.run(&["slack", "x", "nokey"], &AGENT, "");
    assert_eq!(ran.stderr, "zero: Slack's arguments are key=value, such as channel=C0123 (got nokey)\n");
}

#[test]
fn server_commands_go_through_zerod() {
    let running = json!({"name": "api", "state": "running", "port": 8787, "link": "http://localhost:8787", "cwd": "/w", "task": "t1"});
    let zero = daemon(
        "servers",
        json!({"serverStart": running, "servers": [running], "serverLogs": {"log": "ready on 8787"}, "serverExpose": running}),
        json!({}),
    );
    let ran = zero.run(
        &["server", "start", "api", "--port", "8787", "--host", "api.test", "--", "wrangler", "dev", "--port", "{port}"],
        &AGENT,
        "",
    );
    let sent = zerod_sent(&ran);
    assert_eq!(sent[0]["op"], "serverStart", "{sent:?}");
    let real = std::fs::canonicalize(&zero.dir).unwrap().to_string_lossy().into_owned();
    let mut server = sent[0]["server"].clone();
    server["cwd"] = json!(server["cwd"].as_str().unwrap().replace(&real, "<dir>").replace(&*zero.dir.to_string_lossy(), "<dir>"));
    assert_eq!(
        server,
        json!({"name": "api", "command": "wrangler dev --port {port}", "cwd": "<dir>/cwd", "port": 8787, "ready": null, "hosts": ["api.test"], "keepAlive": null})
    );
    let kept = zero.run(&["server", "start", "db", "--keep-alive", "--", "pg"], &AGENT, "");
    assert_eq!(zerod_sent(&kept)[0]["server"]["keepAlive"], true, "never sleeps");
    assert_eq!(sent[0]["session"], "01a2000000000001");
    assert_eq!(sent[1]["op"], "servers", "it waits for the server to be ready");
    assert_eq!((ran.stdout.as_str(), ran.code), ("zero: api is running on port 8787: http://localhost:8787\n", Some(0)), "{}", ran.stderr);

    let ran = zero.run(&["server", "list"], &AGENT, "");
    assert_eq!(ran.stdout, "api  running  8787  http://localhost:8787  /w\n");
    let ran = zero.run(&["server", "logs", "api", "--lines", "5"], &AGENT, "");
    assert_eq!(zerod_sent(&ran)[0]["server"], json!({"name": "api", "lines": 5}));
    assert_eq!(ran.stdout, "ready on 8787\n");
    for (verb, op) in [("restart", "serverRestart"), ("stop", "serverStop")] {
        let ran = zero.run(&["server", verb, "api"], &AGENT, "");
        assert_eq!(zerod_sent(&ran)[0], json!({"op": op, "session": "01a2000000000001", "server": {"name": "api"}, "id": 1}));
    }
    let ran = zero.run(&["server", "expose", "defense", "--port", "3003"], &AGENT, "");
    assert_eq!(zerod_sent(&ran)[0]["server"], json!({"name": "defense", "port": 3003, "hosts": []}));
    let ran = zero.run(&["server", "start", "api"], &AGENT, "");
    assert_eq!(ran.code, Some(1), "no command: its usage");
    // Several arguments keep each one a word; one is shell text as given.
    let quoted = zero.run(&["server", "start", "web", "--", "sh", "-c", "PORT=$PORT bun dev", "PORT=1"], &AGENT, "");
    assert_eq!(zerod_sent(&quoted)[0]["server"]["command"], "sh -c 'PORT=$PORT bun dev' PORT=1");
    let text = zero.run(&["server", "start", "web", "--", "cd app && bun dev"], &AGENT, "");
    assert_eq!(zerod_sent(&text)[0]["server"]["command"], "cd app && bun dev");
}

/// `zero server check`: Claude Code's and Codex's hook before a shell command. A server started by hand is refused
/// (exit 2, the `zero server` command on stderr); anything else passes, silently, without reaching Zero.
#[test]
fn server_check_refuses_a_server_started_by_hand() {
    let zero = daemon("server-check", json!({}), json!({}));
    let hook = |command: &str| {
        json!({"tool_name": "Bash", "tool_input": {"command": command, "run_in_background": true}, "cwd": "/w/shop"}).to_string()
    };
    let ran = zero.run(&["server", "check"], &AGENT, &hook("bun run dev &"));
    assert_eq!(ran.code, Some(2), "{}", ran.stderr);
    assert!(
        ran.stderr.starts_with(
            "Zero runs dev servers and watchers, so it can see, sleep and stop them. Run: zero server start shop -- bun run dev\n"
        ),
        "{}",
        ran.stderr
    );
    let ran = zero.run(&["server", "check"], &AGENT, &hook("zero heavy -- cargo test"));
    assert_eq!((ran.code, ran.stderr.as_str(), ran.stdout.as_str()), (Some(0), "", ""));
    let argv = json!({"tool_input": {"command": ["bash", "-lc", "npm run dev"]}}).to_string();
    assert_eq!(zero.run(&["server", "check"], &AGENT, &argv).code, Some(2), "Codex's argv form");
    assert_eq!(zero.run(&["server", "check"], &AGENT, "not json").code, Some(0), "what it can't read passes");
    assert!(zero.seen.lock().unwrap().is_empty(), "never reaches Zero");
}

/// `zero server setup`: the root steps for zero.test, printed with --dry-run (for either system) and never run by a
/// test; what root runs at boot is outside Zero's folder, which a task could change. --remove undoes each step.
#[test]
fn server_setup_prints_its_root_steps_and_their_undoing() {
    let pem = "-----BEGIN CERTIFICATE-----\nMIIBzero\n-----END CERTIFICATE-----\n";
    let ca = json!({"pem": pem, "dns": 5354, "tls": 47443, "machine": "m1"});
    let zero = daemon("server-setup", json!({"serverCa": ca}), json!({}));
    let steps = |args: &[&str]| {
        let ran = zero.run(&[&["server", "setup", "--dry-run"], args].concat(), &AGENT, "");
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        assert!(!ran.stdout.contains("/.zero"), "nothing root runs is in Zero's folder: {}", ran.stdout);
        ran.stdout
    };
    let mac = steps(&["--os", "macos"]);
    for step in [
        "/etc/resolver/test",
        "nameserver 127.0.0.1",
        "port 5354",
        "MIIBzero",
        "# As you (macOS asks for your password): security add-trusted-cert -r trustRoot -k ",
        "/Library/Keychains/login.keychain-db /Library/Application Support/Zero/names-ca.pem",
        "rdr pass on lo0 inet proto tcp from any to 127.0.0.2 port 443 -> 127.0.0.1 port 47443",
        "/sbin/ifconfig lo0 alias 127.0.0.2",
        "/Library/LaunchDaemons/com.arsen.zero.names.plist",
        "chown root:wheel",
    ] {
        assert!(mac.contains(step), "{step}: {mac}");
    }
    let linux = steps(&["--os", "linux"]);
    for step in [
        "DNS=127.0.0.1:5354",
        "Domains=~test",
        "MIIBzero",
        "update-ca-certificates",
        "-d 127.0.0.2 --dport 443 -j REDIRECT --to-ports 47443",
    ] {
        assert!(linux.contains(step), "{step}: {linux}");
    }
    let undo = steps(&["--os", "macos", "--remove"]);
    let resolver = mac.find("> /etc/resolver/test").unwrap();
    assert!(resolver > mac.find("launchctl bootstrap").unwrap(), "names resolve here last, once every other step is done");
    assert!(mac.contains("grep -qx 'port 5354' /etc/resolver/test"), "a resolver file that isn't Zero's is left: {mac}");
    // Under sudo the trust step waits on a dialog nobody sees: it's the user's, after every root step.
    let (as_root, as_user) = mac.split_once("# As you").unwrap();
    assert!(!as_root.contains("add-trusted-cert") && !mac.contains("trustRoot -k /Library"), "{mac}");
    assert!(as_root.contains("> /etc/resolver/test") && as_user.contains("add-trusted-cert"), "{mac}");
    assert!(undo.contains("security remove-trusted-cert /Library/Application Support/Zero/names-ca.pem"), "{undo}");
    assert!(!undo.contains("remove-trusted-cert -d"), "no admin trust step under sudo either: {undo}");
    for step in ["/sbin/ifconfig lo0 -alias 127.0.0.2", "launchctl bootout", "Zero Local CA (m1)"] {
        assert!(undo.contains(step), "{step}: {undo}");
    }
    assert!(undo.contains("grep -qx 'port 5354' /etc/resolver/test && rm -f /etc/resolver/test"), "only Zero's: {undo}");
    assert!(steps(&["--os", "linux", "--remove"]).contains("rm -f /etc/systemd/resolved.conf.d/zero-names.conf"));
    assert_eq!(zero.run(&["server", "setup", "--dry-run", "--os", "plan9"], &AGENT, "").code, Some(1));
}

/// zerod as `cargo build -p zerod` leaves it in this test's build folder (some levels up: deps/, or newer cargos'
/// build/zero/<hash>/out/), if it's there.
fn built_zerod() -> Option<PathBuf> {
    std::env::current_exe().ok()?.ancestors().skip(1).map(|dir| dir.join("zerod")).find(|z| z.is_file())
}

/// The commands against a real zerod (on a home of the test's own), not a recording: what zerod makes of their bytes.
#[test]
fn a_real_zerod_takes_what_zero_sends() {
    let Some(zerod) = built_zerod() else {
        let exe = std::env::current_exe().unwrap_or_default();
        eprintln!("not run against a real zerod: none in the folders above {} (cargo build -p zerod)", exe.display());
        return;
    };
    let dir = temp::root().join("cli-real");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home")).unwrap();
    /// Stopped however the test ends, so no zerod of a test outlives it.
    struct Stopped(std::process::Child);
    impl Drop for Stopped {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let _daemon = Stopped(
        Command::new(zerod)
            .args(["--home", dir.join("data").to_str().unwrap(), "--socket", dir.join("zerod.sock").to_str().unwrap()])
            .env("HOME", dir.join("home"))
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    for _ in 0..1000 {
        if dir.join("zerod.sock").exists() && dir.join("zero.sock").exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mut programs = vec![PathBuf::from(env!("CARGO_BIN_EXE_zero"))];
    programs.extend(std::env::var_os("ZERO_SWIFT_BIN").map(|f| PathBuf::from(f).join("zero")));
    for program in programs {
        let zero = |args: &[&str]| {
            let output = Command::new(&program)
                .args(args)
                .env_clear()
                .env("HOME", dir.join("home"))
                .env("ZERO_SOCKET", dir.join("zero.sock"))
                .env("ZERO_DAEMON", dir.join("zerod.sock"))
                .current_dir(&dir)
                .output()
                .unwrap();
            (
                String::from_utf8_lossy(&output.stdout).into_owned(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
                output.status.code(),
            )
        };
        let (id, _, code) = zero(&["ask", "Ship it?", "--option", "Yes", "--option", "No", "--async"]);
        assert_eq!((id.trim().len(), code), (6, Some(0)), "{program:?}");
        let id = id.trim();
        assert_eq!(zero(&["status", id]).0, "waiting\n", "{program:?}");
        assert_eq!(zero(&["withdraw", id, "--reason", "not needed"]).2, Some(0), "{program:?}");
        assert!(zero(&["status", id]).0.starts_with("expired"), "{program:?}");
        assert_eq!(zero(&["note", "tests pass"]), (String::new(), String::new(), Some(0)), "{program:?}");
        assert_eq!(zero(&["tasks"]), (String::new(), String::new(), Some(0)), "{program:?}");
        let (_, said, code) = zero(&["issue", "T-1", "working", "--session", "0000000000000000"]);
        assert!(said.starts_with("zero: ") && code == Some(1), "{program:?}: {said}");
    }
}

/// zerod's request without its id, as the cases below give it.
fn without_ids(ran: &Ran) -> Vec<Value> {
    let mut sent = zerod_sent(ran);
    sent.iter_mut().for_each(|r| {
        r.as_object_mut().unwrap().remove("id");
    });
    sent
}

#[test]
fn the_rest_of_the_commands_against_zerod() {
    // The task's folder is under the test's HOME, not the account's home: "~" is the account's, as on the Mac.
    // Two hours and a half from now: "in 2 hours" by any count.
    let at = wire_now() + 9000;
    let clock = {
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        unsafe { libc::localtime_r(&(at as libc::time_t), &mut tm) };
        format!("{}:{:02}", tm.tm_hour, tm.tm_min)
    };
    let home = temp::root().join("cli-rest").join("home");
    let task = json!({"id": "01a2000000000002", "provider": "claude", "cwd": format!("{}/code/app", home.display()), "status": "idle",
        "items": [], "permissions": "auto", "approvals": [], "questions": [], "seq": 1, "label": "Login"});
    let item = json!({"id": "l1", "note": "The plan", "link": "zero://later/l1", "version": 3, "done": true, "task": "Login", "from": "w1",
        "links": ["https://x"], "files": ["/f"], "artifact": "All of it."});
    let results = json!({
        "wait": [{"id": "01a2000000000002", "label": "Login", "attention": "done", "answer": "Merged."}],
        "unpause": [], "agentAsk": [{"name": "docs"}], "list": [task],
        "later": item, "usage": [{"provider": "claude", "usage": {"limited": true, "resetsAt": at, "windows": [{"name": "5h", "used": 1.0}]}}],
        "schedules": [{"id": "s1", "at": at, "text": "look again"}],
    });
    let zero = Zero::new("rest", move |socket, request| {
        let op = request["op"].as_str().unwrap_or("");
        if socket == "asks" {
            return vec![];
        }
        let result = match op {
            "schedule" => json!({"id": "s2", "at": request["at"]}),
            "agentAsk" if request["args"]["tool"] == "run" => json!({"id": "a1@0badf00d", "on": "Lab Mac"}),
            "subscribe" => return vec![json!({"event": "sessions"}), json!({"event": "board", "rows": [{"id": "x"}]}), json!("<close>")],
            _ => results.get(op).cloned().unwrap_or(Value::Null),
        };
        vec![json!({"id": request["id"], "ok": true, "result": result})]
    });
    std::fs::write(zero.dir.join("cwd/plan.md"), "All of it.").unwrap();
    let cases: &[(&[&str], &[Value], &str)] = &[
        (
            &["wait", "01a2000000000002", "--any", "--timeout", "5"],
            &[json!({"op": "wait", "sessions": ["01a2000000000002"], "any": true, "timeout": 300})],
            "Login 01a2000000000002 done:\nMerged.\n",
        ),
        (&["unpause"], &[json!({"op": "unpause", "sessions": []})], "zero: nothing to unpause\n"),
        (
            &["run", "ssh lab uptime", "--why", "To see the lab is up.", "--on", "lab"],
            &[json!({"op": "agentAsk", "session": "01a2000000000001",
                "args": {"tool": "run", "command": "ssh lab uptime", "why": "To see the lab is up.", "cwd": null, "on": "lab"}})],
            "a1@0badf00d: asked on Lab Mac; what comes of it reaches you as a message\n",
        ),
        (
            &["mcp", "list"],
            &[json!({"op": "agentAsk", "session": "01a2000000000001", "args": {"tool": "mcp_list"}})],
            "[\n  {\n    \"name\" : \"docs\"\n  }\n]\n",
        ),
        (&["tasks"], &[json!({"op": "list", "macs": true})], "01a2000000000002  idle  lead  -  -  Login  here  <dir>/home/code/app\n"),
        (
            &["later", "save", "The", "plan", "--file", "plan.md", "--link", "https://x", "--attach", "plan.md", "--asked"],
            &[json!({"op": "later", "tool": "save", "session": "01a2000000000001", "args": {"note": "The plan", "artifact": "All of it.",
                "links": ["https://x"], "files": ["<dir>/cwd/plan.md"], "asked": true}})],
            "zero: saved for later as zero://later/l1\n",
        ),
        (
            &["later", "done", "l1"],
            &[
                json!({"op": "later", "tool": "edit", "session": "01a2000000000001", "args": {"item": "l1", "links": [], "files": [], "done": true}}),
            ],
            "zero: zero://later/l1 is at version 3, done\n",
        ),
        (
            &["later", "view", "l1", "--version", "2"],
            &[json!({"op": "later", "tool": "view", "session": "01a2000000000001", "args": {"item": "l1", "version": 2}})],
            "zero://later/l1  v3  (done)\nThe plan\nFrom: Login (w1)\nLink: https://x\nFile: /f\n\nAll of it.\n",
        ),
        (
            &["later", "delete", "l1"],
            &[json!({"op": "later", "tool": "delete", "session": "01a2000000000001", "args": {"item": "l1"}})],
            "zero: deleted l1\n",
        ),
        (&["label", "--where", "bench1"], &[json!({"op": "place", "session": "01a2000000000001", "place": "bench1"})], ""),
        (
            &["label", "Login", "--where", ""],
            &[
                json!({"op": "place", "session": "01a2000000000001", "place": ""}),
                json!({"op": "label", "session": "01a2000000000001", "label": "Login"}),
            ],
            "",
        ),
        (&["board", "--watch"], &[json!({"op": "subscribe", "lazy": true})], "[{\"id\":\"x\"}]\n"),
    ];
    let real = std::fs::canonicalize(&zero.dir).unwrap().to_string_lossy().into_owned();
    for (args, requests, stdout) in cases {
        let ran = zero.run(args, &AGENT, "");
        assert_eq!(without_ids(&ran), *requests, "zero {args:?}");
        let seen = ran.stdout.replace(&real, "<dir>").replace(&*zero.dir.to_string_lossy(), "<dir>");
        assert_eq!((seen, ran.code), (stdout.to_string(), Some(0)), "zero {args:?}: {}", ran.stderr);
    }
    let ran = zero.run(&["later", "list"], &AGENT, "");
    assert_eq!(without_ids(&ran), [json!({"op": "later", "tool": "list", "session": "01a2000000000001", "args": {"query": ""}})]);
    let ran = zero.run(&["table", "--session", "01a2000000000003"], &AGENT, r#"{"title": "T", "columns": ["A"], "rows": [["x", 2]]}"#);
    assert_eq!(
        without_ids(&ran),
        [json!({"op": "table", "session": "01a2000000000003", "title": "T", "columns": ["A"], "rows": [["x", "2"]]})]
    );
    // Times in the Mac's words: compared with the Swift zero's where it's at hand.
    let ran = zero.run(&["schedule", "list"], &AGENT, "");
    let ends = format!(" at {clock} (in 2 hours)  look again\n");
    assert!(ran.stdout.starts_with("s1  ") && ran.stdout.ends_with(&ends), "{}", ran.stdout);
    let ran = zero.run(&["usage"], &AGENT, "");
    assert_eq!(ran.stdout, format!("Claude Code  limited until {clock}  5h 100%\n"));
    let ran = zero.run(&["schedule", "look", "again", "--in", "2h"], &AGENT, "");
    let asked = without_ids(&ran)[0]["at"].as_i64().unwrap();
    assert!((asked - wire_now() - 7200).abs() <= 2, "{asked}");
    assert!(ran.stdout.starts_with("zero: scheduled as s2 for ") && ran.stdout.ends_with(" (in 2 hours)\n"), "{}", ran.stdout);
}

fn wire_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

#[test]
fn a_loop_saved_waits_for_the_user_and_prints_what_zero_did() {
    let saved = done_ask(json!({"kind": "approve", "output": "Saved @triage.", "loopChange": {"name": "triage"}}));
    let zero = daemon("loop-save", json!({"agentAsk": {"id": "abc234"}}), json!({"wait": {"op": "done", "ask": saved}}));
    std::fs::write(zero.dir.join("cwd/triage.md"), "Bugs first\n\nRead the board.\n").unwrap();
    let ran = zero.run(&["loop", "save", "triage", "--file", "triage.md"], &AGENT, "");
    assert_eq!(
        zerod_sent(&ran),
        [
            json!({"id": 1, "op": "agentAsk", "session": "01a2000000000001", "args": {"tool": "loop_save", "name": "triage", "text": "Bugs first\n\nRead the board.\n"}})
        ]
    );
    assert_eq!(ran.sent.last().unwrap(), &("asks".into(), json!({"op": "wait", "id": "abc234"})));
    assert_eq!((ran.stdout.as_str(), ran.code), ("Saved @triage.\n", Some(0)));
    // Approved, but the loop changed meanwhile: nothing written, and it says so.
    let failed = done_ask(json!({"kind": "approve", "status": "failed", "output": "Not done: @triage changed since you asked."}));
    let zero = daemon("loop-save-failed", json!({"agentAsk": {"id": "abc234"}}), json!({"wait": {"op": "done", "ask": failed}}));
    let ran = zero.run(&["loop", "remove", "triage"], &AGENT, "");
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: waiting on ask abc234\nNot done: @triage changed since you asked.\n", Some(1)));
}

/// A zerod from before `zero login`'s code: `loginCode` unknown to it, `login` answered with `given`.
fn older_zerod(name: &str, given: Value) -> Zero {
    Zero::new(name, move |_, request| match request["op"].as_str() {
        Some("loginCode") => vec![json!({"id": request["id"], "ok": false, "error": "Unknown op loginCode"})],
        _ => vec![json!({"id": request["id"], "ok": true, "result": given.clone()})],
    })
}

/// `zero login --link`, and `zero login` with a zerod from before its code: zerod's one-time link, opened in the browser
/// where there's a screen here to open it on, else printed to open on any computer; `--qr` prints it as a QR code too,
/// for a phone's camera. Each time with the short code the console shows, against phishing. The Rust zero alone (the
/// Swift one has no login); stand-ins for `open` and `xdg-open` on PATH take the browser's place.
#[test]
fn login_opens_the_console_or_prints_its_link() {
    use std::os::unix::fs::PermissionsExt;
    let console = "https://console.withzero.dev/#relay=r&code=c&check=ABC-234";
    let given = json!({"link": "zero://pair?relay=r&code=c&check=ABC-234", "console": console, "check": "ABC-234", "until": 1});
    let zero = older_zerod("login", given.clone());
    let (bin, opened) = (zero.dir.join("bin"), zero.dir.join("opened"));
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["open", "xdg-open"] {
        std::fs::write(bin.join(name), format!("#!/bin/sh\necho \"$1\" > '{}'\n", opened.display())).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let program = PathBuf::from(env!("CARGO_BIN_EXE_zero"));
    let path = bin.to_string_lossy().into_owned();
    let screen = [("PATH", path.as_str()), ("DISPLAY", ":0")];

    let ran = zero.run_with(&program, &["login"], &screen, "");
    let sent: Vec<Value> = zerod_sent(&ran).into_iter().map(|mut r| r.as_object_mut().unwrap().remove("op").unwrap()).collect();
    assert_eq!(sent, [json!("loginCode"), json!("login")], "the code first, then the link from a zerod without it");
    assert_eq!(std::fs::read_to_string(&opened).unwrap().trim(), console);
    let said = "zero: opened Zero's console in your browser to pair it with this machine (the link works once, for 5 minutes)\n\
                zero: check that the console shows ABC-234\n";
    assert_eq!((ran.stdout.as_str(), ran.code), (said, Some(0)), "{}", ran.stderr);

    // Over ssh the screen isn't the caller's, and a task's link is its own: printed, never opened.
    std::fs::remove_file(&opened).unwrap();
    let printed = format!(
        "Open this link in a browser on any computer to pair it with this machine:\n{console}\n\
         It works once, for 5 minutes. Check that the console shows ABC-234.\n"
    );
    for elsewhere in [("SSH_CONNECTION", "1 2 3 4"), AGENT[1]] {
        let ran = zero.run_with(&program, &["login"], &[screen[0], screen[1], elsewhere], "");
        assert!(!opened.exists(), "opened with {elsewhere:?}");
        assert_eq!((ran.stdout.as_str(), ran.code), (printed.as_str(), Some(0)), "{}", ran.stderr);
    }

    // --qr: the console link as a QR code (light modules filled, as qrencode's UTF8 has them), printed above the link,
    // and never opened: it is for another device's camera.
    let ran = zero.run_with(&program, &["login", "--qr"], &screen, "");
    assert!(!opened.exists(), "opened with --qr");
    let qr = qrcode::QrCode::new(console).unwrap();
    use qrcode::render::unicode::Dense1x2;
    let drawn = qr.render::<Dense1x2>().dark_color(Dense1x2::Light).light_color(Dense1x2::Dark).build();
    assert_eq!((ran.stdout.as_str(), ran.code), (format!("{drawn}\n{printed}").as_str(), Some(0)), "{}", ran.stderr);

    // A task's link on a machine with something to take: it says the user's Allow comes first.
    let mut asked = given.clone();
    asked["allow"] = json!(true);
    let zero = older_zerod("login-allow", asked);
    let ran = zero.run_with(&program, &["login"], &AGENT, "");
    let waits = "A browser that pairs with it waits for the user's Allow in Zero: this machine has an account or sign-ins.\n";
    assert_eq!((ran.stdout.as_str(), ran.code), (format!("{printed}{waits}").as_str(), Some(0)), "{}", ran.stderr);

    // Off Zero's hosted relay: the pair link itself, with its code, never opened.
    let mut elsewhere = given.clone();
    elsewhere["console"] = json!(null);
    let zero = older_zerod("login-elsewhere", elsewhere);
    let ran = zero.run_with(&program, &["login"], &screen, "");
    let said = "Pair a browser with this machine with this link, in a page that reaches its relay:\n\
                zero://pair?relay=r&code=c&check=ABC-234\nIt works once, for 5 minutes. Check that the page shows ABC-234.\n";
    assert_eq!((ran.stdout.as_str(), ran.code), (said, Some(0)), "{}", ran.stderr);
    assert!(!opened.exists(), "opened off the hosted relay");
}

/// `zero login`'s code, as `gh auth login` gives one: the code (copied where it can be), then the page, opened on
/// Enter at a screen of the machine's own, else named to open on any computer; then the wait, and what the machine has
/// once the page is done: the browser, its account, the Macs it's linked to, the sign-ins that came. `--link` is the
/// one-time link, and the link too when the account server refuses the code.
#[test]
fn login_gives_a_code_then_says_what_came() {
    use std::os::unix::fs::PermissionsExt;
    let code = json!({"code": "WDJBMJHT", "url": "https://console.withzero.dev/link", "until": 1});
    let came =
        json!({"paired": "Firefox on Linux", "linked": ["Studio"], "signins": ["Claude Code: Console key"], "account": "u@example.com"});
    let link = json!({"link": "zero://pair?code=c", "console": "https://console.withzero.dev/#code=c", "check": "ABC-234", "until": 1});
    let zero = daemon("login-code", json!({"loginCode": code, "loginWait": came, "login": link}), json!({}));
    let (bin, opened, copied) = (zero.dir.join("bin"), zero.dir.join("opened"), zero.dir.join("copied"));
    std::fs::create_dir_all(&bin).unwrap();
    for (name, into) in [("open", &opened), ("xdg-open", &opened), ("pbcopy", &copied)] {
        let script = if name == "pbcopy" {
            format!("#!/bin/sh\n/bin/cat > '{}'\n", into.display())
        } else {
            format!("#!/bin/sh\necho \"$1\" > '{}'\n", into.display())
        };
        std::fs::write(bin.join(name), script).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let program = PathBuf::from(env!("CARGO_BIN_EXE_zero"));
    let path = bin.to_string_lossy().into_owned();
    let screen = [("PATH", path.as_str()), ("DISPLAY", ":0")];
    let summary = "Waiting for a browser to pair…\nFirefox on Linux paired with this machine.\nIt's in the Zero account u@example.com.\n\
                   Linked to: Studio.\nSign-ins that came: Claude Code: Console key.\n";

    // At the machine's own screen: Enter opens the page; on the Mac the code is on the clipboard too.
    let ran = zero.run_with(&program, &["login"], &screen, "\n");
    let sent: Vec<Value> = zerod_sent(&ran);
    assert_eq!(sent.iter().map(|r| r["op"].clone()).collect::<Vec<_>>(), [json!("loginCode"), json!("loginWait")]);
    assert_eq!(sent[1]["args"]["code"], "WDJBMJHT", "the wait on the code as zerod gave it");
    assert_eq!(std::fs::read_to_string(&opened).unwrap().trim(), "https://console.withzero.dev/link");
    let mac = cfg!(target_os = "macos");
    let first = if mac { "First, copy your one-time code: WDJB-MJHT (copied)" } else { "First, copy your one-time code: WDJB-MJHT" };
    let said = format!("{first}\nPress Enter to open console.withzero.dev/link…\n{summary}");
    assert_eq!((ran.stdout.as_str(), ran.code), (said.as_str(), Some(0)), "{}", ran.stderr);
    assert_eq!(std::fs::read_to_string(&copied).ok().as_deref(), mac.then_some("WDJB-MJHT"));

    // Over ssh, and for a task: the page named, never opened, nothing copied (not a terminal here: no OSC 52 either).
    let _ = (std::fs::remove_file(&opened), std::fs::remove_file(&copied));
    let printed = format!(
        "First, copy your one-time code: WDJB-MJHT\nThen open https://console.withzero.dev/link in a browser on any computer and \
         enter it. It works once, for 5 minutes.\n{summary}"
    );
    for elsewhere in [("SSH_CONNECTION", "1 2 3 4"), AGENT[1]] {
        let ran = zero.run_with(&program, &["login"], &[screen[0], screen[1], elsewhere], "");
        assert!(!opened.exists() && !copied.exists(), "opened or copied with {elsewhere:?}");
        assert_eq!((ran.stdout.as_str(), ran.code), (printed.as_str(), Some(0)), "{}", ran.stderr);
    }

    // Nothing came: said plainly.
    let alone = json!({"paired": "Firefox on Linux", "linked": [], "signins": [], "account": null});
    let zero = daemon("login-alone", json!({"loginCode": code, "loginWait": alone}), json!({}));
    let ran = zero.run_with(&program, &["login"], &[("SSH_CONNECTION", "1 2 3 4")], "");
    assert!(
        ran.stdout.ends_with("Firefox on Linux paired with this machine.\nLinked to no other machine.\nNo sign-ins came.\n"),
        "{}",
        ran.stdout
    );

    // --link: the one-time link alone, no code.
    let zero = daemon("login-link", json!({"login": link}), json!({}));
    let ran = zero.run_with(&program, &["login", "--link"], &[("SSH_CONNECTION", "1 2 3 4")], "");
    assert_eq!(zerod_sent(&ran).iter().map(|r| r["op"].clone()).collect::<Vec<_>>(), [json!("login")]);
    assert!(ran.stdout.contains("https://console.withzero.dev/#code=c"), "{}", ran.stdout);

    // The account server refusing the code: why, then the link.
    let refusing = Zero::new("login-refused", move |_, request| match request["op"].as_str() {
        Some("loginCode") => {
            vec![json!({"id": request["id"], "ok": false, "error": "The account server refused the code: Too many tries. Wait a minute."})]
        }
        _ => vec![json!({"id": request["id"], "ok": true, "result": link.clone()})],
    });
    let ran = refusing.run_with(&program, &["login"], &[("SSH_CONNECTION", "1 2 3 4")], "");
    assert_eq!(ran.stderr, "zero: The account server refused the code: Too many tries. Wait a minute.\nzero: a one-time link instead:\n");
    assert!(ran.stdout.contains("https://console.withzero.dev/#code=c") && ran.code == Some(0), "{}", ran.stdout);

    // A relay the console can't reach: why, then the link.
    let elsewhere = Zero::new("login-elsewhere-relay", move |_, request| match request["op"].as_str() {
        Some("loginCode") => vec![json!({"id": request["id"], "ok": false,
            "error": "This machine's relay isn't Zero's own, so https://console.withzero.dev can't reach it"})],
        _ => vec![json!({"id": request["id"], "ok": true, "result": {"link": "zero://pair?code=c", "check": "ABC-234", "until": 1}})],
    });
    let ran = elsewhere.run_with(&program, &["login"], &[("SSH_CONNECTION", "1 2 3 4")], "");
    assert!(ran.stderr.ends_with("can't reach it\nzero: a one-time link instead:\n"), "{}", ran.stderr);
    assert!(ran.stdout.contains("zero://pair?code=c") && ran.code == Some(0), "{}", ran.stdout);

    // A refused or lapsed wait fails with zerod's words.
    let lapsed = Zero::new("login-lapsed", move |_, request| match request["op"].as_str() {
        Some("loginWait") => {
            vec![json!({"id": request["id"], "ok": false, "error": "No browser paired in 5 minutes: run zero login again"})]
        }
        _ => vec![json!({"id": request["id"], "ok": true, "result": code.clone()})],
    });
    let ran = lapsed.run_with(&program, &["login"], &[("SSH_CONNECTION", "1 2 3 4")], "");
    assert_eq!((ran.stderr.as_str(), ran.code), ("zero: No browser paired in 5 minutes: run zero login again\n", Some(1)));
}

#[test]
fn heavy_waits_its_turn_saying_why_then_runs_the_command_with_its_code() {
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    let zero = Zero::new("heavy", move |_, request| {
        let turn = match count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => json!({"go": false, "ahead": 1, "words": "`cargo test` runs now"}),
            _ => json!({"go": true}),
        };
        vec![json!({"id": request["id"], "ok": true, "result": turn})]
    });
    let ran = zero.run(&["heavy", "--", "sh", "-c", "echo inside=$ZERO_HEAVY; exit 3"], &AGENT, "");
    let place =
        |id: u64| json!({"op": "heavy", "id": id, "session": "01a2000000000001", "command": "sh -c echo inside=$ZERO_HEAVY; exit 3"});
    assert_eq!(ran.sent, [("zerod".into(), place(1)), ("zerod".into(), place(2))], "asked again on the same line until it goes");
    assert_eq!((ran.stdout.as_str(), ran.stderr.as_str(), ran.code), ("inside=1\n", "zero: `cargo test` runs now\n", Some(3)));

    // Inside a heavy run already (a script's own `zero heavy`): it runs at once, as part of that one.
    let ran = zero.run(&["heavy", "--", "true"], &[("ZERO_HEAVY", "1")], "");
    assert_eq!((ran.sent.len(), ran.code), (0, Some(0)));
}

/// zerod restarts under a running command: its link closes, and it takes its place back at the front (`running`).
#[test]
fn heavy_takes_its_place_back_at_the_front_after_zerod_restarts() {
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    let zero = Zero::new("heavy-back", move |_, request| match count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
        1 => vec![json!("<close>")],
        _ => vec![json!({"id": request["id"], "ok": true, "result": {"go": true}})],
    });
    let ran = zero.run(&["heavy", "--", "sleep", "4"], &AGENT, "");
    let asks: Vec<Value> = ran.sent.iter().map(|(_, request)| request["running"].clone()).collect();
    assert_eq!(&asks[..3], [Value::Null, json!(true), json!(true)], "went, held, came back as running: {:?}", ran.sent);
    assert_eq!(ran.code, Some(0));
}
