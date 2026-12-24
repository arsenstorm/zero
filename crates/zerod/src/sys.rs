//! What zerod asks of the system that Unix and Windows give differently (build-dev/web/plan-windows.md): signals and
//! process groups, file modes, links, the home folder. On Unix each is libc's call as before.

use std::path::{Path, PathBuf};

pub const SIGTERM: i32 = 15;
pub const SIGKILL: i32 = 9;
/// Windows has none: `kill` ends the process for it, as for any signal.
#[cfg(target_os = "linux")]
pub const SIGSTOP: i32 = 19;
#[cfg(not(target_os = "linux"))]
pub const SIGSTOP: i32 = 17;

/// `kill(2)`: `signal` to `pid`, or to its process group when `pid` is negative; 0 asks whether it is there. 0 when
/// it was sent.
#[cfg(unix)]
pub fn kill(pid: i32, signal: i32) -> i32 {
    // Safety: kill only sends a signal.
    unsafe { libc::kill(pid, signal) }
}

/// Windows has no signals and no process groups. A negative `pid` ends the job that pid leads (`into_job`), or the
/// tree under it when it leads none; any other signal but 0 ends the process: there is no polite way to ask a process
/// with no console.
#[cfg(windows)]
pub fn kill(pid: i32, signal: i32) -> i32 {
    let target = pid.unsigned_abs();
    if signal == 0 {
        return if alive(target) { 0 } else { -1 };
    }
    if pid < 0 {
        if let Some(job) = jobs::LEADS.lock().unwrap().remove(&target) {
            return if job.end() { 0 } else { -1 };
        }
        // ponytail: taskkill walks parent ids, which misses a process whose parent ended; only a process zerod put in a
        // job of its own has none of that.
        let ended = std::process::Command::new("taskkill")
            .args(["/T", "/F", "/PID", &target.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        return if ended.is_ok_and(|s| s.success()) { 0 } else { -1 };
    }
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    // Safety: a handle opened, used and closed here.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, target);
        if process.is_null() {
            return -1;
        }
        let ended = TerminateProcess(process, 1);
        CloseHandle(process);
        if ended != 0 { 0 } else { -1 }
    }
}

/// The name of a job zerod puts processes in (plan-windows.md 1.3): `Local\zero-<hash of zerod's home>-<name>`, so the
/// user's zerod and Zero Dev's never share one.
pub fn job_name(home: &Path, name: &str) -> String {
    format!(r"Local\zero-{:016x}-{name}", crate::ipc::path_hash(home))
}

#[cfg(windows)]
pub use jobs::{CREATE_SUSPENDED, end_job, forget_job, into_job, job_members};

/// Windows' Job objects, which stand in for process groups (plan-windows.md 1.3): a process started in one can't leave
/// it (no breakaway), so ending the job ends everything a task started, whatever left its parent.
#[cfg(windows)]
mod jobs {
    use std::collections::HashMap;
    use std::os::windows::io::RawHandle;
    use std::sync::{LazyLock, Mutex};

    use windows_sys::Win32::Foundation::{CloseHandle, DuplicateHandle, ERROR_MORE_DATA, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_PROCESS_ID_LIST, JobObjectBasicProcessIdList, OpenJobObjectW,
        QueryInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

    /// The creation flag `into_job` needs: the process waits, its first thread not yet run, until it's in the job.
    pub const CREATE_SUSPENDED: u32 = windows_sys::Win32::System::Threading::CREATE_SUSPENDED;
    const JOB_OBJECT_QUERY: u32 = 0x4;
    const JOB_OBJECT_TERMINATE: u32 = 0x8;

    /// A job's handle, which zerod holds while it may still end the job.
    pub struct Job {
        name: Option<String>,
        handle: usize,
    }

    impl Job {
        fn raw(&self) -> HANDLE {
            self.handle as HANDLE
        }

        /// Ends every process in it at once (none goes on to what's next).
        pub fn end(&self) -> bool {
            // Safety: the handle is this Job's own, open until it drops.
            unsafe { TerminateJobObject(self.raw(), 1) != 0 }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // Safety: the handle is this Job's own, closed once.
            unsafe { CloseHandle(self.raw()) };
        }
    }

    /// The jobs zerod put processes in, by the pid of the first (the one that leads it, as a process group's leader).
    /// One per name: a task's next agent takes its job over. Unnamed ones go with `forget_job`.
    pub static LEADS: LazyLock<Mutex<HashMap<u32, Job>>> = LazyLock::new(Default::default);

    /// Puts `process` (pid `pid`), started with `CREATE_SUSPENDED`, in the job `name` (a new one when it's None), then
    /// lets it run: whatever it starts is in the job from the first instruction, so nothing leaks out of it.
    ///
    /// Suspended, put in, resumed, rather than STARTUPINFOEX's job list: that needs CreateProcessW by hand (std's
    /// `raw_attribute` isn't stable) and loses tokio's Command and its pipes; and rather than a `zerod` mode that puts
    /// itself in the job, which adds a process to every agent and needs zerod's own program found (a test's isn't).
    /// The job has no breakaway and no KILL_ON_JOB_CLOSE: agents and runs outlive zerod (plan 1.7). Its name lasts as
    /// long as one handle to it does, so `process` gets one too (query only): the job is found by name after a
    /// restart while its lead runs. On an error the process is still suspended: the caller ends it.
    pub fn into_job(name: Option<&str>, process: RawHandle, pid: u32) -> std::io::Result<()> {
        let wide = name.map(|name| name.encode_utf16().chain([0]).collect::<Vec<u16>>());
        // Safety: a NUL-terminated name or none; the job's handle is owned by `job` from here, and `process` is the
        // caller's live handle to its child.
        let job = unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), wide.as_ref().map_or(std::ptr::null(), |wide| wide.as_ptr()));
            if handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let job = Job { name: name.map(String::from), handle: handle as usize };
            if AssignProcessToJobObject(job.raw(), process as HANDLE) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            if name.is_some() {
                let mut theirs: HANDLE = std::ptr::null_mut();
                DuplicateHandle(GetCurrentProcess(), job.raw(), process as HANDLE, &mut theirs, JOB_OBJECT_QUERY, 0, 0);
            }
            job
        };
        if !resume(pid) {
            return Err(std::io::Error::other("it couldn't be let run"));
        }
        let mut leads = LEADS.lock().unwrap();
        if name.is_some() {
            leads.retain(|_, other| other.name.as_deref() != name);
        }
        leads.insert(pid, job);
        Ok(())
    }

    /// Lets a process started suspended run: its one thread, found in a snapshot of the system's threads.
    fn resume(pid: u32) -> bool {
        let mut resumed = false;
        // Safety: a snapshot walked with an entry of the size it's told, each thread's handle opened, used and closed.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut more = Thread32First(snapshot, &mut entry) != 0;
            while more {
                if entry.th32OwnerProcessID == pid {
                    let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                    if !thread.is_null() {
                        resumed |= ResumeThread(thread) != u32::MAX;
                        CloseHandle(thread);
                    }
                }
                more = Thread32Next(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
        }
        resumed
    }

    /// The pids in the job `lead` leads, from the job's own list (the client may be another account's, plan 1.6, so
    /// none is opened); None when it leads none.
    pub fn job_members(lead: u32) -> Option<Vec<u32>> {
        let leads = LEADS.lock().unwrap();
        let job = leads.get(&lead)?;
        let list = std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList) / size_of::<usize>();
        let mut words = list + 64;
        for _ in 0..8 {
            let mut buffer = vec![0usize; words];
            // Safety: a buffer of the length given, aligned for the list's header; only what Windows says it wrote is read.
            unsafe {
                let read = QueryInformationJobObject(
                    job.raw(),
                    JobObjectBasicProcessIdList,
                    buffer.as_mut_ptr().cast(),
                    (words * size_of::<usize>()) as u32,
                    std::ptr::null_mut(),
                );
                if read == 0 && GetLastError() != ERROR_MORE_DATA {
                    return Some(vec![]);
                }
                let header = std::ptr::read(buffer.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>());
                if read != 0 && header.NumberOfProcessIdsInList >= header.NumberOfAssignedProcesses {
                    let ids = &buffer[list..list + header.NumberOfProcessIdsInList as usize];
                    return Some(ids.iter().map(|&id| id as u32).collect());
                }
                words = list + 2 * header.NumberOfAssignedProcesses.max(words as u32) as usize;
            }
        }
        Some(vec![])
    }

    /// Ends the job named `name`: zerod's own handle, or one opened by name (after a restart, while its lead runs).
    /// False when there's no such job.
    pub fn end_job(name: &str) -> bool {
        let mut leads = LEADS.lock().unwrap();
        if let Some(lead) = leads.iter().find(|(_, job)| job.name.as_deref() == Some(name)).map(|(&lead, _)| lead) {
            return leads.remove(&lead).is_some_and(|job| job.end());
        }
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // Safety: a NUL-terminated name; the handle opened is owned by the Job, which closes it.
        let handle = unsafe { OpenJobObjectW(JOB_OBJECT_TERMINATE, 0, wide.as_ptr()) };
        !handle.is_null() && Job { name: None, handle: handle as usize }.end()
    }

    /// Lets go of the job `lead` leads, once nothing in it needs ending (its run is over, its models read).
    pub fn forget_job(lead: u32) {
        LEADS.lock().unwrap().remove(&lead);
    }
}

