//! Dev servers Zero runs for tasks (servers.rs, `zero server`): started for a task in its folder or a worker's, owned
//! by zerod rather than the task's turn, on a port of their own, restarted when they exit, adopted by the next zerod,
//! and stopped when asked or when their task is put away.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::{Seen, play, temp_dir};
use serde_json::Value;
use zerod::daemon::{Daemon, Options, Runtime};
use zerod::model::{Conversation, Provider};
use zerod::servers::{Server, Spec, State};

/// A stand-in dev server for the tests here: answers every HTTP request on $PORT with its name, and prints a line
/// when it's listening, as a dev server does.
#[test]
#[ignore]
fn stand_in() {
    let port: u16 = std::env::var("PORT").unwrap().parse().unwrap();
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    println!("stand-in listening on {port}");
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut buffer = [0u8; 4096];
        let _ = stream.read(&mut buffer);
        let body = format!("hello from {}", std::env::var("ZERO_SERVER").unwrap_or_default());
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    }
}

pub(crate) fn stand_in_command() -> String {
    let exe = std::env::current_exe().unwrap();
    format!("'{}' servers::stand_in --exact --ignored --test-threads=1 -q --nocapture", exe.display())
}

pub(crate) struct World {
    pub daemon: Arc<Daemon>,
    pub home: std::path::PathBuf,
    pub project: std::path::PathBuf,
    pub claude: Arc<Mutex<Vec<Seen>>>,
}

pub(crate) fn world(name: &str) -> World {
    let home = temp_dir(name);
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = Arc::new(Mutex::new(vec![]));
    let daemon = Daemon::open(&home, runtime(&claude)).unwrap();
    World { daemon, home, project, claude }
}

pub(crate) fn runtime(claude: &Arc<Mutex<Vec<Seen>>>) -> Runtime {
    let seen = claude.clone();
    Arc::new(move |_: &Conversation, _: &std::path::Path, _: &[String]| {
        let (transport, recorder) = play(vec![]);
        seen.lock().unwrap().push(recorder);
        Ok(transport)
    })
}

impl World {
    pub(crate) fn task(&self) -> String {
        let options = Options { cwd: Some(self.project.to_str().unwrap().into()), ..Default::default() };
        self.daemon.start(Provider::Claude, "hi", options).unwrap()
    }

    /// What zerod said to `task` with `words` in it, once it has: to its agent, or kept for it (queued mid-turn).
    async fn told(&self, task: &str, words: &str) -> String {
        for _ in 0..4000 {
            let mut said: Vec<String> = (self.claude.lock().unwrap().iter())
                .flat_map(|seen| seen.all())
                .map(|m| m["message"]["content"].as_str().map(String::from).unwrap_or_else(|| m.to_string()))
                .collect();
            said.extend(std::fs::read_to_string(self.home.join("sessions").join(task).join("pending.json")));
            if let Some(line) = said.iter().rev().find(|line| line.contains(words)) {
                return line.clone();
            }
            tick().await;
        }
        let said: Vec<Value> = self.claude.lock().unwrap().iter().flat_map(|seen| seen.all()).collect();
        let pending = std::fs::read_to_string(self.home.join("sessions").join(task).join("pending.json")).unwrap_or_default();
        panic!("the task was never told {words:?}: its agent was sent {said:?}; kept for it: {pending}")
    }
}

// Each test names its servers apart: a name picks where a port is looked for, so two tests' "api" would race
// for the same one.

/// A tick of a wait: 50 ms of tokio's time, so zerod's timers go on (at once, on paused time), and 2 ms of real time
/// on top, as what's waited on is real processes, which paused time doesn't hurry.
pub(crate) async fn tick() {
    tokio::time::sleep(Duration::from_millis(50)).await;
    std::thread::sleep(Duration::from_millis(2));
}

/// Held by each test that sets the servers' idle time, one setting for the whole program (daemon/servers.rs): two
/// at once, the first done puts it back while the other still waits on it.
pub(crate) static IDLE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) fn spec(name: &str) -> Spec {
    Spec { name: name.into(), command: stand_in_command(), ..Default::default() }
}

