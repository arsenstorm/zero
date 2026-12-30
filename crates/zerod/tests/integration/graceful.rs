//! A graceful restart end to end: the real zerod binary, on a home of its own, becomes itself again (the `restart` op,
//! process::replace_self) while a turn is under way, and nothing it had going is cut off. Its Claude Code is a stand-in
//! that is a real process (found on the PATH its login shell gives), which starts a command of its own mid-turn; beside
//! it a run the user approved, a watched command, a watched file and a dev server. After the exec: the same zerod
//! process, the turn finishing with its words from the same agent, its command alive, the run's whole output (none
//! lost, none twice) and exit code, both watches told, and the server still answering. Meanwhile both sockets answer
//! every request (none refused during the exec), and afterwards a new command holds no more descriptors than one
//! before (the agents' pipes, open across the exec alone, aren't left to every child). Everything started is ended
//! when the test is (Zerod's Drop), whether it passed or not.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use zerod::model::{Conversation, ItemKind, Status};

/// The stand-in Claude Code, in Python for its JSON. Not a stream-json start (naming a task): a word and out. Else it
/// notes each start's pid and every line it hears; answers Zero's control requests; echoes each message, as
/// `--replay-user-messages` does; and runs its turns in order. The turn asked to GO starts a command that ticks into
/// `ticks` (until `stop` exists: Drop's way to end it where no process list can be read), in a group of its own (as a
/// CLI runs a background command), says "started", and finishes only once `release` exists. The turn asked to EXIT
/// does the same, its command writing to the agent's output too, then once `exit` exists exits with its command still
/// running, as a CLI that crashed or was killed for memory.
const CLAUDE: &str = r#"#!/usr/bin/env python3
import json, os, queue, subprocess, sys, threading, time
DIR = "@DIR@"
if "stream-json" not in sys.argv:
    print("A task")
    sys.exit(0)
def note(name, text):
    with open(os.path.join(DIR, name), "a") as f:
        f.write(text + "\n")
note("starts", str(os.getpid()))
lock = threading.Lock()
def say(message):
    with lock:
        sys.stdout.write(json.dumps(message) + "\n")
        sys.stdout.flush()
turns = queue.Queue()
def read():
    for line in sys.stdin:
        note("heard", line.strip())
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("type") == "control_request":
            say({"type": "control_response", "response": {"subtype": "success", "request_id": message["request_id"], "response": {}}})
        elif message.get("type") == "user":
            say(dict(message, isReplay=True))
            turns.put(message)
    turns.put(None)
threading.Thread(target=read, daemon=True).start()
n = 0
while True:
    message = turns.get()
    if message is None:
        break
    n += 1
    content = message["message"]["content"]
    text = content if isinstance(content, str) else " ".join(c.get("text", "") for c in content if isinstance(c, dict))
    if "GRACEFUL-GO" in text or "GRACEFUL-EXIT" in text:
        # The EXIT turn's command also writes to the agent's output, which it holds: after the agent, its next write
        # finds zerod still reading, not a closed pipe whose SIGPIPE would end it.
        out = "; echo ." if "GRACEFUL-EXIT" in text else ""
        subprocess.Popen(["sh", "-c", "while [ ! -e stop ]; do echo . >> ticks%s; sleep 0.05; done" % out], cwd=DIR, start_new_session=True)
        say({"type": "assistant", "message": {"id": "started", "content": [{"type": "text", "text": "started"}]}})
        if "GRACEFUL-EXIT" in text:
            while not os.path.exists(os.path.join(DIR, "exit")):
                time.sleep(0.05)
            os._exit(0)
        while not os.path.exists(os.path.join(DIR, "release")):
            time.sleep(0.05)
        words = "finished"
    else:
        words = "heard"
    say({"type": "assistant", "message": {"id": "m%d" % n, "content": [{"type": "text", "text": words}]}})
    say({"type": "result", "subtype": "success", "is_error": False, "result": words})
"#;

