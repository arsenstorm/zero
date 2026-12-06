//! zerod on Windows (build-dev/web/plan-windows.md): what has no Windows form yet is refused, not faked, and what
//! Windows does differently. These run on every system, each saying what that system does.

use std::path::PathBuf;

/// Windows' canonical paths are verbatim (`\\?\C:\…`): shown, put on PATH or turned into Claude Code's folder name,
/// they're the plain path. A network share's verbatim path is kept whole.
#[test]
fn a_verbatim_path_is_shown_plain() {
    assert_eq!(zerod::sys::plain(PathBuf::from(r"\\?\C:\Users\a\proj")), PathBuf::from(r"C:\Users\a\proj"));
    assert_eq!(zerod::sys::plain(PathBuf::from(r"\\?\UNC\server\share")), PathBuf::from(r"\\?\UNC\server\share"));
    assert_eq!(zerod::sys::plain(PathBuf::from("/Users/a/proj")), PathBuf::from("/Users/a/proj"));
}

/// Claude Code names a project's folder after its path with every other character a dash: `C:\Users\a\proj` is
/// `C--Users-a-proj`, which a verbatim path would have made `----C--Users-a-proj`.
#[cfg(windows)]
#[test]
fn claudes_folder_for_a_windows_path_is_claudes_own_name() {
    let folder = std::env::temp_dir().join(format!("zerod-claude-folder-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let named = zerod::handoff::claude_folder(std::path::Path::new(r"C:\home"), &folder.to_string_lossy());
    let name = named.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with(&folder.to_string_lossy()[..1]) && !name.starts_with('-'), "{name}");
}

/// A process inside a task is found by its parents, as on macOS: the agents' `zero` speaks for its own task.
#[cfg(windows)]
#[test]
fn a_process_descends_from_the_one_that_started_it() {
    let me = std::process::id() as i32;
    let parent = zerod::sys::parent_id() as i32;
    assert!(zerod::peer::descends_from(me, parent));
    assert!(zerod::peer::descends_from(me, me));
    assert!(!zerod::peer::descends_from(parent, me));
}

/// A named pipe tells the server its client's pid: the peer token a task is found by.
#[cfg(windows)]
#[tokio::test]
async fn a_pipes_peer_is_its_clients_pid() {
    let socket = std::env::temp_dir().join(format!("zerod-peer-{}", std::process::id())).join("zerod.sock");
    let mut listener = zerod::ipc::Listener::bind(&socket).await.unwrap();
    let accepted = tokio::spawn(async move { listener.accept().await.unwrap().1 });
    let _client = zerod::ipc::connect(&socket).await.unwrap();
    assert_eq!(accepted.await.unwrap().map(|token| token[5]), Some(std::process::id()));
}

/// A task's job is named after zerod's home and the task, so two zerods (the user's, Zero Dev's) never share one.
#[test]
fn a_tasks_job_is_named_after_its_home_and_task() {
    let name = zerod::sys::job_name(std::path::Path::new("/home/a/.zero"), "t1");
    assert!(name.starts_with(r"Local\zero-") && name.ends_with("-t1"), "{name}");
    assert_ne!(name, zerod::sys::job_name(std::path::Path::new("/home/b/.zero"), "t1"));
}

/// Waits up to 30 s for `done`.
#[cfg(windows)]
async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..300 {
        if done() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("{what} didn't happen in 30 s");
}

/// An agent started as zerod starts one, whose shell starts a child and ends at once: the agent's pid, and the child's,
/// which no parent names any more.
#[cfg(windows)]
async fn an_orphan_in_a_task(task: &str) -> (zerod::session::Transport, i32, Vec<u32>) {
    let comspec = std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into());
    let argv = [comspec.as_str(), "/c", "start /b ping -n 120 127.0.0.1"].map(String::from);
    let agent = zerod::process::spawn(&argv, &std::env::temp_dir(), task, None).expect("the agent starts");
    let lead = agent.pid().expect("the agent has a pid");
    until("the agent's shell ending", || !zerod::sys::alive(lead as u32)).await;
    let left = zerod::sys::job_members(lead as u32).expect("the agent leads a job");
    assert!(!left.is_empty(), "what the shell started is still in the agent's job");
    (agent, lead, left)
}

/// A child's child that outlives its parent ends with the task's job: taskkill's walk by parents would miss it.
#[cfg(windows)]
#[tokio::test]
async fn a_childs_child_that_outlives_its_parent_ends_with_the_job() {
    let (_agent, lead, left) = an_orphan_in_a_task(&format!("jobs-orphan-{}", std::process::id())).await;
    assert_eq!(zerod::sys::kill(-lead, zerod::sys::SIGKILL), 0, "the job is ended");
    until("every process in the job ending", || left.iter().all(|&pid| !zerod::sys::alive(pid))).await;
}

/// A process in a task's job is inside the task, whether or not its parent is still there; one outside it isn't.
#[cfg(windows)]
#[tokio::test]
async fn a_process_in_a_tasks_job_is_inside_the_task() {
    let (_agent, lead, left) = an_orphan_in_a_task(&format!("jobs-peer-{}", std::process::id())).await;
    for &pid in &left {
        assert!(zerod::peer::descends_from(pid as i32, lead), "{pid} in the job of {lead} is inside its task");
    }
    assert!(!zerod::peer::descends_from(std::process::id() as i32, lead), "the test itself isn't in the task");
    zerod::sys::kill(-lead, zerod::sys::SIGKILL);
}
