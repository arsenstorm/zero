//! A test program's temporary files: all of them in one folder of the program's own, `zt-<pid>-<nonce>` in the
//! system's temporary folder, removed as the program exits, failed tests and all. On Unix, TMPDIR points there before
//! `main`, so a test's `std::env::temp_dir()`, zerod's own temporary files and every process a test starts land in it
//! too. Nothing was ever removed before: each run left a folder per test behind, and at startup macOS's dirhelper
//! held the login screen for minutes deleting them (2026-12-07).
//!
//! A program that never reached its exit (Ctrl-C, a timeout, SIGKILL) leaves its folder behind. The next test
//! program to start removes it, once the lock its owner held is free: the kernel lets go of an `flock` when its holder
//! dies, however it died, so a folder whose lock is held belongs to a running program and is never touched.
//! Shared by zerod's integration tests and unit tests and by `zero`'s tests (`#[path]`); Swift's are `TestTemp.swift`.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The folder's name, short: a socket in it must stay under the kernel's 104 characters, and the system's
/// temporary folder takes 49 of them (`T/zt-70660-a1b2/` is shorter than the `T/zerod-test-<name>-70660/` it replaces).
const PREFIX: &str = "zt-";

struct Own {
    root: PathBuf,
    lock: PathBuf,
    /// Held, locked, for the program's life.
    _held: std::fs::File,
}

static OWN: OnceLock<Own> = OnceLock::new();

/// A path a test makes outside the program's folder (a short link in /tmp, as a socket's path may be 104 characters at
/// most): removed when dropped, so a test that fails on the way leaves it behind no more than one that passes.
pub struct Outside(pub PathBuf);

impl Drop for Outside {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0).or_else(|_| std::fs::remove_dir_all(&self.0));
    }
}

/// The program's own temporary folder, made on first use.
pub fn root() -> &'static Path {
    &OWN.get_or_init(make).root
}

fn make() -> Own {
    let system = std::env::temp_dir();
    #[cfg(unix)]
    sweep(&system);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    for attempt in 0..100u32 {
        let id = format!("{PREFIX}{}-{}", std::process::id(), base36(nanos.wrapping_add(attempt) % 36u32.pow(4), 4));
        let (root, lock) = (system.join(&id), system.join(format!("{id}.lock")));
        // The lock first, then the folder: a folder never exists without a lock that says whose it is.
        let Ok(held) = std::fs::File::options().write(true).create_new(true).open(&lock) else { continue };
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            // SAFETY: flock on a file this program just made; nothing else can hold it yet.
            assert_eq!(unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0, "the lock of {}", lock.display());
        }
        std::fs::create_dir(&root).unwrap_or_else(|e| panic!("the test program's temporary folder {}: {e}", root.display()));
        unsafe extern "C" {
            fn atexit(callback: extern "C" fn()) -> std::ffi::c_int;
        }
        // SAFETY: registers a plain function; std's exit (a test's failure included) runs it.
        unsafe { atexit(remove) };
        return Own { root, lock, _held: held };
    }
    panic!("no temporary folder of its own for the test program in {}", system.display());
}

extern "C" fn remove() {
    if let Some(own) = OWN.get() {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        kill_left(&own.root);
        // The lock goes last, and only once the folder has: a sweep retries a folder whose removal stopped half way.
        if remove_all(&own.root) {
            let _ = std::fs::remove_file(&own.lock);
        }
    }
}

/// Removes a folder and everything in it, a test's read-only folders too: whether it's gone.
fn remove_all(path: &Path) -> bool {
    if std::fs::remove_dir_all(path).is_ok() || !path.exists() {
        return true;
    }
    #[cfg(unix)]
    writable(path);
    std::fs::remove_dir_all(path).is_ok() || !path.exists()
}

/// Makes a folder and every folder in it the owner's to change, so their entries can go.
#[cfg(unix)]
fn writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            writable(&entry.path());
        }
    }
}

fn base36(mut n: u32, width: usize) -> String {
    let mut digits = vec![b'0'; width];
    for slot in digits.iter_mut().rev() {
        *slot = b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize];
        n /= 36;
    }
    String::from_utf8(digits).unwrap()
}

/// Removes the folders of test programs that died without removing their own: each one whose lock is free.
/// A lock younger than a minute is left alone, as its owner may be between making it and locking it.
#[cfg(unix)]
pub fn sweep(system: &Path) {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    kill_orphans(system);
    let Ok(entries) = std::fs::read_dir(system) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".lock")).filter(|id| ours(id)) else { continue };
        let lock = entry.path();
        if owned(&lock) {
            continue;
        }
        if remove_all(&system.join(id)) {
            let _ = std::fs::remove_file(&lock);
        }
    }
    legacy(system);
}

/// Whether a program may own this lock: it's held, or made this last minute (its owner may be between making and
/// locking it). A lock that's gone has no owner.
#[cfg(unix)]
fn owned(lock: &Path) -> bool {
    use std::os::fd::AsRawFd;
    let young = lock.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age.as_secs() < 60));
    let Ok(file) = std::fs::File::open(lock) else { return false };
    // SAFETY: flock on a file just opened; dropping it lets go.
    young || unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0
}

/// Every other process with a TMPDIR, and that TMPDIR. A test program's TMPDIR, set before `main`, is inherited by
/// every process it starts and what those start: it marks them as that program's.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn tmpdirs() -> Vec<(libc::pid_t, PathBuf)> {
    use std::os::unix::ffi::OsStrExt;
    let me = std::process::id() as libc::pid_t;
    let mut found = vec![];
    for pid in pids().into_iter().filter(|pid| *pid != me) {
        let Some(environment) = environment(pid) else { continue };
        if let Some(dir) = environment.split(|b| *b == 0).find_map(|var| var.strip_prefix(b"TMPDIR=")) {
            found.push((pid, PathBuf::from(std::ffi::OsStr::from_bytes(dir))))
        }
    }
    found
}