/// Whether process `pid` is still running.
pub fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    return i32::try_from(pid).is_ok_and(|pid| kill(pid, 0) == 0);
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        // Safety: a handle opened, read and closed here.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return false;
            }
            let mut code = 0u32;
            let read = GetExitCodeProcess(process, &mut code);
            CloseHandle(process);
            read != 0 && code == STILL_ACTIVE as u32
        }
    }
}

/// A process this zerod took over from the one before (not its own child) waited for without blocking: true once it
/// has ended (Unix reaps it here; Windows keeps no zombies).
pub fn reaped(pid: i32) -> bool {
    #[cfg(unix)]
    // Safety: waitpid with no status pointer and WNOHANG only reaps.
    return unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) } != 0;
    #[cfg(windows)]
    return !alive(pid.unsigned_abs());
}

/// `dup(2)` of a descriptor a restart hands over. Windows hands nothing over (plan 1.7): -1, so its turns pause.
pub fn dup(fd: i32) -> i32 {
    #[cfg(unix)]
    // Safety: duplicates a descriptor this process holds, closed on exec as Rust's own are: only the restart's exec
    // leaves it open (ipc::handed::across), never a process zerod starts meanwhile.
    return unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    #[cfg(windows)]
    {
        let _ = fd;
        -1
    }
}

