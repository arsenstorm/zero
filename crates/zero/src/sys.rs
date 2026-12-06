//! What `zero` asks of the system that Unix and Windows give differently: zerod's sockets (named pipes on Windows),
//! the parent process, the machine's name, the local time, the account's home.

/// The pipe a socket's path names on Windows, as zerod's ipc.rs names it: the two must agree.
#[cfg(any(windows, test))]
pub fn pipe_name(path: &str) -> String {
    if path.starts_with(r"\\.\pipe\") {
        return path.into();
    }
    let key = path.replace('/', "\\").to_lowercase();
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    let file = key.rsplit('\\').next().unwrap_or_default().trim_end_matches(".sock").to_string();
    format!(r"\\.\pipe\zero-{hash:016x}-{file}")
}

#[cfg(unix)]
pub type Pipe = std::os::unix::net::UnixStream;
#[cfg(windows)]
pub type Pipe = std::fs::File;

/// A connection to the socket at `path`: its reading and writing ends.
#[cfg(unix)]
pub fn connect(path: &str) -> std::io::Result<(std::os::unix::net::UnixStream, std::os::unix::net::UnixStream)> {
    let stream = std::os::unix::net::UnixStream::connect(path)?;
    Ok((stream.try_clone()?, stream))
}

/// A named pipe opens as a file. Tried again for a few seconds while it's busy (every instance taken).
#[cfg(windows)]
pub fn connect(path: &str) -> std::io::Result<(std::fs::File, std::fs::File)> {
    const ERROR_PIPE_BUSY: i32 = 231;
    let name = pipe_name(path);
    let mut tries = 0;
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(&name) {
            Ok(pipe) => return Ok((pipe.try_clone()?, pipe)),
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY) && tries < 100 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    }
}

/// Bytes from the system's generator (/dev/urandom; Windows has none, so its preferred generator there).
pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    #[cfg(unix)]
    let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes));
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
        // Safety: a buffer of the length given; no algorithm handle with the system's preferred generator.
        unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), N as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    }
    bytes
}

/// The process that started this one.
pub fn parent_id() -> u32 {
    #[cfg(unix)]
    return std::os::unix::process::parent_id();
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        };
        let me = std::process::id();
        // Safety: a snapshot walked with an entry of the size it's told, then closed.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return 0;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snapshot, &mut entry) != 0;
            let mut parent = 0;
            while more {
                if entry.th32ProcessID == me {
                    parent = entry.th32ParentProcessID;
                    break;
                }
                more = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
            parent
        }
    }
}

/// The machine's name, as the network knows it; none when it can't be read.
pub fn host_name() -> Option<String> {
    #[cfg(unix)]
    {
        let mut name = [0u8; 256];
        // Safety: gethostname writes at most the buffer's length, and terminates it.
        if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0 {
            return None;
        }
        std::ffi::CStr::from_bytes_until_nul(&name).ok().map(|name| name.to_string_lossy().into_owned())
    }
    #[cfg(windows)]
    std::env::var("COMPUTERNAME").ok()
}

/// The account's home as the system has it, whatever $HOME says: the passwd entry's, or Windows' USERPROFILE.
pub fn account_home() -> String {
    #[cfg(unix)]
    // SAFETY: getpwuid's entry is read before any other call could replace it.
    unsafe {
        let entry = libc::getpwuid(libc::getuid());
        if entry.is_null() { "/".into() } else { std::ffi::CStr::from_ptr((*entry).pw_dir).to_string_lossy().into_owned() }
    }
    #[cfg(windows)]
    std::env::var("USERPROFILE").unwrap_or_default()
}

/// Seconds since 1970 as the local calendar has them: year, month, day, hour, minute.
pub fn local(at: i64) -> (i32, i32, i32, i32, i32) {
    #[cfg(unix)]
    {
        // SAFETY: localtime_r writes only the tm it's given.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let t = at as libc::time_t;
        unsafe { libc::localtime_r(&t, &mut tm) };
        (tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
        // Windows' 100 ns ticks since 1601.
        let ticks = (at + 11_644_473_600).max(0) as u64 * 10_000_000;
        let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        // Safety: each call reads and writes only the structures it's given.
        unsafe {
            let (mut utc, mut here): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
            if FileTimeToSystemTime(&file, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut here) == 0 {
                here = utc;
            }
            (i32::from(here.wYear), i32::from(here.wMonth), i32::from(here.wDay), i32::from(here.wHour), i32::from(here.wMinute))
        }
    }
}

#[cfg(test)]
mod tests {
    /// zerod's ipc.rs names the same pipe for this path (its test has this case too): the two must agree.
    #[test]
    fn a_pipe_is_named_as_zerod_names_it() {
        assert_eq!(super::pipe_name(r"C:\Users\A\.zero\zerod.sock"), r"\\.\pipe\zero-2342bb61a0e30885-zerod");
        assert_eq!(super::pipe_name("c:/users/a/.zero/zerod.sock"), r"\\.\pipe\zero-2342bb61a0e30885-zerod");
    }
}