/// The server once its state is `state`, for up to 20 seconds.
pub(crate) async fn until_state(daemon: &Daemon, task: &str, name: &str, state: State) -> Server {
    for _ in 0..4000 {
        if let Some(server) = daemon.servers(Some(task)).into_iter().find(|s| s.name == name && s.state == state) {
            return server;
        }
        tick().await;
    }
    panic!("{name} never got to {state:?}: {:?}", daemon.servers(Some(task)))
}

/// GET / on the port: the body, or None when nothing answers.
pub(crate) fn get(port: u16) -> Option<String> {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    write!(stream, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    answer.split_once("\r\n\r\n").map(|(_, body)| body.to_string())
}

#[tokio::test]
async fn a_server_starts_on_a_port_of_its_own_answers_and_stops() {
    let w = world("servers-start");
    let task = w.task();
    let started = w.daemon.start_server(&task, spec("api"), false).unwrap();
    assert!((41000..42000).contains(&started.port), "a port from Zero's range: {}", started.port);
    let server = until_state(&w.daemon, &task, "api", State::Running).await;
    assert_eq!(server.port, started.port);
    assert_eq!(server.link, format!("http://localhost:{}", server.port));
    assert_eq!(get(server.port).as_deref(), Some("hello from api"), "PORT and ZERO_SERVER given to the command");
    let listening = format!("stand-in listening on {}", server.port);
    for _ in 0..500 {
        if w.daemon.server_logs(&task, "api", 50, false).unwrap().contains(&listening) {
            break;
        }
        tick().await;
    }
    let logs = w.daemon.server_logs(&task, "api", 50, false).unwrap();
    assert!(logs.contains(&listening), "{logs}");

    let again = w.daemon.start_server(&task, spec("api"), false);
    assert!(again.is_err_and(|e| e.contains("api")), "a name is one server");

    w.daemon.stop_server(&task, "api", false).await.unwrap();
    assert!(w.daemon.servers(Some(&task)).is_empty());
    assert_eq!(get(server.port), None, "nothing listens once stopped");
}

#[tokio::test]
async fn a_port_given_is_used_and_the_command_gets_it_where_it_says_port() {
    let w = world("servers-port");
    let task = w.task();
    // Below the ephemeral ports: one the system handed out could be another test's connection by the time it starts.
    let free = |p: &u16| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok();
    let port = (20000 + (std::process::id() % 5000) as u16..30000).find(free).unwrap();
    let command = format!("PORT=0 {} # {{port}}", stand_in_command()).replace("PORT=0 ", "PORT={port} ");
    let server = w.daemon.start_server(&task, Spec { port: Some(port), command, ..spec("web") }, false).unwrap();
    assert_eq!(server.port, port);
    until_state(&w.daemon, &task, "web", State::Running).await;
    assert_eq!(get(port).as_deref(), Some("hello from web"));
    w.daemon.stop_server(&task, "web", false).await.unwrap();
}

#[tokio::test]
async fn a_port_in_use_is_refused() {
    let w = world("servers-held");
    let task = w.task();
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let refused = w.daemon.start_server(&task, Spec { port: Some(port), ..spec("api") }, false);
    assert!(refused.is_err_and(|e| e.contains(&port.to_string()) && e.contains("in use")));
    assert!(w.daemon.servers(Some(&task)).is_empty());
}

#[tokio::test]
async fn a_task_runs_servers_in_its_own_or_its_workers_folders_and_its_tree_sees_them() {
    let w = world("servers-tree");
    let lead = w.task();
    let theirs = temp_dir("servers-tree-worker");
    let worker = w
        .daemon
        .spawn(&lead, Provider::Claude, "design", Options { cwd: Some(theirs.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    let elsewhere = temp_dir("servers-tree-elsewhere");

    let outside = w.daemon.start_server(&lead, Spec { cwd: Some(elsewhere.to_str().unwrap().into()), ..spec("web") }, true);
    assert!(outside.is_err_and(|e| e.contains("folder")), "a task's server runs where its work is");
    let in_worker = Spec { cwd: Some(theirs.to_str().unwrap().into()), ..spec("web-2") };
    w.daemon.start_server(&lead, in_worker, true).expect("the lead runs one in its worker's folder");
    let from_worker = w.daemon.start_server(&worker, Spec { cwd: Some(w.project.to_str().unwrap().into()), ..spec("api") }, true);
    assert!(from_worker.is_err(), "a worker doesn't reach its lead's folder");

    let seen: Vec<String> = w.daemon.servers(Some(&worker)).into_iter().map(|s| s.name).collect();
    assert_eq!(seen, ["web-2"], "a worker sees its lead's servers");
    let stopped = w.daemon.stop_server(&worker, "web-2", true).await;
    assert!(stopped.is_err(), "but stops only its own");
    w.daemon.stop_server(&lead, "web-2", true).await.unwrap();
}

/// A worktree of a repository the task's tree works in is its work too, wherever it is (`git worktree add ../wt`): its
/// server runs there. A folder whose `.git` only claims it, with no link back from the repository, is not.
#[tokio::test]
async fn a_task_runs_a_server_in_a_worktree_of_its_repository_outside_its_folder() {
    let w = world("servers-worktree");
    let lead = w.task();
    let git = |dir: &std::path::Path, args: &[&str]| {
        let ran = std::process::Command::new("git").current_dir(dir).args(args).output().unwrap();
        assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    };
    git(&w.project, &["init", "-q"]);
    git(&w.project, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "first"]);
    let tree = temp_dir("servers-worktree-wt").join("wt");
    git(&w.project, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    let there = Spec { cwd: Some(tree.to_str().unwrap().into()), ..spec("wt-web") };
    w.daemon.start_server(&lead, there, true).expect("a worktree of its repository");
    until_state(&w.daemon, &lead, "wt-web", State::Running).await;
    w.daemon.stop_server(&lead, "wt-web", true).await.unwrap();

    let claims = temp_dir("servers-worktree-claims");
    std::fs::write(claims.join(".git"), format!("gitdir: {}/.git/worktrees/wt\n", w.project.display())).unwrap();
    let claimed = w.daemon.start_server(&lead, Spec { cwd: Some(claims.to_str().unwrap().into()), ..spec("wt-claim") }, true);
    assert!(claimed.is_err_and(|e| e.contains("folder")), "no link back from the repository");

    let options =
        Options { cwd: Some(w.project.to_str().unwrap().into()), permissions: Some(zerod::model::Permissions::Full), ..Default::default() };
    let full = w.daemon.start(Provider::Claude, "hi", options).unwrap();
    let anywhere = Spec { cwd: Some(claims.to_str().unwrap().into()), ..spec("wt-full") };
    w.daemon.start_server(&full, anywhere, true).expect("a Full access task runs one anywhere");
    w.daemon.stop_server(&full, "wt-full", true).await.unwrap();
}

/// Codex runs Zero's check of its shell commands only once the user trusts it (codex::HOOK): asked once per hash, on a
/// card naming the file and the entry. "Not now" is kept, so it isn't asked again; a yes isn't taken for a no.
#[tokio::test]
async fn the_user_is_asked_once_to_trust_zeros_codex_hook() {
    use zerod::codex::{HookTrust, ask_trust};
    let w = world("servers-hook-trust");
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    inbox.configure(Duration::from_millis(20), 600);
    zerod::server::ask_codex_hook_trust(&w.daemon, &inbox);
    let task = w.task();
    let trust = |hash: &str| HookTrust {
        task: task.clone(),
        key: "/<session-flags>/config.toml:pre_tool_use:0:0".into(),
        hash: hash.into(),
        config: "/Users/u/.codex/config.toml".into(),
    };
    let card = |hash: &str| inbox.open_asks().into_iter().filter(|a| a.body.contains(hash)).collect::<Vec<_>>();
    ask_trust(trust("sha256:one"));
    ask_trust(trust("sha256:one"));
    let asked = card("sha256:one");
    assert_eq!(asked.len(), 1, "one card while it's open");
    assert_eq!(
        (asked[0].title.as_str(), &asked[0].options[..]),
        ("Let Zero check Codex's shell commands?", &["Trust it".to_string(), "Not now".into()][..])
    );
    for named in ["/Users/u/.codex/config.toml", "[hooks.state.\"/<session-flags>/config.toml:pre_tool_use:0:0\"]", "zero server check"] {
        assert!(asked[0].body.contains(named), "the card says {named}: {}", asked[0].body);
    }
    inbox.choose(&asked[0].id, 1);
    for _ in 0..200 {
        if std::fs::read_to_string(w.home.join("codex-hook.json")).is_ok_and(|t| t.contains("sha256:one")) {
            break;
        }
        tick().await;
    }
    ask_trust(trust("sha256:one"));
    assert!(card("sha256:one").is_empty(), "not now is kept");
    ask_trust(trust("sha256:two"));
    assert_eq!(card("sha256:two").len(), 1, "a changed hook is asked about again");

    // A worker's: the card is still the user's, never its lead's to answer.
    let worker = w.daemon.spawn(&task, Provider::Claude, "fix", Options::default()).unwrap();
    ask_trust(HookTrust { task: worker.clone(), ..trust("sha256:three") });
    let asked = card("sha256:three");
    assert_eq!(asked.len(), 1, "the user is asked");
    assert_eq!(asked[0].agent.name, format!("zerod-{worker}"), "about the worker");
}

#[tokio::test]
async fn a_server_outlives_its_zerod_and_the_next_one_adopts_it() {
    let w = world("servers-adopt");
    let task = w.task();
    w.daemon.start_server(&task, spec("adopted"), false).unwrap();
    let before = until_state(&w.daemon, &task, "adopted", State::Running).await;
    let home = w.home.clone();
    drop(w);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(get(before.port).as_deref(), Some("hello from adopted"), "still running with no zerod");

    let next = Daemon::open(&home, runtime(&Default::default())).unwrap();
    let after = until_state(&next, &task, "adopted", State::Running).await;
    assert_eq!((after.port, after.pid), (before.port, before.pid), "the same process, adopted, not started again");
    next.stop_server(&task, "adopted", false).await.unwrap();
    assert_eq!(get(before.port), None);
}

#[tokio::test(start_paused = true)]
async fn a_server_that_keeps_exiting_is_restarted_then_failed_and_its_task_told() {
    let w = world("servers-failing");
    let task = w.task();
    let spec = Spec { command: "echo cannot find module vite; exit 3".into(), ..spec("web") };
    w.daemon.start_server(&task, spec, false).unwrap();
    let failed = until_state(&w.daemon, &task, "web", State::Failed).await;
    assert_eq!(failed.restarts, 2, "started three times in all");
    let told = w.told(&task, "exited 3 times").await;
    assert!(told.contains("exited 3 times") && told.contains("cannot find module vite"), "{told}");
}

#[tokio::test(start_paused = true)]
async fn a_server_that_never_listens_is_told_once() {
    let w = world("servers-unready");
    let task = w.task();
    w.daemon.start_server(&task, Spec { command: "echo compiling; sleep 600".into(), ..spec("compiler") }, false).unwrap();
    // A name no other test uses: its port is its own, so no other test's server answers on it.
    // Its line printed before Zero looks: on paused time its minute goes by at Zero's first look.
    std::thread::sleep(Duration::from_millis(1000));
    let told = w.told(&task, "isn't ready").await;
    assert!(told.contains("compiler") && told.contains("compiling"), "{told}");
    assert_eq!(w.daemon.servers(Some(&task))[0].state, State::Starting);
    w.daemon.stop_server(&task, "compiler", false).await.unwrap();
}

#[tokio::test]
async fn putting_the_task_away_stops_its_servers() {
    let w = world("servers-archive");
    let task = w.task();
    w.daemon.start_server(&task, spec("archived"), false).unwrap();
    let server = until_state(&w.daemon, &task, "archived", State::Running).await;
    w.daemon.archive(&task).await.unwrap();
    for _ in 0..1000 {
        if get(server.port).is_none() && w.daemon.servers(None).is_empty() {
            return;
        }
        tick().await;
    }
    panic!("still running: {:?}", w.daemon.servers(None));
}

#[tokio::test]
async fn a_port_zero_did_not_start_is_exposed_by_the_user_or_a_full_access_task() {
    let w = world("servers-expose");
    let task = w.task();
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let refused = w.daemon.expose_server(&task, "defense", port, vec![], true);
    assert!(refused.is_err(), "an Auto task exposes no port of anyone's");
    let exposed = w.daemon.expose_server(&task, "defense", port, vec!["defense.betterstack.test".into()], false).unwrap();
    assert_eq!((exposed.state, exposed.port), (State::Exposed, port));
    assert_eq!(w.daemon.servers(Some(&task))[0].hosts, ["defense.betterstack.test"]);
    w.daemon.stop_server(&task, "defense", false).await.unwrap();
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok(), "an exposed port's process is never Zero's to stop");
}

/// The page's list has every linked machine's servers, each with its machine and its task as `id@machine`; their
/// logs, restart and stop go to the server's machine, as a remote task's ops do.
#[tokio::test]
async fn the_page_lists_every_linked_machines_servers_and_reaches_them_there() {
    let (a, b, _links) = crate::cross_machine::linked_pair("servers-linked").await;
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let there = b.task().await;
    b.zerod.daemon.expose_server(&there, "defense", port, vec![], false).unwrap();
    let here = a.task().await;
    a.zerod.daemon.expose_server(&here, "web", port, vec![], false).unwrap();

    let listed = crate::tunnel::call(&a.socket, serde_json::json!({"op": "servers"})).await.unwrap();
    let row = |name: &str| listed.as_array().unwrap().iter().find(|s| s["name"] == name).cloned().unwrap_or_default();
    assert_eq!(row("web")["task"], here.as_str(), "{listed}");
    assert!(row("web")["machine"].as_str().is_some_and(|m| !m.is_empty()), "{listed}");
    let remote = format!("{there}@{}", b.short());
    assert_eq!(row("defense")["task"], remote.as_str(), "{listed}");
    assert_eq!(row("defense")["machine"], format!("Mac {}", b.short()), "named as this machine names it");
    assert_eq!(listed.as_array().unwrap().len(), 2, "each machine's own, once: {listed}");

    let at = |op: &str| serde_json::json!({"op": op, "session": remote, "server": {"name": "defense"}});
    let logs = crate::tunnel::call(&a.socket, at("serverLogs")).await.unwrap();
    assert!(logs["log"].is_string(), "{logs}");
    crate::tunnel::call(&a.socket, at("serverStop")).await.unwrap();
    assert!(b.zerod.daemon.servers(None).iter().all(|s| s.name != "defense"), "stopped there");
    assert_eq!(a.zerod.daemon.servers(None).len(), 1, "not here");
}

#[tokio::test(start_paused = true)]
async fn a_server_unused_for_the_idle_time_sleeps_unless_kept_alive() {
    let _idle = IDLE.lock().await;
    let w = world("servers-idle");
    Daemon::set_server_idle_minutes(Some(1));
    w.daemon.names.noted(true, false);
    let task = w.task();
    w.daemon.start_server(&task, spec("idle-web"), false).unwrap();
    w.daemon.start_server(&task, Spec { keep_alive: true, ..spec("idle-kept") }, false).unwrap();
    let web = until_state(&w.daemon, &task, "idle-web", State::Running).await;
    let kept = until_state(&w.daemon, &task, "idle-kept", State::Running).await;
    let asleep = |name: &str| w.daemon.servers(Some(&task)).into_iter().any(|s| s.name == name && s.asleep);
    // A turn under way in its tree (its agent's curl or browser tests reach it on its port, which Zero doesn't see):
    // it stays up, however long.
    for _ in 0..1500 {
        tick().await;
    }
    assert!(!asleep("idle-web"), "a turn runs: {:?}", w.daemon.servers(Some(&task)));
    let seen = w.claude.lock().unwrap()[0].clone();
    seen.say(serde_json::json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok"}));
    // A connection open (a page's live reload) keeps it awake, however long.
    let open = w.daemon.reach_server(web.port).await;
    for _ in 0..1500 {
        tick().await;
    }
    assert!(!asleep("idle-web"), "a connection is open: {:?}", w.daemon.servers(Some(&task)));
    drop(open);
    // Names don't resolve here: its link is localhost, which can't wake it, so it never sleeps, however long.
    w.daemon.names.noted(false, false);
    for _ in 0..1500 {
        tick().await;
    }
    let web_now = w.daemon.servers(Some(&task)).into_iter().find(|s| s.name == "idle-web").unwrap();
    assert!(!web_now.asleep && web_now.link.starts_with("http://localhost:"), "names don't resolve: {web_now:?}");
    w.daemon.names.noted(true, false);

    let mut slept = None;
    for _ in 0..4000 {
        slept = w.daemon.servers(Some(&task)).into_iter().find(|s| s.name == "idle-web" && s.asleep);
        if slept.is_some() {
            break;
        }
        tick().await;
    }
    let slept = slept.unwrap_or_else(|| panic!("a minute unused, and it still runs: {:?}", w.daemon.servers(Some(&task))));
    assert_eq!((slept.port, slept.link.contains("idle-web.")), (web.port, true), "its name and port kept");
    assert_eq!(get(web.port), None, "its process stopped");
    let still = w.daemon.servers(Some(&task)).into_iter().find(|s| s.name == "idle-kept").unwrap();
    assert!(!still.asleep && get(kept.port).is_some(), "kept alive: {still:?}");

    // Restarted while asleep: it runs again, awake.
    w.daemon.restart_server(&task, "idle-web", false).await.unwrap();
    assert!(!asleep("idle-web"), "restarted: {:?}", w.daemon.servers(Some(&task)));
    until_state(&w.daemon, &task, "idle-web", State::Running).await;
    for _ in 0..4000 {
        if asleep("idle-web") {
            break;
        }
        tick().await;
    }
    assert!(asleep("idle-web"), "unused again: {:?}", w.daemon.servers(Some(&task)));

    // A turn starting in its tree wakes it, as its agent may reach it on its port.
    w.daemon.send(&task, zerod::session::Message::text("check the page"), Default::default()).await.unwrap();
    until_state(&w.daemon, &task, "idle-web", State::Running).await;
    assert!(get(web.port).is_some(), "woken for the turn");
    Daemon::set_server_idle_minutes(None);
}

#[tokio::test]
async fn a_request_to_an_asleep_servers_name_starts_it_and_waits_for_it() {
    let m = Arc::new(crate::federation::mac("servers-wake").await);
    let (_, tls) = crate::local_names::listen(&m).await;
    m.zerod.daemon.names.noted(true, false);
    let task = m.task().await;
    let daemon = &m.zerod.daemon;
    daemon.start_server(&task, spec("wake-web"), false).unwrap();
    let server = until_state(daemon, &task, "wake-web", State::Running).await;
    daemon.sleep_server(&server.id).await;
    assert!(daemon.servers(Some(&task))[0].asleep);
    assert_eq!(get(server.port), None);

    // A page's first load: several connections at once, one start, each answered once it listens.
    let name = format!("wake-web.{}.zero.test", zerod::local_names::machine());
    let mut loads = tokio::task::JoinSet::new();
    for path in ["/", "/app.js", "/app.css"] {
        let (m, name) = (m.clone(), name.clone());
        loads.spawn(async move {
            let mut stream = crate::local_names::connect_to(&m, tls, &name).await.unwrap();
            let get = format!("GET {path} HTTP/1.1\r\nHost: {name}\r\n\r\n");
            tokio::io::AsyncWriteExt::write_all(&mut stream, get.as_bytes()).await.unwrap();
            crate::local_names::response(&mut stream).await
        });
    }
    while let Some(answer) = loads.join_next().await {
        assert_eq!(answer.unwrap(), ("HTTP/1.1 200 OK".to_string(), "hello from wake-web".to_string()));
    }
    let now = daemon.servers(Some(&task)).remove(0);
    assert_eq!((now.asleep, now.state, now.restarts), (false, State::Running, 0), "{now:?}");
}
