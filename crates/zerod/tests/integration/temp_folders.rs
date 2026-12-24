//! The test programs' own temporary folders (common/temp.rs): a dead program's swept, a running one's kept.

use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::common::{self, temp};

/// Dates a file or folder an hour back, past the minute a sweep leaves a new lock alone and the old names' ten.
fn aged(path: &Path) {
    File::open(path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
}

fn lock(path: &Path) -> File {
    let file = File::create(path).unwrap();
    assert_eq!(unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    file
}

#[test]
fn the_program_and_everything_it_starts_write_in_its_own_folder_which_it_holds() {
    let root = temp::root();
    assert_eq!(std::env::temp_dir(), root, "TMPDIR is the program's folder before any test runs");
    assert!(root.file_name().unwrap().to_str().unwrap().starts_with(&format!("zt-{}-", std::process::id())));
    let held = File::open(root.with_extension("lock")).unwrap();
    assert_ne!(unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0, "its lock is held");
    let child = std::process::Command::new("/bin/sh").args(["-c", "printf %s \"$TMPDIR\""]).output().unwrap();
    assert_eq!(String::from_utf8(child.stdout).unwrap(), root.to_str().unwrap());
}

#[test]
fn a_sweep_removes_a_dead_programs_folder_and_keeps_a_running_or_new_ones() {
    let system = common::temp_dir("sweep");
    let dead = system.join("zt-1-dead");
    fs::create_dir_all(dead.join("kept/deep")).unwrap();
    fs::write(dead.join("kept/deep/file"), "x").unwrap();
    fs::set_permissions(dead.join("kept"), fs::Permissions::from_mode(0o500)).unwrap();
    fs::write(system.join("zt-1-dead.lock"), "").unwrap();
    aged(&system.join("zt-1-dead.lock"));
    fs::create_dir(system.join("zt-2-live")).unwrap();
    let _running = lock(&system.join("zt-2-live.lock"));
    aged(&system.join("zt-2-live.lock"));
    fs::create_dir(system.join("zt-3-newb")).unwrap();
    fs::write(system.join("zt-3-newb.lock"), "").unwrap();
    fs::create_dir(system.join("zt-4-another")).unwrap();
    fs::write(system.join("zt-4-another.lock"), "").unwrap();
    aged(&system.join("zt-4-another.lock"));

    temp::sweep(&system);
    assert!(!dead.exists() && !system.join("zt-1-dead.lock").exists(), "a free lock: its owner died, read-only folders and all");
    assert!(system.join("zt-2-live").exists() && system.join("zt-2-live.lock").exists(), "a held lock: running");
    assert!(system.join("zt-3-newb").exists(), "a lock made this minute: its owner may not have locked it yet");
    assert!(system.join("zt-4-another").exists(), "not a name of ours");
}

/// What a test program that died started, still running, dies with its folder; a running program's processes live.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_sweep_kills_what_a_dead_program_left_running() {
    let system = common::temp_dir("sweep-kill");
    let start = |folder: &str| {
        fs::create_dir_all(system.join(folder)).unwrap();
        let tmp = system.join(folder).join("in-it");
        // A zerod, as the runs left: macOS gives no other process the environment of one of Apple's own (`sleep`).
        let zerod = std::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
            .args(["mcp", "--home", tmp.join("zerod").to_str().unwrap(), "--socket", tmp.join("none.sock").to_str().unwrap()])
            .env("TMPDIR", &tmp)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        common::Started(zerod)
    };
    let (mut dead, mut live, mut gone) = (start("zt-5-dead"), start("zt-6-live"), start("zt-7-gone"));
    fs::write(system.join("zt-5-dead.lock"), "").unwrap();
    aged(&system.join("zt-5-dead.lock"));
    let _running = lock(&system.join("zt-6-live.lock"));
    aged(&system.join("zt-6-live.lock"));
    // A program whose folder an earlier sweep removed, before sweeps killed what it left.
    fs::remove_dir_all(system.join("zt-7-gone")).unwrap();

    temp::sweep(&system);
    for (what, child) in [("the dead program's", &mut dead), ("the gone program's", &mut gone)] {
        let by = std::time::Instant::now() + Duration::from_secs(5);
        while child.try_wait().unwrap().is_none() {
            assert!(std::time::Instant::now() < by, "{what} zerod still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    assert!(live.try_wait().unwrap().is_none(), "a running program's is its own");
}

#[test]
fn a_sweep_removes_old_named_leftovers_only_once_their_process_is_gone() {
    let system = common::temp_dir("sweep-old");
    let mut ended = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    let gone = ended.id();
    ended.wait().unwrap();
    let names =
        [format!("zerod-test-federation-{gone}"), format!("zerod-inbox-{gone}.jsonl"), format!("zerod-test-mine-{}", std::process::id())];
    for name in &names {
        if name.ends_with(".jsonl") {
            fs::write(system.join(name), "").unwrap()
        } else {
            fs::create_dir(system.join(name)).unwrap()
        }
        aged(&system.join(name));
    }
    fs::create_dir(system.join(format!("zerod-test-recent-{gone}"))).unwrap();

    temp::sweep(&system);
    assert!(!system.join(&names[0]).exists() && !system.join(&names[1]).exists(), "their process is gone");
    assert!(system.join(&names[2]).exists(), "a running process's");
    assert!(system.join(format!("zerod-test-recent-{gone}")).exists(), "changed in the last ten minutes");
}