/// Whether the agent's command still runs: its ticks go on. (Its pid would be no help: a held agent's is its view's.)
fn ticking(zerod: &Zerod) -> bool {
    let then = zerod.file("ticks").len();
    let by = Instant::now() + Duration::from_secs(2);
    while Instant::now() < by {
        if zerod.file("ticks").len() > then {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// The task asked to GO, under way with its command started: its id.
fn under_way(zerod: &Zerod, permissions: &str) -> String {
    asked(zerod, permissions, "GRACEFUL-GO")
}

/// The task asked `prompt`, its command started: its id.
fn asked(zerod: &Zerod, permissions: &str, prompt: &str) -> String {
    let project = zerod.dir.join("project");
    let started = zerod.call(json!({"op": "start", "provider": "claude", "cwd": project, "prompt": prompt, "permissions": permissions}));
    let id = started["session"].as_str().unwrap().to_string();
    let by = Instant::now() + Duration::from_secs(30);
    while !said(&zerod.task(&id), "started") {
        if Instant::now() > by {
            let logs: Vec<String> = zerod.said.try_iter().collect();
            let errors = std::fs::read_to_string(zerod.dir.join(format!("zero/data/sessions/{id}/stderr.log"))).unwrap_or_default();
            panic!("the turn never got under way: {:?}\nzerod: {logs:#?}\nits stderr: {errors}", zerod.task(&id).items);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(ticking(zerod), "its command started");
    id
}

/// The turn finished with its words, from the agent it started with, its command alive.
fn carried_on(zerod: &Zerod, id: &str) {
    until("the turn finished with its words", || {
        let task = zerod.task(id);
        said(&task, "finished") && task.status != Status::Working
    });
    assert_eq!(zerod.file("starts").lines().count(), 1, "the same agent, never started again: {}", zerod.file("starts"));
    assert!(ticking(zerod), "the agent's command lives on");
}

/// A real zerod on a home of its own, and what it said on stderr. Dropped, it ends everything it started (Drop).
struct Zerod {
    child: Child,
    dir: PathBuf,
    said: Receiver<String>,
}

impl Drop for Zerod {
    fn drop(&mut self) {
        // The agent's command first, by its file: under a view its pid means nothing here.
        let _ = std::fs::write(self.dir.join("project/stop"), "");
        // The agents by the pids zerod keeps for them (agent.json), and everything under them and under zerod: a held
        // agent's view outlives zerod, as any agent does, and its own pids mean nothing out here.
        // A zerod the test killed and reaped already has a pid that may be another's by now.
        let ended = self.child.try_wait().ok().flatten().is_some();
        let mut roots = if ended { vec![] } else { vec![self.child.id() as i32] };
        for session in std::fs::read_dir(self.dir.join("zero/data/sessions")).into_iter().flatten().flatten() {
            let kept: Option<Value> = std::fs::read(session.path().join("agent.json")).ok().and_then(|d| serde_json::from_slice(&d).ok());
            roots.extend(kept.and_then(|k| k["pid"].as_i64()).map(|p| p as i32));
        }
        // The run, the server and the watched command: sessions of their own, out from under zerod; noted as they started.
        let noted = std::fs::read_to_string(self.dir.join("project/pgids")).unwrap_or_default();
        let groups: Vec<i32> = noted.split_whitespace().filter_map(|g| g.parse().ok()).filter(|g| *g > 1).collect();
        let tree = Command::new("ps").args(["-A", "-o", "pid=,ppid="]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let pairs: Vec<(i32, i32)> = tree
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut n = l.split_whitespace().filter_map(|n| n.parse().ok());
                Some((n.next()?, n.next()?))
            })
            .collect();
        let mut doomed = roots.clone();
        let mut i = 0;
        while i < doomed.len() {
            let parent = doomed[i];
            doomed.extend(pairs.iter().filter(|(_, p)| *p == parent).map(|(c, _)| *c).filter(|c| *c > 1));
            i += 1;
        }
        for pid in doomed.into_iter().filter(|p| *p > 1) {
            // Safety: signals to processes this test started, found by their parents, and to the groups noted.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        for group in groups.iter().chain(&roots) {
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
        let _ = self.child.wait();
    }
}

impl Zerod {
    fn start(dir: &Path) -> Zerod {
        // Its own HOME, whose login shell puts the stand-in first on PATH (last in, after any system profile).
        let user = dir.join("user");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        // zerod's folder apart from the stand-in and the task's: a held task's view hides zerod's.
        std::fs::create_dir_all(dir.join("zero")).unwrap();
        std::fs::create_dir_all(dir.join("project")).unwrap();
        let path = format!("export PATH='{}':\"$PATH\"\n", bin.display());
        for profile in [".zshrc", ".zprofile", ".bash_profile", ".profile", ".bashrc"] {
            std::fs::write(user.join(profile), &path).unwrap();
        }
        let claude = bin.join("claude");
        std::fs::write(&claude, CLAUDE.replace("@DIR@", dir.join("project").to_str().unwrap())).unwrap();
        std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_zerod"));
        command
            .args(["--home", dir.join("zero/data").to_str().unwrap()])
            .args(["--socket", dir.join("zero/zerod.sock").to_str().unwrap()])
            .args(["--cli-socket", dir.join("zero/zero.sock").to_str().unwrap()])
            .args(["--asks", dir.join("zero/asks.jsonl").to_str().unwrap()])
            // Nothing of the environment this test runs in (a Zero task's own ZERO_ variables among it).
            .env_clear()
            .env("HOME", &user)
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("TMPDIR", std::env::temp_dir())
            .env("USER", std::env::var("USER").unwrap_or_default())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // A group of its own: what Drop ends, never the test's.
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().unwrap();
        let (tell, said) = std::sync::mpsc::channel();
        let stderr = child.stderr.take().unwrap();
        std::thread::spawn(move || BufReader::new(stderr).lines().map_while(Result::ok).for_each(|line| _ = tell.send(line)));
        let zerod = Zerod { child, dir: dir.to_path_buf(), said };
        zerod.serving("zerod never served");
        zerod
    }

    /// `zerod restart`, as an install runs it: the restart, then its check, which finds everything carried over. What it
    /// printed.
    fn restart(&self) -> String {
        let at = |name: &str| self.dir.join("zero").join(name);
        let out = Command::new(env!("CARGO_BIN_EXE_zerod"))
            .arg("restart")
            .args(["--home", at("data").to_str().unwrap()])
            .args(["--socket", at("zerod.sock").to_str().unwrap()])
            .args(["--cli-socket", at("zero.sock").to_str().unwrap()])
            .args(["--asks", at("asks.jsonl").to_str().unwrap()])
            .env_clear()
            .env("HOME", self.dir.join("user"))
            .env("PATH", "/usr/bin:/bin")
            .env("TMPDIR", std::env::temp_dir())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            out.status.success() && said.contains("carried over everything"),
            "zerod restart: {said}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        said
    }

    /// Until zerod says it listens, and its socket answers.
    fn serving(&self, what: &str) {
        let by = Instant::now() + Duration::from_secs(30);
        loop {
            let line = self.said.recv_timeout(by.saturating_duration_since(Instant::now())).unwrap_or_else(|_| panic!("{what}"));
            if line.contains("listening on") {
                break;
            }
        }
        until(what, || UnixStream::connect(self.dir.join("zero/zerod.sock")).is_ok());
    }

    /// One request on the app's socket and its answer's result, events before it passed over.
    fn call(&self, mut request: Value) -> Value {
        request["id"] = json!(1);
        let mut stream = UnixStream::connect(self.dir.join("zero/zerod.sock")).unwrap_or_else(|e| {
            let said: Vec<String> = self.said.try_iter().collect();
            panic!("{request}: {e}\nzerod: {said:#?}")
        });
        stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        stream.write_all(format!("{request}\n").as_bytes()).unwrap();
        for line in BufReader::new(stream).lines() {
            let answer: Value = serde_json::from_str(&line.unwrap()).unwrap();
            if answer.get("event").is_some() {
                continue;
            }
            assert!(answer["error"].is_null(), "{request}: {answer}");
            return answer["result"].clone();
        }
        panic!("{request}: no answer")
    }

    fn task(&self, id: &str) -> Conversation {
        serde_json::from_value(self.call(json!({"op": "get", "session": id}))).unwrap()
    }

    /// What the stand-in noted, in the task's folder.
    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join("project").join(name)).unwrap_or_default()
    }
}

/// The test's folder, out of /tmp: a held task's view has a /tmp of its own, and the stand-in must be in sight there.
fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Until `test` holds, within 30 seconds.
fn until(what: &str, mut test: impl FnMut() -> bool) {
    let by = Instant::now() + Duration::from_secs(30);
    while !test() {
        assert!(Instant::now() < by, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn said(task: &Conversation, words: &str) -> bool {
    task.items.iter().any(|i| matches!(&i.kind, ItemKind::Agent { text, .. } if text == words))
}

/// A connection on the CLI's socket, as `zero run` holds one while its run goes: what it read until it closed.
fn listen(socket: PathBuf, request: Value) -> std::thread::JoinHandle<Vec<Value>> {
    let (tell, told) = std::sync::mpsc::channel();
    let reading = std::thread::spawn(move || {
        let mut stream = UnixStream::connect(socket).unwrap();
        stream.write_all(format!("{request}\n").as_bytes()).unwrap();
        let _ = tell.send(());
        // Its writing half stays open while it reads: closing it is how a waiting CLI hangs up.
        let lines = BufReader::new(stream.try_clone().unwrap()).lines();
        let read: Vec<Value> = lines.map_while(Result::ok).filter_map(|l| serde_json::from_str(&l).ok()).collect();
        drop(stream);
        read
    });
    told.recv().unwrap();
    reading
}

/// Requests sent one after another on both sockets until stopped, as agents' `zero` and the app keep sending them: how
/// many, and each that got no answer (refused, or the connection closed first).
struct Probe {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: std::thread::JoinHandle<(usize, Vec<String>)>,
}

fn probe(dir: &Path) -> Probe {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (until_stopped, dir) = (stop.clone(), dir.to_path_buf());
    let thread = std::thread::spawn(move || {
        let (mut asked, mut failed) = (0, vec![]);
        let one = |socket: &str, request: &str| -> Result<(), String> {
            let mut stream = UnixStream::connect(dir.join("zero").join(socket)).map_err(|e| format!("{socket}: {e}"))?;
            stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            stream.write_all(request.as_bytes()).map_err(|e| format!("{socket}: {e}"))?;
            let answered = BufReader::new(stream).lines().map_while(Result::ok).any(|l| l.contains("\"result\"") || l.contains("\"asks\""));
            if answered { Ok(()) } else { Err(format!("{socket}: closed with no answer")) }
        };
        while !until_stopped.load(std::sync::atomic::Ordering::Relaxed) {
            for (socket, request) in
                [("zerod.sock", "{\"id\":1,\"op\":\"restartStatus\"}\n"), ("zero.sock", "{\"op\":\"list\",\"open\":true}\n")]
            {
                asked += 1;
                if let Err(why) = one(socket, request) {
                    failed.push(why)
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        (asked, failed)
    });
    Probe { stop, thread }
}

impl Probe {
    fn stop(self) -> (usize, Vec<String>) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.thread.join().unwrap()
    }
}

/// How many descriptors a command zerod starts for the task has open (a watch's `ls /dev/fd`, into a file: told, it
/// would wait for the turn under way to end).
fn descriptors(zerod: &Zerod, id: &str, when: &str) -> String {
    let file = zerod.dir.join(format!("project/fds-{when}"));
    zerod.call(
        json!({"op": "watch", "session": id, "command": format!("ls /dev/fd | wc -l > '{}.part' && mv '{0}.part' '{0}'", file.display())}),
    );
    until(&format!("the descriptors {when} counted"), || file.exists());
    std::fs::read_to_string(file).unwrap().trim().to_string()
}

fn output(read: &[Value]) -> String {
    read.iter().filter(|m| m["op"] == "output").filter_map(|m| m["chunk"].as_str()).collect()
}

#[test]
fn a_graceful_restart_interrupts_nothing() {
    // Approving a run is Zero.app's, which the standalone has none of: there the rest is checked without one, its task
    // held in (Full access is the app's to give too).
    let approves = !zerod::own::STANDALONE;
    let dir = folder("graceful");
    let mut zerod = Zerod::start(&dir);
    let (release, pgids) = (dir.join("project/release"), dir.join("project/pgids"));
    let noted = format!("python3 -c 'import os; print(os.getpgrp())' >> '{}'", pgids.display());

    // The turn under way, its agent's command started.
    let project = dir.join("project");
    let id = under_way(&zerod, "full");

    // A run the user approved, going; the agent's `zero run` waiting on it.
    let approved = approves.then(|| {
        let run_command = format!("{noted}; echo before; while [ ! -e '{}' ]; do sleep 0.05; done; echo after; exit 7", release.display());
        let ask = json!({"id": "", "kind": "run", "title": "Count", "body": "", "options": ["Run", "Reject"], "command": run_command,
                     "cwd": project, "agent": {"name": "cli-agent", "host": "mac", "cwd": "/tmp"},
                     "createdAt": "2026-10-26T12:00:00Z", "expiresAt": "2026-10-26T12:00:00Z", "state": "waiting", "output": ""});
        let (created, cli) = {
            let mut stream = UnixStream::connect(dir.join("zero/zero.sock")).unwrap();
            stream.write_all(format!("{}\n", json!({"op": "create", "ask": ask})).as_bytes()).unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let created: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
            (created, (stream, lines))
        };
        let run = created["id"].as_str().unwrap().to_string();
        zerod.call(json!({"op": "choose", "ask": run, "option": 0}));
        let first = std::thread::spawn(move || {
            let (stream, lines) = cli;
            let read: Vec<Value> = lines.map_while(Result::ok).filter_map(|l| serde_json::from_str(&l).ok()).collect();
            drop(stream);
            read
        });
        (run, first)
    });

    // A watched command and a watched file.
    let watched = format!("{noted}; while [ ! -e '{}' ]; do sleep 0.05; done; echo watched; exit 3", release.display());
    zerod.call(json!({"op": "watch", "session": id, "command": watched}));
    let log = dir.join("build.log");
    std::fs::write(&log, "building\n").unwrap();
    zerod.call(json!({"op": "watchFile", "session": id, "watch": {"file": log, "done": "all done here"}}));

    // A dev server, answering: the tests' own stand-in. Not python's http.server: it binds, then looks its address up
    // (`socket.getfqdn`) before it listens, and a reverse lookup that hung on GitHub's Mac runner left its port bound and
    // never listening (the Mac workflow, 2026-12-30).
    let server = zerod.call(json!({"op": "serverStart", "session": id, "server": {"name": "grace",
        "command": format!("{noted}; exec {}", crate::servers::stand_in_command())}}));
    let port = server["port"].as_u64().unwrap() as u16;
    let by = Instant::now() + Duration::from_secs(30);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        if Instant::now() > by {
            // Why not: its row, its log and exit, what it noted, what its task was told and what zerod said.
            let rows = zerod.call(json!({"op": "servers"}));
            let files = std::fs::read_dir(dir.join("zero/data/servers")).into_iter().flatten().flatten().map(|e| e.path());
            let read = |p: PathBuf| format!("{}: {}", p.display(), std::fs::read_to_string(&p).unwrap_or_default());
            let logs: Vec<String> = files.filter(|p| p.extension().is_none_or(|e| e != "json")).map(read).collect();
            let said: Vec<String> = zerod.said.try_iter().collect();
            let (pgids, heard) = (zerod.file("pgids"), zerod.file("heard"));
            // Its processes (its group's) and what they listen on, as the kernel has them.
            let group = rows[0]["pgid"].as_u64().unwrap_or(0).to_string();
            let ps =
                Command::new("ps").args(["-A", "-o", "pid=,ppid=,pgid=,stat=,command="]).output().map(|o| o.stdout).unwrap_or_default();
            let ps: Vec<String> = String::from_utf8_lossy(&ps)
                .lines()
                .filter(|l| l.split_whitespace().nth(2) == Some(group.as_str()))
                .map(String::from)
                .collect();
            let lsof = Command::new("lsof").args(["-nP", "-a", "-g", &group, "-iTCP"]).output().map(|o| o.stdout).unwrap_or_default();
            let lsof = String::from_utf8_lossy(&lsof);
            panic!(
                "the server answering on {port}: {rows:#}\n{logs:#?}\nits group: {ps:#?}\nits sockets: {lsof}\npgids: {pgids}\nheard: {heard}\nzerod: {said:#?}"
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    until("the run going", || std::fs::read_to_string(&pgids).unwrap_or_default().lines().count() >= 2 + approves as usize);

    let fds_before = descriptors(&zerod, &id, "before");

    // The restart: the same process, serving again, and nobody asking meanwhile turned away.
    let probing = probe(&dir);
    let checked = zerod.restart();
    for live in ["1 agents", if approves { "1 runs" } else { "0 runs" }, "1 servers"] {
        assert!(checked.contains(live), "the check counts {live}: {checked}");
    }
    // Both watches, and the descriptor count's own when it's still followed at the exec.
    let watches = checked.split(" watches").next().and_then(|s| s.rsplit(' ').next()).and_then(|n| n.parse::<u32>().ok());
    assert!(watches >= Some(2), "the check counts both watches: {checked}");
    zerod.serving("zerod never came back after its restart");
    std::thread::sleep(Duration::from_millis(500));
    let (asked, failed) = probing.stop();
    assert!(asked > 10 && failed.is_empty(), "{} of {asked} requests during the restart failed: {failed:?}", failed.len());
    assert!(zerod.child.try_wait().unwrap().is_none(), "the same zerod process");

    // Everything carries on to its end.
    std::fs::write(&release, "").unwrap();
    std::fs::write(&log, "building\nall done here\n").unwrap();
    carried_on(&zerod, &id);
    // The CLI's way (Asks.swift follow): its connection closed, it waits on the same ask again from what it printed.
    if let Some((run, first)) = approved {
        let before = first.join().unwrap();
        let after = listen(dir.join("zero/zero.sock"), json!({"op": "wait", "id": run, "from": output(&before).len()})).join().unwrap();
        let done = after.iter().find(|m| m["op"] == "done").unwrap_or_else(|| panic!("the run's end never came: {after:?}"));
        assert_eq!(done["ask"]["exitCode"], 7, "{done}");
        assert_eq!(output(&before) + &output(&after), "before\nafter\n", "the run's output, none lost and none twice");
    }
    let heard = || zerod.file("heard");
    until("the watched command's end told", || heard().contains("finished with exit 3") && heard().contains("watched"));
    until("the watched file's end told", || heard().contains("all done here"));
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok(), "the server still answers");
    // The agent's pipes the new build took over are its own: no command it starts after has them.
    assert_eq!(descriptors(&zerod, &id, "after"), fds_before, "a command started after the restart holds no descriptor of the agents'");
}

/// A task held in (bubblewrap on Linux, sandbox-exec on a Mac: the standalone's), its agent mid-turn: carried over as one
/// at Full access is. bwrap's --die-with-parent killed every held agent at the exec (2026-12-24, 270 processes on
/// compute): the parent it watches is the thread that started it, and an exec ends every thread but its own.
#[test]
fn a_graceful_restart_carries_a_held_task_over() {
    if !zerod::seatbelt::on() {
        return eprintln!("skipped: tasks are held in only by the standalone, where this machine can");
    }
    let dir = folder("graceful-held");
    let mut zerod = Zerod::start(&dir);
    let id = under_way(&zerod, "auto");
    let checked = zerod.restart();
    assert!(checked.contains("1 agents"), "{checked}");
    zerod.serving("zerod never came back after its restart");
    assert!(zerod.child.try_wait().unwrap().is_none(), "the same zerod process");
    std::fs::write(dir.join("project/release"), "").unwrap();
    carried_on(&zerod, &id);
}

/// A zerod killed (an OOM kill, a crash: no restart) leaves its agents running, held ones too, as bwrap no longer dies
/// with its parent: the next zerod ends each by the pid it kept (Session::end_left) before it resumes anything.
#[test]
fn a_held_agent_a_killed_zerod_left_is_ended_at_the_next_start() {
    if !zerod::seatbelt::on() {
        return eprintln!("skipped: tasks are held in only by the standalone, where this machine can");
    }
    let dir = folder("graceful-killed");
    let mut killed = Zerod::start(&dir);
    under_way(&killed, "auto");
    unsafe { libc::kill(killed.child.id() as i32, libc::SIGKILL) };
    killed.child.wait().unwrap();
    assert!(ticking(&killed), "left running by the zerod killed");
    let next = Zerod::start(&dir);
    until("the agent left ended by the next zerod", || !ticking(&next));
}

/// Stopping a task ends everything its agent started, its commands in groups and sessions of their own too. Held in on
/// Linux, the agent's view (bwrap's sandbox, in a session of its own) outlived every stop: 17 agents and their dev
/// servers on compute, re-parented to systemd, the outer bwraps zombies under zerod (2026-12-25).
fn stopped_ends_everything(name: &str, permissions: &str) {
    let dir = folder(name);
    let zerod = Zerod::start(&dir);
    let id = under_way(&zerod, permissions);
    zerod.call(json!({"op": "stop", "session": id}));
    until("the task offline", || zerod.task(&id).status == Status::Offline);
    assert!(!ticking(&zerod), "its command outlived the stop");
}

#[test]
fn stopping_a_task_ends_its_commands() {
    stopped_ends_everything("graceful-stop-full", "full");
}

#[test]
fn stopping_a_held_task_ends_its_view() {
    if !zerod::seatbelt::on() {
        return eprintln!("skipped: tasks are held in only by the standalone, where this machine can");
    }
    stopped_ends_everything("graceful-stop-held", "auto");
}

/// Whether a held task's agent runs in a view that ends with it: bubblewrap's pid namespace, under `zerod sandbox`
/// (bwrap.rs `supervise`). A Mac's Seatbelt profile limits what the agent does, not how long what it started lives: a
/// command in a session of its own outlives the agent there, as under Full access (left.rs keeps it running).
fn viewed() -> bool {
    zerod::seatbelt::on() && cfg!(target_os = "linux")
}

/// An agent that exits by itself while a command it started in a session of its own holds its output open: the task
/// goes offline all the same, as its process is gone (the Mac workflow hung on it, 2026-12-26), and the command runs
/// on, as left.rs has it, writing to that output after the task went offline.
#[test]
fn an_agent_that_exits_goes_offline_with_its_command_left_running() {
    let dir = folder("graceful-exit-full");
    let zerod = Zerod::start(&dir);
    let id = asked(&zerod, "full", "GRACEFUL-EXIT");
    std::fs::write(dir.join("project/exit"), "").unwrap();
    until("the task offline", || zerod.task(&id).status == Status::Offline);
    // Held in a view (the standalone on Linux holds even a Full task), the view ends it instead.
    if !viewed() {
        // A second of its writes to the agent's output after the task went offline (twenty), and still alive.
        std::thread::sleep(Duration::from_secs(1));
        assert!(ticking(&zerod), "the command it left runs on, its writes to the agent's output read");
    }
}

/// A held agent that exits by itself (a crash, the kernel's OOM kill) takes its view with it: bwrap's first process
/// went on holding what the agent started (dev servers on compute, 2026-12-25), out of every task's sight. On a Mac
/// (no view) the task goes offline and its command runs on.
#[test]
fn a_held_agent_that_exits_takes_its_view_with_it() {
    if !zerod::seatbelt::on() {
        return eprintln!("skipped: tasks are held in only by the standalone, where this machine can");
    }
    let dir = folder("graceful-exit-held");
    let zerod = Zerod::start(&dir);
    let id = asked(&zerod, "auto", "GRACEFUL-EXIT");
    std::fs::write(dir.join("project/exit"), "").unwrap();
    until("the task offline", || zerod.task(&id).status == Status::Offline);
    if viewed() {
        until("its command ended with it", || !ticking(&zerod));
    }
}

/// A held agent's process (the one zerod started, agent.json's) killed alone: the view goes with it, the task goes
/// offline, and nothing is left a zombie under zerod. On a Mac (no view) the task goes offline and its command runs on.
#[test]
fn a_held_agent_whose_process_is_killed_takes_its_view_with_it() {
    if !zerod::seatbelt::on() {
        return eprintln!("skipped: tasks are held in only by the standalone, where this machine can");
    }
    let dir = folder("graceful-kill-held");
    let zerod = Zerod::start(&dir);
    let id = under_way(&zerod, "auto");
    let kept: Value = serde_json::from_slice(&std::fs::read(dir.join(format!("zero/data/sessions/{id}/agent.json"))).unwrap()).unwrap();
    let pid = kept["pid"].as_i64().unwrap() as i32;
    unsafe { libc::kill(pid, libc::SIGKILL) };
    until("the task offline", || zerod.task(&id).status == Status::Offline);
    if viewed() {
        until("its command ended with it", || !ticking(&zerod));
    }
    #[cfg(target_os = "linux")]
    until("its process reaped", || !Path::new(&format!("/proc/{pid}")).exists());
}

/// A fresh restart (another process takes over: the Mac's Health button, the move to the LaunchAgent) hands no agent
/// to this pid, as the next zerod would end what it was handed: each turn is paused between steps instead, and the
/// next zerod carries it on with an agent of its own.
#[test]
fn a_fresh_restart_pauses_turns_for_the_next_zerod_to_carry_on() {
    let dir = folder("graceful-fresh");
    let mut zerod = Zerod::start(&dir);
    under_way(&zerod, "full");
    zerod.call(json!({"op": "restart", "args": {"fresh": true}}));
    let by = Instant::now() + Duration::from_secs(30);
    let said = loop {
        let line = zerod.said.recv_timeout(by.saturating_duration_since(Instant::now())).expect("zerod said it was restarting");
        if line.contains("restarting as the new build") {
            break line;
        }
    };
    assert!(said.contains("0 process(es) handed over, 1 turn(s) paused"), "{said}");
    until("zerod gone for the next", || zerod.child.try_wait().unwrap().is_some());
    assert!(!dir.join("zero/data/handoff.json").exists(), "nothing handed to a pid that won't be there");
    let _next = Zerod::start(&dir);
    until("the paused turn carried on by an agent of the next zerod's", || zerod.file("starts").lines().count() == 2);
}

/// A request zerod is answering as the restart comes (an agent's desktop_ call, Zero.app answering it a second later)
/// gets its answer before the exec, not a connection closed under it: a write it asked for may or may not have been
/// done, and the agent can't tell which (ipc::IN_FLIGHT).
#[test]
fn a_request_in_flight_is_answered_before_the_restart_execs() {
    // Attaching as the desktop is Zero.app's, which the standalone has none of.
    if zerod::own::STANDALONE {
        return eprintln!("skipped: the standalone has no Zero.app to answer a desktop call");
    }
    let dir = folder("graceful-in-flight");
    let zerod = Zerod::start(&dir);
    let started =
        zerod.call(json!({"op": "start", "provider": "claude", "cwd": dir.join("project"), "prompt": "hello", "permissions": "full"}));
    let id = started["session"].as_str().unwrap().to_string();
    until("the first turn over", || said(&zerod.task(&id), "heard") && zerod.task(&id).status != Status::Working);

    // Zero.app, as the desktop.
    let mut app = UnixStream::connect(dir.join("zero/zerod.sock")).unwrap();
    app.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    app.write_all(b"{\"id\":1,\"op\":\"desktopAttach\"}\n").unwrap();
    let mut pushed = BufReader::new(app.try_clone().unwrap()).lines();
    // Attached before the call: on its own connection, the call could otherwise come first and find no desktop.
    pushed.next().expect("desktopAttach answered").unwrap();
    // The agent's call, waiting on Zero.app.
    let asked =
        listen(dir.join("zero/zerod.sock"), json!({"id": 7, "op": "desktopCall", "session": id, "tool": "desktop_apps", "args": {}}));
    let call = loop {
        let message: Value = serde_json::from_str(&pushed.next().expect("the call pushed to Zero.app").unwrap()).unwrap();
        if !message["desktop"].is_null() {
            break message["desktop"]["call"].clone();
        }
    };

    zerod.call(json!({"op": "restart"}));
    let by = Instant::now() + Duration::from_secs(30);
    while !zerod
        .said
        .recv_timeout(by.saturating_duration_since(Instant::now()))
        .expect("zerod restarting")
        .contains("restarting as the new build")
    {}
    // Answered well after the restart stopped taking connections.
    std::thread::sleep(Duration::from_secs(1));
    // Not unwrapped: cut off, the call's own answer below says so.
    let _ = app.write_all(format!("{}\n", json!({"op": "desktopAnswer", "args": {"call": call, "result": {"apps": []}}})).as_bytes());
    let read = asked.join().unwrap();
    let answer = read.iter().find(|m| m["id"] == 7).unwrap_or_else(|| panic!("the call was cut off by the restart: {read:?}"));
    assert_eq!(answer["ok"], true, "{answer}");
    zerod.serving("zerod never came back after its restart");
}
