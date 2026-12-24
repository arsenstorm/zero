//! Memory running short (memory.rs): when it counts as short, and what holds it, grouped as the Mac app's notice
//! groups it.

use zerod::memory::{Sample, TASKS, group, is_short, pressing, pressure};

const GB: u64 = 1 << 30;

#[test]
fn memory_is_short_by_the_kernels_word_or_the_compressor_or_swap() {
    let ram = 48 * GB;
    assert!(!is_short(1, 10 * GB, 0, GB, ram), "normal, a fifth compressed");
    assert!(is_short(2, 0, 0, 0, ram), "the kernel's warning");
    assert!(is_short(4, 0, 0, 0, ram), "critical");
    assert!(is_short(1, ram / 2, 0, 0, ram), "half compressed");
    assert!(is_short(1, 0, 4 * GB, 5 * GB, ram), "swap 80% used and over a gigabyte");
    assert!(!is_short(1, 0, GB / 2, GB / 2, ram), "a full but small swap");
    assert!(!is_short(1, 0, 0, u64::MAX, u64::MAX), "the largest sizes, nothing used: no overflow");
    assert!(is_short(1, u64::MAX, u64::MAX, u64::MAX, u64::MAX), "saturated, still short");
}

#[test]
fn what_holds_memory_is_grouped_by_app_with_zeros_tasks_under_zerod() {
    let zerod = 100;
    let sample = |pid, ppid, path: &str, memory| Sample { pid, ppid, path: path.into(), memory };
    let samples = [
        sample(100, 1, "/Users/u/.local/share/zero/zerod", GB),
        sample(101, 100, "/Users/u/.local/bin/claude", 2 * GB),
        sample(102, 101, "/usr/bin/node", GB),
        sample(200, 1, "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", GB),
        sample(
            201,
            200,
            "/Applications/Google Chrome.app/Contents/Frameworks/x.framework/Helpers/Google Chrome Helper.app/Contents/MacOS/h",
            3 * GB,
        ),
        sample(300, 1, "/Library/Developer/CoreSimulator/Volumes/iOS/launchd_sim", GB),
        sample(400, 1, "/opt/homebrew/bin/postgres", GB / 2),
        // A loop in the parents ends where it began.
        sample(500, 501, "/usr/bin/a", GB / 4),
        sample(501, 500, "/usr/bin/b", GB / 4),
    ];
    let groups = group(&samples, zerod);
    let row = |name: &str| groups.iter().find(|g| g.name == name).unwrap_or_else(|| panic!("{name} in {groups:?}"));
    assert_eq!((row("Google Chrome").memory, row("Google Chrome").processes), (4 * GB, 2));
    assert_eq!((row(TASKS).memory, row(TASKS).processes, row(TASKS).tasks), (3 * GB, 2, true), "zerod's children, not zerod");
    assert_eq!(row("zerod").memory, GB, "zerod itself by its name");
    assert_eq!(row("Simulator").memory, GB);
    assert_eq!(row("postgres").memory, GB / 2);
    assert!(!row("postgres").tasks);
    assert!(groups.windows(2).all(|w| w[0].memory >= w[1].memory), "heaviest first: {groups:?}");
}

/// On this machine now: fine (null), or short with its groups; either way it answers at once.
#[test]
fn the_machine_says_whether_memory_is_short() {
    let now = serde_json::to_value(zerod::memory::shortage()).unwrap();
    assert!(now.is_null() || (now["critical"].is_boolean() && now["groups"].as_array().is_some_and(|g| !g.is_empty())), "{now}");
}

/// What the groups are made of, read from this machine: this test's own process, with its footprint and parent.
#[test]
fn the_users_processes_are_read_with_their_footprints() {
    let own = std::process::id() as i32;
    let processes = zerod::memory::processes();
    let me = processes.iter().find(|p| p.pid == own).expect("this process");
    assert!(
        me.memory > 0 && me.ppid > 0 && me.path.ends_with(&*std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy()),
        "{me:?}"
    );
}

/// Linux says how short memory is in /proc/pressure/memory: the share of the last 10 s some task, and every task,
/// waited on memory. Swap isn't a sign there: compute's was full with 19 GB free and nothing waiting. Nor is pressure
/// alone: one task held at its own limit (memory.high, cgroup.rs) waits too, and is counted machine-wide.
#[test]
fn on_linux_memory_is_short_by_the_kernels_pressure_with_little_left() {
    const GB: u64 = 1 << 30;
    let (low, total) = (2 * GB, 31 * GB);
    let compute = "some avg10=0.00 avg60=0.00 avg300=0.00 total=349024089\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=337627279\n";
    assert_eq!(pressure(compute), Some((0.0, 0.0)));
    assert!(!pressing(0.0, 0.0, 19 * GB, total), "compute on 2026-12-24, its swap full: not short");
    let some = |avg10: &str| format!("some avg10={avg10} avg60=1.00 avg300=0.50 total=1\nfull avg10=0.40 avg60=0.10 avg300=0.00 total=1\n");
    assert_eq!(pressure(&some("12.50")), Some((12.5, 0.4)));
    assert!(pressing(12.5, 0.4, low, total), "a task waits on memory an eighth of the time");
    assert!(!pressing(4.0, 0.4, low, total), "now and then");
    assert!(pressing(4.0, 2.0, low, total), "every task waiting at once, even briefly");
    assert!(!pressing(52.6, 51.6, 21 * GB, total), "compute, one scratch unit held at 200 MB by memory.high");
    assert_eq!(pressure("no such file"), None);
    assert_eq!(pressure("some avg10=x\n"), None);
}
