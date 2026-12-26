//! On Linux, each task's processes in a cgroup of its own, all of them under one whose memory.high is the machine's
//! memory budget (budget.rs, Settings › Machines): over it the kernel reclaims their memory and slows them, never kills
//! them (memory.high, not memory.max). The groups are under zerod's own (its systemd unit's), so stopping the unit
//! still ends everything it started:
//!
//!   zerod.service/zerod         zerod itself, and what it starts before it's placed
//!   zerod.service/tasks         memory.high: the budget
//!   zerod.service/tasks/<task>  a task's CLI, commands and servers
//!
//! cgroup v2 lets a group with processes of its own hand no controller down, so zerod moves itself (and anything else
//! in its unit's group, such as servers adopted after a restart) to `zerod` first. Any step refused (no cgroup v2, a
//! group not the user's to write, no memory controller), and nothing is placed: tasks run as before, and budget.rs
//! tries again on its next round.

use std::path::{Path, PathBuf};

pub struct Groups {
    tasks: PathBuf,
}

/// The group to build under, from /proc/self/cgroup's `0::/path`: zerod's own, or its parent once zerod is in `zerod`
/// (after a restart, the same process).
pub fn base_of(own: &str, root: &Path) -> Option<PathBuf> {
    let path = own.lines().find_map(|l| l.strip_prefix("0::"))?.trim();
    let dir = root.join(path.trim_start_matches('/'));
    Some(if dir.file_name().is_some_and(|n| n == "zerod") { dir.parent()?.to_path_buf() } else { dir })
}

impl Groups {
    /// zerod's groups on this machine, made if they aren't, or why not.
    pub fn open() -> Result<Groups, String> {
        let own = std::fs::read_to_string("/proc/self/cgroup").map_err(|e| format!("/proc/self/cgroup: {e}"))?;
        Groups::open_at(&base_of(&own, Path::new("/sys/fs/cgroup")).ok_or("no cgroup v2 group in /proc/self/cgroup")?)
    }

    /// The groups under `base`, its processes moved to `base/zerod` first, or why not.
    pub fn open_at(base: &Path) -> Result<Groups, String> {
        let at = |file: &str, e: std::io::Error| format!("{}: {e}", base.join(file).display());
        let controllers = std::fs::read_to_string(base.join("cgroup.controllers")).map_err(|e| at("cgroup.controllers", e))?;
        if !controllers.split_whitespace().any(|c| c == "memory") {
            return Err(format!("{} has no memory controller (Delegate=memory in zerod's unit)", base.display()));
        }
        let (own, tasks) = (base.join("zerod"), base.join("tasks"));
        for (dir, name) in [(&own, "zerod"), (&tasks, "tasks")] {
            if let Err(e) = std::fs::create_dir(dir)
                && e.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(at(name, e));
            }
        }
        // A process started meanwhile is in `base` too: moved on the next pass.
        for _ in 0..5 {
            let procs = std::fs::read_to_string(base.join("cgroup.procs")).map_err(|e| at("cgroup.procs", e))?;
            if procs.trim().is_empty() {
                break;
            }
            for pid in procs.split_whitespace() {
                // One that ended meanwhile can't be moved, and needn't be.
                let _ = std::fs::write(own.join("cgroup.procs"), pid);
            }
        }
        std::fs::write(base.join("cgroup.subtree_control"), "+memory").map_err(|e| at("cgroup.subtree_control", e))?;
        std::fs::write(tasks.join("cgroup.subtree_control"), "+memory").map_err(|e| at("tasks/cgroup.subtree_control", e))?;
        Ok(Groups { tasks })
    }

    /// The most all tasks may use before the kernel slows them: the budget in bytes, or none.
    pub fn limit(&self, bytes: Option<u64>) {
        let high = bytes.map_or("max".to_string(), |b| b.to_string());
        if let Err(e) = std::fs::write(self.tasks.join("memory.high"), high) {
            eprintln!("zerod: couldn't set the tasks' memory limit: {e}");
        }
    }

    /// `pids` into `task`'s group: what they start from then on is born there. A task's id is its group's name.
    // ponytail: every pid written every few seconds; read /proc/<pid>/cgroup first if the writes ever show up.
    pub fn place(&self, task: &str, pids: &[i32]) {
        if task.is_empty() || task.contains(['/', '.']) {
            return;
        }
        let group = self.tasks.join(task);
        let _ = std::fs::create_dir(&group);
        for pid in pids {
            let _ = std::fs::write(group.join("cgroup.procs"), pid.to_string());
        }
    }

    /// Each task's group and the processes in it now, its task's or not.
    pub fn members(&self) -> Vec<(String, Vec<i32>)> {
        let Ok(entries) = std::fs::read_dir(&self.tasks) else { return vec![] };
        let read = |dir: &Path| std::fs::read_to_string(dir.join("cgroup.procs")).unwrap_or_default();
        (entries.flatten().filter(|e| e.path().is_dir()))
            .map(|e| {
                (e.file_name().to_string_lossy().into_owned(), read(&e.path()).split_whitespace().filter_map(|p| p.parse().ok()).collect())
            })
            .collect()
    }

    /// The groups of tasks not in `live` removed: an empty one goes, one still holding a process stays.
    pub fn sweep(&self, live: &[&str]) {
        let Ok(entries) = std::fs::read_dir(&self.tasks) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() && !live.contains(&name.as_str()) {
                let _ = std::fs::remove_dir(entry.path());
            }
        }
    }
}
