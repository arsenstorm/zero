//! Dev servers an agent started on its own (`bun run dev &`, not `zero server`): found by the task's ZERO_SESSION in
//! their environment once launchd has them, taken in as the task's servers, put to sleep when unused, and stopped
//! with their task. A listening process no agent started is never touched.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::servers::{World, get, tick, until_state, world};
use zerod::daemon::Daemon;
use zerod::left::{Finder, Root, Thing};
use zerod::servers::{Server, State};

/// A stand-in for a server slow to take $PORT that listens elsewhere first (an asset server at once, the app after a
/// build): another port now, its own 8 seconds on.
#[test]
#[ignore]
fn slow_stand_in() {
    let _early = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    std::thread::sleep(Duration::from_secs(8));
    let port: u16 = std::env::var("PORT").unwrap().parse().unwrap();
    let _own = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

/// A port nothing listens on now.
fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port()
}

/// The stand-in dev server, started as an agent's `nohup … &` leaves one: its command ends and launchd (or init)
/// takes it in. `session`: the ZERO_SESSION it inherits, none for one the user started. Its pid.
async fn left_running(port: u16, cwd: &std::path::Path, session: Option<&str>) -> u32 {
    started(&crate::servers::stand_in_command(), port, cwd, session).await
}

/// `command` left running as `left_running` leaves the stand-in: the pid of what launchd takes in.
async fn started(command: &str, port: u16, cwd: &std::path::Path, session: Option<&str>) -> u32 {
    let mut shell = tokio::process::Command::new("/bin/sh");
    let script = format!("nohup {command} >/dev/null 2>&1 & echo $!");
    shell.args(["-c", &script]).current_dir(cwd).env("PORT", port.to_string()).env_remove("ZERO_SESSION");
    if let Some(session) = session {
        shell.env("ZERO_SESSION", session);
    }
    let out = shell.output().await.unwrap();
    let pid = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
    for _ in 0..100 {
        if get(port).is_some() {
            return pid;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the stand-in never listened on {port}");
}

/// The stand-in run as `program` (a link to it by that name), as `started` takes a command.
fn as_program(w: &World, program: &str) -> String {
    let link = w.home.join(program);
    std::os::unix::fs::symlink(std::env::current_exe().unwrap(), &link).unwrap();
    format!("'{}' servers::stand_in --exact --ignored --test-threads=1 -q", link.display())
}

/// The server `task` has on `port`.
fn adopted(w: &World, task: &str, port: u16) -> Option<Server> {
    w.daemon.servers(Some(task)).into_iter().find(|s| s.port == port)
}

/// One look, as left.rs takes each few seconds: what each task left running, less what's taken in as servers.
fn look(daemon: &Daemon, finder: &mut Finder) -> BTreeMap<String, Vec<Thing>> {
    let roots: Vec<Root> = daemon.left_roots().into_iter().map(|t| Root { session: t.id, pid: t.pid, idle: t.idle }).collect();
    let mut found = finder.processes(&roots);
    daemon.adopt_servers(&mut found, true);
    found
}

fn alive(pid: u32) -> bool {
    std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim_start().starts_with('Z'))
}

/// Its first turn over: the task is between turns, as an agent that left a server running is.
async fn end_turn(w: &World) {
    while w.claude.lock().unwrap().is_empty() {
        tick().await;
    }
    let seen = w.claude.lock().unwrap()[0].clone();
    seen.say(serde_json::json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok"}));
}

#[tokio::test(start_paused = true)]
async fn a_server_an_agent_left_running_is_its_tasks_and_sleeps_when_unused() {
    let w = world("adopted-idle");
    let _idle = crate::servers::IDLE.lock().await;
    Daemon::set_server_idle_minutes(Some(1));
    let task = w.task();
    end_turn(&w).await;
    let (port, users, others, tool, cli) = (free_port(), free_port(), free_port(), free_port(), free_port());
    left_running(port, &w.project, Some(&task)).await;
    // A tool's daemon a build started (sccache's compile server): the task's, listening, and no dev server.
    let sccache = w.home.join("sccache");
    std::os::unix::fs::symlink(std::env::current_exe().unwrap(), &sccache).unwrap();
    let daemon = format!("'{}' servers::stand_in --exact --ignored --test-threads=1 -q", sccache.display());
    let tool_pid = started(&daemon, tool, &w.project, Some(&task)).await;
    // An agent CLI's own background service a command started (`opencode serve --service`): no dev server either.
    let cli_pid = started(&as_program(&w, "opencode.exe"), cli, &w.project, Some(&task)).await;
    // The user's own server, started in their terminal, and another Zero's task's: never this task's.
    let user_pid = left_running(users, &w.project, None).await;
    let other_pid = left_running(others, &w.project, Some("another-task")).await;

    let mut finder = Finder::default();
    let found = look(&w.daemon, &mut finder);
    let server = adopted(&w, &task, port).unwrap_or_else(|| panic!("taken in as its server: {:?}", w.daemon.servers(None)));
    assert_eq!((server.state, server.adopted, server.asleep), (State::Running, true, false), "{server:?}");
    assert_eq!(std::path::Path::new(&server.cwd).canonicalize().unwrap(), w.project.canonicalize().unwrap(), "its folder kept");
    assert!(server.command.contains("servers::stand_in"), "its command kept: {}", server.command);
    assert!(server.name.ends_with(&format!("-{port}")), "named by its folder and port: {}", server.name);
    let left: Vec<String> = found.get(&task).into_iter().flatten().map(|t| t.name.clone()).collect();
    assert!(left.len() == 2 && left.iter().any(|l| l.contains("sccache")) && left.iter().any(|l| l.contains("opencode")), "{left:?}");
    assert!(w.daemon.servers(None).iter().all(|s| ![users, others, tool, cli].contains(&s.port)), "{:?}", w.daemon.servers(None));
    look(&w.daemon, &mut finder);
    assert_eq!(w.daemon.servers(None).len(), 1, "taken in once");

    // A connection open to its port (a page's live reload): in use, however long.
    let open = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    for _ in 0..1500 {
        tick().await;
    }
    assert!(!adopted(&w, &task, port).unwrap().asleep, "a connection is open");
    drop(open);

    // Unused for the idle time, names resolving here or not: stopped, its record kept to start it again.
    let mut slept = None;
    for _ in 0..4000 {
        slept = adopted(&w, &task, port).filter(|s| s.asleep);
        if slept.is_some() {
            break;
        }
        tick().await;
    }
    let slept = slept.unwrap_or_else(|| panic!("a minute unused, and it still runs: {:?}", w.daemon.servers(None)));
    assert!(!alive(server.pid) && get(port).is_none(), "its process stopped");
    assert!(get(users).is_some() && get(others).is_some(), "nothing else stopped");

    // A turn in its task wakes it: started again by Zero, from its command in its folder, Zero's own from then on.
    w.daemon.send(&task, zerod::session::Message::text("check the page"), Default::default()).await.unwrap();
    let woken = until_state(&w.daemon, &task, &slept.name, State::Running).await;
    assert!(!woken.adopted && !woken.asleep, "{woken:?}");
    assert_eq!(get(port), Some(format!("hello from {}", slept.name)), "on its port again");
    w.daemon.stop_server(&task, &slept.name, false).await.unwrap();
    let _ = std::process::Command::new("kill").args([user_pid, other_pid, tool_pid, cli_pid].map(|p| p.to_string())).status();
    Daemon::set_server_idle_minutes(None);
}

#[tokio::test]
async fn putting_the_task_away_stops_a_server_it_left_running_and_only_that() {
    let w = world("adopted-archive");
    let task = w.task();
    let port = free_port();
    // Started by `sh -c '… &'`: it shares the test's process group, so stopping it by group would stop the test. And
    // under a shell that waits on it (`sh -c 'cd wt && bun run dev'`), whose environment macOS keeps to itself.
    let wrapped = format!("/bin/sh -c \"{}; :\"", crate::servers::stand_in_command());
    started(&wrapped, port, &w.project, Some(&task)).await;
    // Linux's list of children is a scan up to 100 ms old (uses.rs): one that just started is found by a later look.
    let mut finder = Finder::default();
    let mut found = look(&w.daemon, &mut finder);
    for _ in 0..10 {
        if adopted(&w, &task, port).is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
        found = look(&w.daemon, &mut finder);
    }
    let server = adopted(&w, &task, port).unwrap_or_else(|| panic!("taken in: {found:?}"));
    assert!(!found.contains_key(&task), "nothing of it left running: {found:?}");
    assert_eq!(server.pgid, 0, "it leads no group of its own: {server:?}");
    w.daemon.archive(&task).await.unwrap();
    for _ in 0..400 {
        if !alive(server.pid) && w.daemon.servers(None).is_empty() {
            break;
        }
        tick().await;
    }
    assert!(!alive(server.pid) && get(port).is_none(), "stopped with its task");
    assert!(w.daemon.servers(None).is_empty(), "and forgotten");
}

#[tokio::test(start_paused = true)]
async fn one_outside_its_tasks_folders_is_stopped_when_unused_and_the_task_told() {
    let w = world("adopted-outside");
    let _idle = crate::servers::IDLE.lock().await;
    Daemon::set_server_idle_minutes(Some(1));
    let task = w.task();
    end_turn(&w).await;
    // A worktree beside the task's folder, not under it.
    let worktree = w.home.join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    let port = free_port();
    left_running(port, &worktree, Some(&task)).await;
    look(&w.daemon, &mut Finder::default());
    let server = adopted(&w, &task, port).expect("taken in, wherever it runs");
    for _ in 0..4000 {
        if w.daemon.servers(None).is_empty() {
            break;
        }
        tick().await;
    }
    assert!(w.daemon.servers(None).is_empty(), "not Zero's to start again there: forgotten, {:?}", w.daemon.servers(None));
    assert!(!alive(server.pid), "stopped");
    let items = w.daemon.get(&task).unwrap().items;
    assert!(
        items.iter().any(|i| matches!(&i.kind, zerod::model::ItemKind::Notice { text, .. } if text.contains(&server.name))),
        "the task shows it was stopped: {items:?}"
    );
    Daemon::set_server_idle_minutes(None);
}

#[tokio::test]
async fn a_zero_server_that_listens_on_a_port_it_picks_is_found_there() {
    let w = world("picked-port");
    let task = w.task();
    // It ignores $PORT, as vite does with its 5173: Zero's port stays empty, the server answers on its own.
    let picked = free_port();
    let command = format!("PORT={picked} {}", crate::servers::stand_in_command());
    let given =
        w.daemon.start_server(&task, zerod::servers::Spec { name: "picked-web".into(), command, ..Default::default() }, false).unwrap();
    assert_ne!(given.port, picked);
    let server = until_state(&w.daemon, &task, "picked-web", State::Running).await;
    assert_eq!(server.port, picked, "its port read from its sockets: {server:?}");
    assert!(server.link.ends_with(&format!(":{picked}")), "its link too: {}", server.link);
    assert_eq!(get(picked), Some("hello from picked-web".into()));
    w.daemon.stop_server(&task, "picked-web", false).await.unwrap();
    assert_eq!(get(picked), None, "stopped");
}

#[tokio::test]
async fn a_zero_server_slow_to_take_its_port_keeps_it() {
    let w = world("slow-port");
    let task = w.task();
    let exe = std::env::current_exe().unwrap();
    let command = format!("'{}' adopted_servers::slow_stand_in --exact --ignored --test-threads=1 -q", exe.display());
    let given =
        w.daemon.start_server(&task, zerod::servers::Spec { name: "slow-web".into(), command, ..Default::default() }, false).unwrap();
    // Listening elsewhere first may move it there a while; once its own port answers, within the minute, it's that.
    let mut last = None;
    for _ in 0..600 {
        last = w.daemon.servers(Some(&task)).into_iter().find(|s| s.name == "slow-web");
        if last.as_ref().is_some_and(|s| {
            s.port == given.port && s.state == State::Running && std::net::TcpStream::connect(("127.0.0.1", given.port)).is_ok()
        }) {
            break;
        }
        tick().await;
        std::thread::sleep(Duration::from_millis(30));
    }
    let server = last.unwrap();
    let log = w.daemon.server_logs(&task, "slow-web", 20, true).unwrap_or_default();
    assert_eq!((server.port, server.state), (given.port, State::Running), "{server:?}\n{log}");
    w.daemon.stop_server(&task, "slow-web", false).await.unwrap();
}

#[tokio::test]
async fn one_taken_in_before_it_was_known_as_no_dev_server_is_let_go_untouched() {
    // A zerod before the rule took in an agent CLI's own background service: the next one forgets it, still running.
    let w = world("adopted-let-go");
    let task = w.task();
    let port = free_port();
    let pid = started(&as_program(&w, "opencode.exe"), port, &w.project, Some(&task)).await;
    let record = Server {
        id: "letgo1".into(),
        name: format!("project-{port}"),
        task: task.clone(),
        cwd: w.project.to_string_lossy().into_owned(),
        command: "opencode serve --service".into(),
        port,
        state: State::Running,
        link: format!("http://localhost:{port}"),
        from_task: true,
        pid,
        adopted: true,
        ..Default::default()
    };
    let home = w.home.clone();
    drop(w);
    std::fs::create_dir_all(home.join("servers")).unwrap();
    std::fs::write(home.join("servers/servers.json"), serde_json::to_vec(&[record]).unwrap()).unwrap();
    let next = Daemon::open(&home, crate::servers::runtime(&Default::default())).unwrap();
    for _ in 0..100 {
        if next.servers(None).is_empty() {
            break;
        }
        tick().await;
    }
    assert!(next.servers(None).is_empty(), "let go: {:?}", next.servers(None));
    for _ in 0..40 {
        tick().await;
    }
    assert!(get(port).is_some(), "and left running");
    let _ = std::process::Command::new("kill").arg(pid.to_string()).status();
}

#[tokio::test]
async fn a_tool_or_agent_cli_command_is_never_a_server_zero_starts_again() {
    // What a zerod before the rule left: the user's OpenCode service taken in and asleep, and the same service
    // started again by a wake as a Zero server of the task (no longer marked taken in).
    let w = world("adopted-never-again");
    let task = w.task();
    let (asleep_port, woken_port) = (free_port(), free_port());
    let woken_pid = started(&as_program(&w, "opencode.exe"), woken_port, &w.project, Some(&task)).await;
    let command = format!("'{}' serve --service", w.home.join("opencode.exe").display());
    let asleep = Server {
        id: "asleep1".into(),
        name: format!("home-{asleep_port}"),
        task: task.clone(),
        cwd: w.project.to_string_lossy().into_owned(),
        command: command.clone(),
        port: asleep_port,
        from_task: true,
        adopted: true,
        asleep: true,
        ..Default::default()
    };
    let woken = Server {
        id: "woken1".into(),
        name: format!("home-{woken_port}"),
        port: woken_port,
        state: State::Running,
        pid: woken_pid,
        adopted: false,
        asleep: false,
        ..asleep.clone()
    };
    let home = w.home.clone();
    drop(w);
    std::fs::create_dir_all(home.join("servers")).unwrap();
    std::fs::write(home.join("servers/servers.json"), serde_json::to_vec(&[asleep, woken]).unwrap()).unwrap();
    let next = Daemon::open(&home, crate::servers::runtime(&Default::default())).unwrap();
    // A turn would wake the asleep one: never started again, both forgotten.
    next.send(&task, zerod::session::Message::text("go on"), Default::default()).await.unwrap();
    for _ in 0..100 {
        if next.servers(None).is_empty() {
            break;
        }
        tick().await;
    }
    assert!(next.servers(None).is_empty(), "forgotten: {:?}", next.servers(None));
    for _ in 0..40 {
        tick().await;
    }
    assert!(get(asleep_port).is_none(), "the asleep one never started again");
    assert!(get(woken_port).is_some(), "the running one let go, still running");
    let _ = std::process::Command::new("kill").arg(woken_pid.to_string()).status();
}