/// A file made with `mode` (0600, 0700). On Windows it takes the ACL of its folder, which in the user's profile is
/// the user's, SYSTEM's and the administrators' only.
pub fn with_mode(options: &mut std::fs::OpenOptions, mode: u32) -> &mut std::fs::OpenOptions {
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(options, mode);
    #[cfg(windows)]
    let _ = mode;
    options
}

/// `chmod`: see `with_mode` for Windows.
pub fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode));
    #[cfg(windows)]
    {
        let _ = (path, mode);
        Ok(())
    }
}

/// Whether anyone may run the file: Unix's execute bits; on Windows every file is.
pub fn executable(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o111 != 0;
    #[cfg(windows)]
    {
        let _ = metadata;
        true
    }
}

/// Opened as the link itself rather than what it points to (O_NOFOLLOW; on Windows a reparse point is opened as
/// one), so a link put in a file's place is never followed.
pub fn no_follow(options: &mut std::fs::OpenOptions) -> &mut std::fs::OpenOptions {
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(options, libc::O_NOFOLLOW);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(options, windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    options
}

/// A symbolic link at `link` to `target`. Windows needs Developer Mode or an administrator for one.
pub fn symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    };
}

/// The process that started this one.
pub fn parent_id() -> u32 {
    #[cfg(unix)]
    return std::os::unix::process::parent_id();
    #[cfg(windows)]
    return parents().get(&std::process::id()).copied().unwrap_or(0);
}