#[cfg(target_os = "linux")]
fn pids() -> Vec<libc::pid_t> {
    let Ok(entries) = std::fs::read_dir("/proc") else { return vec![] };
    entries.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect()
}

/// A process's environment, its variables each ending in a nul.
#[cfg(target_os = "linux")]
fn environment(pid: libc::pid_t) -> Option<Vec<u8>> {
    std::fs::read(format!("/proc/{pid}/environ")).ok()
}

#[cfg(target_os = "macos")]
fn pids() -> Vec<libc::pid_t> {
    let mut pids = vec![0 as libc::pid_t; 16384];
    let size = (pids.len() * size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: the buffer is as long as said; the count returned is of pids written.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(count.clamp(0, pids.len() as libc::c_int) as usize);
    pids.retain(|pid| *pid > 0);
    pids
}

/// A process's environment as the kernel keeps it (KERN_PROCARGS2, as `ps -E` reads it): only this user's processes.
#[cfg(target_os = "macos")]
fn environment(pid: libc::pid_t) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; 256 << 10];
    let mut size = buffer.len();
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    // SAFETY: the name is three ints; the buffer is as long as said, and size comes back as what was written.
    if unsafe { libc::sysctl(name.as_mut_ptr(), 3, buffer.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) } != 0 || size < 4 {
        return None;
    }
    let argc = i32::from_ne_bytes(buffer[..4].try_into().ok()?).max(0) as usize;
    // The executable's path, padding, argc arguments, then the environment: each ends in a nul.
    let strings: Vec<&[u8]> = buffer[4..size].split(|b| *b == 0).filter(|s| !s.is_empty()).skip(1 + argc).collect();
    Some(strings.join(&0u8))
}

/// Kills what this program started that still runs as it exits: left by a test that failed before it stopped it.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn kill_left(root: &Path) {
    for (pid, _) in tmpdirs().into_iter().filter(|(_, dir)| dir.starts_with(root)) {
        // SAFETY: a signal to a process this program's folder marks as its.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
}

/// Kills what test programs that are gone left running (2026-12-24: 78 zerods of one run, 1.5 GB, two days later):
/// each process whose TMPDIR is in a program's folder, folder there or not, whose lock no one holds. A process that
/// set its own TMPDIR is missed.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn kill_orphans(system: &Path) {
    for (pid, dir) in tmpdirs() {
        let Ok(inside) = dir.strip_prefix(system) else { continue };
        let Some(id) = inside.components().next().and_then(|c| c.as_os_str().to_str()).filter(|id| ours(id)) else { continue };
        if !owned(&system.join(format!("{id}.lock"))) {
            // SAFETY: a signal to a process the folder of a program that's gone marks as that program's.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
}

/// `zt-<pid>-<four base-36 digits>`, as `make` names it: nothing else in the temporary folder is swept.
fn ours(id: &str) -> bool {
    let Some((pid, nonce)) = id.strip_prefix(PREFIX).and_then(|rest| rest.split_once('-')) else { return false };
    !pid.is_empty()
        && pid.bytes().all(|b| b.is_ascii_digit())
        && nonce.len() == 4
        && nonce.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
}

/// The folders and files tests named `<prefix><anything>-<pid>` before they had a folder of their own: removed once
/// that process is gone and nothing changed them for ten minutes, as a checkout from before this keeps making them.
/// ponytail: a list of the old names; drop it once no checkout predates the program's own folder.
#[cfg(unix)]
fn legacy(system: &Path) {
    const OLD: [&str; 17] = [
        "zerod-test-",
        "zerod-cli-",
        "zerod-ipc-",
        "zerod-naming-",
        "zerod-runs-",
        "zerod-peer-",
        "zerod-claude-",
        "zerod-inbox-",
        "zerod-mcp-restart-",
        "zerod-hold-",
        "zerod-swift-",
        "zero-cli-",
        "zero-withdrawn-run-",
        "zero-stopped-",
        "zero-timed-run-",
        "zero-run-no-folder-",
        "zero-socket-",
    ];
    let Ok(entries) = std::fs::read_dir(system) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !OLD.iter().any(|old| name.starts_with(old)) {
            continue;
        }
        let stem = name.strip_suffix(".jsonl").or_else(|| name.strip_suffix(".sock")).unwrap_or(name);
        let Some(pid) = stem.rsplit('-').next().and_then(|pid| pid.parse::<libc::pid_t>().ok()).filter(|pid| *pid > 0) else {
            continue;
        };
        // SAFETY: signal 0 only asks whether the process exists.
        let gone = unsafe { libc::kill(pid, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        let still = entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age.as_secs() >= 600));
        if gone && still {
            let path = entry.path();
            let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        }
    }
}

/// Points TMPDIR at the program's own folder before `main`, while no other thread can read the environment.
#[cfg(unix)]
extern "C" fn before_main() {
    let root = root();
    // SAFETY: runs before main, on the only thread there is.
    unsafe { std::env::set_var("TMPDIR", root) };
}

#[cfg(unix)]
#[used]
#[cfg_attr(target_vendor = "apple", unsafe(link_section = "__DATA,__mod_init_func"))]
#[cfg_attr(not(target_vendor = "apple"), unsafe(link_section = ".init_array"))]
static BEFORE_MAIN: extern "C" fn() = before_main;
