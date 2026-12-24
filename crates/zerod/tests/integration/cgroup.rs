//! Linux: each task's processes in a cgroup of its own under zerod's, all under the memory budget (cgroup.rs). Laid out
//! here on a folder standing in for the cgroup tree; `live`, run by hand inside a systemd unit, on the real one.

use std::path::Path;

use zerod::cgroup::{Groups, base_of};

#[test]
fn the_groups_go_under_zerods_own_even_after_it_moved_itself() {
    let root = Path::new("/sys/fs/cgroup");
    let unit = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/zerod.service\n";
    let base = root.join("user.slice/user-1000.slice/user@1000.service/app.slice/zerod.service");
    assert_eq!(base_of(unit, root), Some(base.clone()));
    let moved = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/zerod.service/zerod\n";
    assert_eq!(base_of(moved, root), Some(base), "after a restart: the same process, already in its own");
    assert_eq!(base_of("12:memory:/old\n", root), None, "cgroup v1: none");
}

#[test]
fn zerod_moves_into_its_own_group_and_tasks_get_theirs_under_the_budget() {
    let base = crate::common::temp_dir("cgroup-layout");
    std::fs::write(base.join("cgroup.controllers"), "cpu memory pids\n").unwrap();
    std::fs::write(base.join("cgroup.procs"), "100\n").unwrap();
    let groups = Groups::open_at(&base).expect("a group with the memory controller");
    assert_eq!(std::fs::read_to_string(base.join("zerod/cgroup.procs")).unwrap(), "100", "zerod moved out of its unit's group");
    assert_eq!(std::fs::read_to_string(base.join("cgroup.subtree_control")).unwrap(), "+memory");
    assert_eq!(std::fs::read_to_string(base.join("tasks/cgroup.subtree_control")).unwrap(), "+memory");

    groups.limit(Some(8 << 30));
    assert_eq!(std::fs::read_to_string(base.join("tasks/memory.high")).unwrap(), (8u64 << 30).to_string());
    groups.limit(None);
    assert_eq!(std::fs::read_to_string(base.join("tasks/memory.high")).unwrap(), "max", "no budget: no limit");

    groups.place("01a2000000000001", &[200]);
    assert_eq!(std::fs::read_to_string(base.join("tasks/01a2000000000001/cgroup.procs")).unwrap(), "200");
    groups.place("../escape", &[300]);
    assert!(!base.join("escape").exists(), "a task's id is a name, never a path");

    std::fs::create_dir(base.join("tasks/gone")).unwrap();
    groups.sweep(&["01a2000000000001"]);
    assert!(!base.join("tasks/gone").exists() && base.join("tasks/01a2000000000001").exists());

    let none = crate::common::temp_dir("cgroup-none");
    std::fs::write(none.join("cgroup.controllers"), "pids\n").unwrap();
    assert!(Groups::open_at(&none).is_err(), "no memory controller: tasks run as before");
}

/// On the real tree, inside a unit of its own: systemd-run --user --wait --pipe -p Delegate=yes <this binary>
/// cgroup::live --exact --ignored --nocapture
#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn live() {
    let groups = Groups::open().expect("this unit's group, delegated");
    let own = std::fs::read_to_string("/proc/self/cgroup").unwrap();
    assert!(own.trim_end().ends_with("/zerod"), "{own}");
    groups.limit(Some(2 << 30));
    let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
    groups.place("t1", &[child.id() as i32]);
    let theirs = std::fs::read_to_string(format!("/proc/{}/cgroup", child.id())).unwrap();
    let base = zerod::cgroup::base_of(&own, Path::new("/sys/fs/cgroup")).unwrap();
    let high = std::fs::read_to_string(base.join("tasks/memory.high")).unwrap();
    let current = std::fs::read_to_string(base.join("tasks/t1/memory.current")).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    assert!(theirs.trim_end().ends_with("/tasks/t1"), "{theirs}");
    assert_eq!(high.trim(), (2u64 << 30).to_string());
    println!(
        "live: zerod in {}, the task in {}, memory.high {}, its memory.current {}",
        own.trim(),
        theirs.trim(),
        high.trim(),
        current.trim()
    );
}
