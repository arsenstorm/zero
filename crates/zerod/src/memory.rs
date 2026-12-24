//! Memory running short on this machine, as the Mac app's notice tells it (MemoryPressure.swift): how short, and what
//! holds it, by app, with Zero's tasks as one. Read when asked (`memory`), so a page polls it; it stops nothing.

use serde::Serialize;

/// Zero's own tasks: every process under zerod (agents' CLIs, their MCP servers and commands).
pub const TASKS: &str = "Zero's tasks";

/// One process as the notice weighs it: its parent, where it runs from, its physical footprint.
#[derive(Debug, Clone)]
pub struct Sample {
    pub pid: i32,
    pub ppid: i32,
    pub path: String,
    pub memory: u64,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Group {
    pub name: String,
    pub memory: u64,
    pub processes: usize,
    /// Zero's tasks: what the user can stop from Zero.
    pub tasks: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortage {
    pub critical: bool,
    /// Physical memory the compressor holds, and swap used of its total, in bytes.
    pub compressed: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub groups: Vec<Group>,
}

/// Short: the kernel says warning (2) or critical (4), or the compressor holds 40% of memory, or swap is 80% used and
/// over a gigabyte (a Mac lagged with 23 of 48 GB compressed and 4.1 of 5.1 GB swapped while the kernel said normal).
pub fn is_short(level: i32, compressed: u64, swap_used: u64, swap_total: u64, ram: u64) -> bool {
    let tenths = |bytes: u64| bytes.saturating_mul(10);
    level >= 2 || tenths(compressed) >= ram.saturating_mul(4) || (swap_used >= 1 << 30 && tenths(swap_used) >= swap_total.saturating_mul(8))
}

/// Linux: short when some task waited on memory this share of the last 10 s (percent)…
const SOME: f64 = 10.0;
/// …or every task at once this share.
const FULL: f64 = 1.0;

/// /proc/pressure/memory's `some` and `full` avg10: the shares of the last 10 s that some task, and every task, waited
/// on memory. None when it isn't that file.
pub fn pressure(text: &str) -> Option<(f64, f64)> {
    let avg10 = |kind: &str| {
        let line = text.lines().find(|l| l.starts_with(kind))?;
        line.split_whitespace().find_map(|w| w.strip_prefix("avg10="))?.parse::<f64>().ok()
    };
    Some((avg10("some ")?, avg10("full ")?))
}

/// …while under this share of its memory is left (percent).
const LEFT: u64 = 10;

/// Short on Linux: the kernel's pressure, with little memory left (`available` of `total`). Swap full says nothing
/// there (compute's was, 19 GB free, nothing waiting); nor does pressure alone, as a task held at its memory.high
/// (cgroup.rs) waits on memory too, and the kernel counts it machine-wide (compute: 52% with 21 of 31 GB free).
pub fn pressing(some: f64, full: f64, available: u64, total: u64) -> bool {
    (some >= SOME || full >= FULL) && available * 100 < total * LEFT
}

/// Every process into its group, heaviest first. Under `zerod` (not zerod itself): a task's. Else the simulator's,
/// else its outermost app's (Chrome's helpers are apps inside Chrome.app), else its program's name.
pub fn group(samples: &[Sample], zerod: i32) -> Vec<Group> {
    let by_pid: std::collections::HashMap<i32, &Sample> = samples.iter().map(|s| (s.pid, s)).collect();
    let mut totals: std::collections::BTreeMap<String, (u64, usize)> = Default::default();
    for sample in samples {
        let total = totals.entry(name(sample, zerod, &by_pid)).or_default();
        total.0 += sample.memory;
        total.1 += 1;
    }
    let mut groups: Vec<Group> =
        totals.into_iter().map(|(name, (memory, processes))| Group { tasks: name == TASKS, name, memory, processes }).collect();
    groups.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.name.cmp(&b.name)));
    groups
}

