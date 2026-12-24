//! zerod's local sockets (ipc.rs): a Unix socket, or on Windows a named pipe named after the same path. These run on
//! every system, Windows included (plan-windows.md 1.1).

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use zerod::ipc;

fn temp(name: &str) -> std::path::PathBuf {
    let dir = crate::common::temp::root().join(format!("ipc-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn a_line_sent_on_a_connection_comes_back_on_it() {
    let socket = temp("echo").join("zerod.sock");
    let mut listener = ipc::Listener::bind(&socket).await.unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let (read, mut write) = tokio::io::split(stream);
                let mut lines = BufReader::new(read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    write.write_all(format!("{line}!\n").as_bytes()).await.unwrap();
                }
            });
        }
    });
    // Two clients at once: each is served on an instance of its own.
    let (mut one, mut two) = (ipc::connect(&socket).await.unwrap(), ipc::connect(&socket).await.unwrap());
    one.write_all(b"one\n").await.unwrap();
    two.write_all(b"two\n").await.unwrap();
    let mut heard = String::new();
    BufReader::new(&mut two).read_line(&mut heard).await.unwrap();
    assert_eq!(heard, "two!\n");
    heard.clear();
    BufReader::new(&mut one).read_line(&mut heard).await.unwrap();
    assert_eq!(heard, "one!\n");
}

#[tokio::test]
async fn nothing_listening_is_a_refused_connection() {
    assert!(ipc::connect(&temp("none").join("zerod.sock")).await.is_err());
}

/// The `zero` crate names the same pipe for the same path (its sys.rs has this case too): the two must agree.
#[test]
fn windows_names_a_pipe_after_its_path_whatever_its_case_and_slashes() {
    let name = r"\\.\pipe\zero-2342bb61a0e30885-zerod";
    assert_eq!(ipc::pipe_name(std::path::Path::new(r"C:\Users\A\.zero\zerod.sock")), name);
    assert_eq!(ipc::pipe_name(std::path::Path::new("c:/users/a/.zero/zerod.sock")), name);
    assert_eq!(ipc::pipe_name(std::path::Path::new(name)), name, "a pipe's name is kept");
}

/// Its pipe already taken (another zerod, or anyone squatting it), a second listener waits a few seconds for it, then
/// gives up rather than share it.
#[cfg(windows)]
#[tokio::test]
async fn a_pipe_in_use_is_never_shared() {
    let socket = temp("taken").join("zerod.sock");
    let _first = ipc::Listener::bind(&socket).await.unwrap();
    assert!(ipc::Listener::bind(&socket).await.is_err());
}

/// The socket is the owner's alone: whoever can write to it runs agents.
#[cfg(unix)]
#[tokio::test]
async fn the_socket_is_the_owners_alone() {
    use std::os::unix::fs::PermissionsExt;
    let socket = temp("mode").join("zerod.sock");
    let _listener = ipc::Listener::bind(&socket).await.unwrap();
    assert_eq!(std::fs::metadata(&socket).unwrap().permissions().mode() & 0o777, 0o600);
}

/// A restart waits for the requests in flight to be answered, but not past its limit: one slower is cut off.
#[tokio::test(start_paused = true)]
async fn a_restart_waits_for_requests_in_flight_but_not_forever() {
    let in_flight = Arc::new(zerod::ipc::InFlight::default());
    let busy = in_flight.busy();
    let waiting = tokio::spawn({
        let in_flight = in_flight.clone();
        async move { in_flight.idle(Duration::from_secs(10)).await }
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!waiting.is_finished(), "a request is still being answered");
    drop(busy);
    assert!(waiting.await.unwrap(), "answered: nothing in flight");
    let _stuck = in_flight.busy();
    let started = tokio::time::Instant::now();
    assert!(!in_flight.idle(Duration::from_secs(10)).await, "one slower than the limit");
    assert!(started.elapsed() >= Duration::from_secs(10), "waited out");
}