/// Every process's parent, by pid, from one snapshot of the system's processes.
#[cfg(windows)]
pub fn parents() -> std::collections::HashMap<u32, u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let mut parents = std::collections::HashMap::new();
    // Safety: a snapshot walked with an entry of the size it's told, then closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return parents;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    parents
}

/// A process's program, or none when it's gone or not ours to see.
#[cfg(windows)]
pub fn program_of(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    let mut buffer = [0u16; 32768];
    let mut length = buffer.len() as u32;
    // Safety: a handle opened, read into a buffer of the length given, and closed.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut length);
        CloseHandle(process);
        (read != 0).then(|| String::from_utf16_lossy(&buffer[..length as usize]))
    }
}

/// A path as the system shows it to people and other programs: Windows' `canonicalize` gives `\\?\C:\…`, which
/// PATH, Claude Code's folder names and the page don't take. Unix paths are as they are.
pub fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path,
    }
}

/// The user's home: $HOME where set (Unix, and Git Bash on Windows), else the account's own (USERPROFILE).
pub fn home() -> PathBuf {
    std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from).or_else(std::env::home_dir).unwrap_or_default()
}

/// The machine's name, as the network knows it.
pub fn host_name() -> String {
    #[cfg(unix)]
    {
        let mut name = [0u8; 256];
        // Safety: gethostname writes at most the buffer's length, and terminates it.
        if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0 {
            return String::new();
        }
        std::ffi::CStr::from_bytes_until_nul(&name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
    }
    #[cfg(windows)]
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// Resolves when zerod is told to stop: SIGTERM on Unix; on Windows the console closing, a log-off or a shut-down.
pub async fn terminated() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    }
    #[cfg(windows)]
    {
        use tokio::signal::windows::{ctrl_close, ctrl_logoff, ctrl_shutdown};
        let (Ok(mut close), Ok(mut logoff), Ok(mut shutdown)) = (ctrl_close(), ctrl_logoff(), ctrl_shutdown()) else {
            return std::future::pending().await;
        };
        tokio::select! {
            _ = close.recv() => {}
            _ = logoff.recv() => {}
            _ = shutdown.recv() => {}
        }
    }
}

/// The SID of the user this process runs as, as a string (`S-1-5-21-…`).
#[cfg(windows)]
pub fn user_sid() -> Result<String, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // Safety: the token is opened, read into a buffer of the size it asked for, and closed; the string Windows made is
    // copied, then freed.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(format!("couldn't open its token: {}", std::io::Error::last_os_error()));
        }
        let mut length = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut length);
        let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
        let read = GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(), length, &mut length);
        CloseHandle(token);
        if read == 0 {
            return Err(format!("couldn't read its user: {}", std::io::Error::last_os_error()));
        }
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut text: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err(format!("couldn't name its user: {}", std::io::Error::last_os_error()));
        }
        let length = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(sid)
    }
}

/// A security descriptor from its SDDL, kept for the process's life (never freed).
#[cfg(windows)]
pub fn security_descriptor(sddl: &str) -> Result<windows_sys::Win32::Security::PSECURITY_DESCRIPTOR, String> {
    use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    let wide: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
    let mut descriptor = std::ptr::null_mut();
    // Safety: a NUL-terminated string in, a descriptor Windows allocates out.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(wide.as_ptr(), SDDL_REVISION_1, &mut descriptor, std::ptr::null_mut())
    } == 0
    {
        return Err(format!("couldn't make the security descriptor {sddl}: {}", std::io::Error::last_os_error()));
    }
    Ok(descriptor)
}