fn name(sample: &Sample, zerod: i32, by_pid: &std::collections::HashMap<i32, &Sample>) -> String {
    let mut seen = std::collections::HashSet::from([sample.pid]);
    let mut parent = sample.ppid;
    while seen.insert(parent) {
        if parent == zerod {
            return TASKS.into();
        }
        let Some(p) = by_pid.get(&parent) else { break };
        parent = p.ppid;
    }
    let path = &sample.path;
    if path.contains("CoreSimulator") || path.contains("/Simulator.app/") {
        return "Simulator".into();
    }
    if let Some(app) = path.split('/').find(|part| part.ends_with(".app")) {
        return app.trim_end_matches(".app").into();
    }
    path.rsplit('/').next().unwrap_or(path).into()
}

/// This machine's memory now: none while it's fine. The processes are listed only while it's short (a few ms for 800).
pub fn shortage() -> Option<Shortage> {
    #[cfg(target_os = "macos")]
    {
        let level: i32 = sysctl("kern.memorystatus_vm_pressure_level").unwrap_or(1);
        let compressed: u64 = sysctl("vm.compressor_bytes_used").unwrap_or(0);
        let ram: u64 = sysctl("hw.memsize")?;
        let swap: libc::xsw_usage = sysctl("vm.swapusage")?;
        if !is_short(level, compressed, swap.xsu_used, swap.xsu_total, ram) {
            return None;
        }
        let samples = processes();
        Some(Shortage {
            critical: level >= 4,
            compressed,
            swap_used: swap.xsu_used,
            swap_total: swap.xsu_total,
            groups: group(&samples, std::process::id() as i32),
        })
    }
    #[cfg(target_os = "linux")]
    {
        /// Every task waiting on memory this share of the last 10 s: critical.
        const CRITICAL: f64 = 10.0;
        let (some, full) = pressure(&std::fs::read_to_string("/proc/pressure/memory").ok()?)?;
        let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let kb = |key: &str| {
            meminfo.lines().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) << 10
        };
        if !pressing(some, full, kb("MemAvailable:"), kb("MemTotal:")) {
            return None;
        }
        let swap_total = kb("SwapTotal:");
        Some(Shortage {
            critical: full >= CRITICAL,
            compressed: 0,
            swap_used: swap_total.saturating_sub(kb("SwapFree:")),
            swap_total,
            groups: group(&processes(), std::process::id() as i32),
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    None
}

#[cfg(target_os = "macos")]
fn sysctl<T: Copy>(name: &str) -> Option<T> {
    let name = std::ffi::CString::new(name).ok()?;
    let mut value = std::mem::MaybeUninit::<T>::zeroed();
    let mut size = size_of::<T>();
    // Safety: the buffer is a T, as long as said; read only when the kernel wrote exactly a T.
    let read = unsafe { libc::sysctlbyname(name.as_ptr(), value.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    (read == 0 && size == size_of::<T>()).then(|| unsafe { value.assume_init() })
}

/// The user's processes with their footprints (another user's can't be read, and are left out).
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn processes() -> Vec<Sample> {
    crate::uses::all_pids().into_iter().filter_map(sample).collect()
}

/// Linux: its resident memory (shared pages counted in each, as uses.rs counts them) and its program's path, or its
/// name where that can't be read.
// ponytail: RSS, not Pss: /proc/<pid>/smaps_rollup is closer to a footprint and costs more to read for every process.
#[cfg(target_os = "linux")]
fn sample(pid: i32) -> Option<Sample> {
    let (_, memory) = crate::uses::rusage(pid).filter(|(_, memory)| *memory > 0)?;
    let info = crate::uses::info(pid)?;
    let path =
        std::fs::read_link(format!("/proc/{pid}/exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| info.name().into());
    Some(Sample { pid, ppid: info.ppid as i32, path, memory })
}

#[cfg(target_os = "macos")]
fn sample(pid: i32) -> Option<Sample> {
    let (_, memory) = crate::uses::rusage(pid).filter(|(_, memory)| *memory > 0)?;
    let ppid = crate::uses::info(pid)?.ppid as i32;
    let mut path = vec![0u8; 4 * libc::PATH_MAX as usize];
    // Safety: the buffer is as long as said; the length returned is of bytes written.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    path.truncate(length.max(0) as usize);
    Some(Sample { pid, ppid, path: String::from_utf8_lossy(&path).into_owned(), memory })
}
