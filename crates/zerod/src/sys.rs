//! What zerod asks of the system that Unix and Windows give differently (build-dev/web/plan-windows.md): signals and
//! process groups, file modes, links, the home folder. On Unix each is libc's call as before.

use std::path::{Path, PathBuf};

pub const SIGTERM: i32 = 15;
pub const SIGKILL: i32 = 9;

/// `kill(2)`: `signal` to `pid`, or to its process group when `pid` is negative; 0 asks whether it is there. 0 when
/// it was sent.
#[cfg(unix)]
pub fn kill(pid: i32, signal: i32) -> i32 {
    // Safety: kill only sends a signal.
    unsafe { libc::kill(pid, signal) }
}

/// Windows has no signals and no process groups. A negative `pid` ends the tree under it, any other signal but 0 ends
/// the process: there is no polite way to ask a process with no console.
// ponytail: taskkill walks parent ids, which misses a process whose parent ended; a Job object per task (plan 1.3) does not.
#[cfg(windows)]
pub fn kill(pid: i32, signal: i32) -> i32 {
    let target = pid.unsigned_abs();
    if signal == 0 {
        return if alive(target) { 0 } else { -1 };
    }
    if pid < 0 {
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
    // Safety: dup only duplicates a descriptor this process holds.
    return unsafe { libc::dup(fd) };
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
