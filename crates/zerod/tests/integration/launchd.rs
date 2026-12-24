//! zerod as launchd's LaunchAgent (`--launchd`): it logs beside its home, waits for a zerod that's on its way out to
//! let go of the home, and a fresh restart ends so that launchd starts it again.

use std::io::Write;
use std::process::{Child, Command, Stdio};

use crate::common::Started;
use std::time::{Duration, Instant};

use crate::common::temp_dir;

fn zerod(dir: &std::path::Path, launchd: bool) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_zerod"));
    if launchd {
        command.arg("--launchd");
    }
    command
        .args(["--home", dir.join("data").to_str().unwrap(), "--socket", dir.join("zerod.sock").to_str().unwrap()])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn until(mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn answers(dir: &std::path::Path) -> bool {
    std::os::unix::net::UnixStream::connect(dir.join("zerod.sock")).is_ok()
}

fn ended(child: &mut Child) -> Option<i32> {
    let mut code = None;
    until(|| {
        code = child.try_wait().unwrap().map(|s| s.code().unwrap_or(-1));
        code.is_some()
    });
    code
}

#[test]
fn under_launchd_zerod_logs_beside_its_home() {
    let dir = temp_dir("launchd-log");
    let mut child = zerod(&dir, true).spawn().map(Started).unwrap();
    let log = dir.join("zerod.log");
    assert!(until(|| std::fs::read_to_string(&log).is_ok_and(|l| l.contains("listening on"))), "zerod.log has its start");
    child.kill().unwrap();
    child.wait().unwrap();
    // Each line dated, so a fault in it can be: "2026-12-03T09:25:00Z zerod: …".
    for line in std::fs::read_to_string(&log).unwrap().lines() {
        let (when, rest) = line.split_once(' ').unwrap_or_default();
        assert!(zerod::ask::Time::parse(when).is_some() && when.ends_with('Z') && rest.starts_with("zerod: "), "{line}");
    }
}

#[test]
fn under_launchd_zerod_waits_for_the_one_leaving_to_let_go_of_the_home() {
    let dir = temp_dir("launchd-lock");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let held = std::fs::File::create(dir.join("data/zerod.lock")).unwrap();
    held.lock().unwrap();
    let mut child = zerod(&dir, true).spawn().map(Started).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(child.try_wait().unwrap().is_none(), "still waiting, not gone");
    drop(held);
    assert!(until(|| answers(&dir)), "serves once the home is free");
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn a_fresh_restart_of_launchds_zerod_ends_as_a_crash_so_launchd_starts_it_again() {
    let dir = temp_dir("launchd-fresh");
    let mut child = zerod(&dir, true).env("XPC_SERVICE_NAME", zerod::launchd::LABEL).spawn().map(Started).unwrap();
    assert!(until(|| answers(&dir)));
    let mut socket = std::os::unix::net::UnixStream::connect(dir.join("zerod.sock")).unwrap();
    socket.write_all(b"{\"id\":1,\"op\":\"restart\",\"args\":{\"fresh\":true}}\n").unwrap();
    assert_eq!(ended(&mut child), Some(zerod::launchd::RESTART_EXIT));
}

#[test]
fn a_fresh_restart_of_any_other_zerod_ends_cleanly() {
    let dir = temp_dir("launchd-fresh-other");
    let mut child = zerod(&dir, false).env_remove("XPC_SERVICE_NAME").spawn().map(Started).unwrap();
    assert!(until(|| answers(&dir)));
    let mut socket = std::os::unix::net::UnixStream::connect(dir.join("zerod.sock")).unwrap();
    socket.write_all(b"{\"id\":1,\"op\":\"restart\",\"args\":{\"fresh\":true}}\n").unwrap();
    assert_eq!(ended(&mut child), Some(0));
}

/// zerod on `dir` with the home's lock held and its socket answering, as for a moment after a restart's exec; started
/// with ZERO_REPLACED set to `replaced`, its own pid when "self" (exec keeps the shell's).
fn started_beside_the_one_before(
    dir: &std::path::Path, replaced: Option<&str>,
) -> (Started, std::fs::File, std::os::unix::net::UnixListener) {
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let held = std::fs::File::create(dir.join("data/zerod.lock")).unwrap();
    held.lock().unwrap();
    let answering = std::os::unix::net::UnixListener::bind(dir.join("zerod.sock")).unwrap();
    let set = match replaced {
        Some("self") => "ZERO_REPLACED=$$ ".to_string(),
        Some(pid) => format!("ZERO_REPLACED={pid} "),
        None => String::new(),
    };
    let zerod = zerod(dir, false);
    let child = Command::new("sh")
        .arg("-c")
        .arg(format!("{set}exec \"$0\" \"$@\""))
        .arg(zerod.get_program())
        .args(zerod.get_args())
        .env_remove(zerod::process::REPLACED)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(Started)
        .unwrap();
    (child, held, answering)
}

#[test]
fn a_zerod_that_replaced_itself_waits_for_the_one_before_to_let_go() {
    let dir = temp_dir("replaced-waits");
    let (mut child, held, answering) = started_beside_the_one_before(&dir, Some("self"));
    std::thread::sleep(Duration::from_secs(1));
    assert!(child.try_wait().unwrap().is_none(), "still waiting, not gone");
    drop((held, answering));
    assert!(until(|| answers(&dir)), "serves once the home is free");
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn any_other_zerod_leaves_while_one_answers_on_its_socket() {
    for (name, replaced) in [("replaced-other-pid", Some("1")), ("replaced-unset", None)] {
        let dir = temp_dir(name);
        let (mut child, _held, _answering) = started_beside_the_one_before(&dir, replaced);
        assert_eq!(ended(&mut child), Some(0), "{name}: leaves at once, as already running");
    }
}
