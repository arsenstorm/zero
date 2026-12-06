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
