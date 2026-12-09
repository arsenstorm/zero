//! Who is at the other end of a zerod.sock connection: Zero.app, by its code signature, or anything else. Answering
//! the user's asks, changing settings, sign-ins and connections are the app's alone (server.rs, APP_ONLY): an agent
//! running as the same user can connect to the socket, but can't make its connection Zero.app's.

#[cfg(target_os = "macos")]
use std::ffi::c_void;

#[cfg(target_os = "macos")]
use crate::vault::{CFDictionaryGetValue, CFTypeRef, Cf, data, dictionary, string, text};

/// Zero.app's identifier, as it's signed (Zero Dev's in a dev build: the user's Zero can't drive a dev zerod, nor
/// Zero Dev the user's).
#[cfg(all(target_os = "macos", not(feature = "dev")))]
const APP: &str = "com.arsen.zero";
#[cfg(all(target_os = "macos", feature = "dev"))]
const APP: &str = "com.arsen.zero.dev";

#[cfg(target_os = "macos")]
/// The audit token of a Unix socket's peer (its pid is the sixth word): what the kernel says, not what the peer does.
pub fn audit_token(fd: std::os::fd::RawFd) -> Option<[u32; 8]> {
    // <sys/un.h>: SOL_LOCAL, LOCAL_PEERTOKEN.
    const SOL_LOCAL: i32 = 0;
    const LOCAL_PEERTOKEN: i32 = 6;
    let mut token = [0u32; 8];
    let mut length = std::mem::size_of_val(&token) as u32;
    let read = unsafe { getsockopt(fd, SOL_LOCAL, LOCAL_PEERTOKEN, token.as_mut_ptr().cast(), &mut length) };
    (read == 0 && length as usize == std::mem::size_of_val(&token)).then_some(token)
}

#[cfg(target_os = "macos")]
/// Whether the process with this audit token is Zero.app: valid code signed by zerod's own team, as the app's
/// identifier. Checked on the running process, so a copy re-signed by anyone else, or a process that isn't the app,
/// fails.
pub fn is_zero_app(token: Option<[u32; 8]>) -> bool {
    is_signed_peer(token, app_requirement())
}

/// Zero for Mac's identifier, as it's signed.
#[cfg(target_os = "macos")]
const MAC_APP: &str = "dev.withzero.mac";

#[cfg(target_os = "macos")]
/// Whether the process with this audit token is Zero for Mac: as is_zero_app, by its own identifier.
pub fn is_mac_app(token: Option<[u32; 8]>) -> bool {
    mac_app_requirement().is_some_and(|requirement| is_signed_peer(token, requirement))
}

#[cfg(target_os = "macos")]
/// What Zero for Mac's signature must meet: Apple's chain to zerod's own team and its identifier. None when zerod is
/// signed by no team (a standalone installed with no ZERO_SIGN): the identifier alone is anyone's to sign with, and
/// a code it mints admits a browser.
pub fn mac_app_requirement() -> Option<&'static str> {
    static REQUIREMENT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    REQUIREMENT.get_or_init(|| own_team().map(|_| requirement(MAC_APP))).as_deref()
}

#[cfg(target_os = "macos")]
/// Whether the running process the audit token names (the kernel's, never a pid looked up) meets `requirement`.
fn is_signed_peer(token: Option<[u32; 8]>, requirement: &str) -> bool {
    let Some(token) = token else { return false };
    let bytes: Vec<u8> = token.iter().flat_map(|word| word.to_ne_bytes()).collect();
    meets(unsafe { kSecGuestAttributeAudit }, &data(&bytes), requirement)
}

#[cfg(target_os = "macos")]
/// Whether the running process the guest attribute names has valid code that meets `requirement`.
fn meets(attribute: CFTypeRef, value: &Cf, requirement: &str) -> bool {
    let attributes = dictionary(&[(attribute, value.0)]);
    let mut code = std::ptr::null();
    if unsafe { SecCodeCopyGuestWithAttributes(std::ptr::null(), attributes.0, 0, &mut code) } != 0 {
        return false;
    }
    let code = Cf(code);
    let mut requirement_ref = std::ptr::null();
    if unsafe { SecRequirementCreateWithString(string(requirement).0, 0, &mut requirement_ref) } != 0 {
        return false;
    }
    let requirement_ref = Cf(requirement_ref);
    unsafe { SecCodeCheckValidity(code.0, 0, requirement_ref.0) == 0 }
}

/// The browsers whose host manifests browserSetup writes, by the team their apps are signed by: Google's (Chrome) and
/// Mozilla's (Firefox).
#[cfg(target_os = "macos")]
const BROWSER_TEAMS: [(&str, &str); 2] = [("Chrome", "EQHXZ8M8AV"), ("Firefox", "43AQ936H96")];

#[cfg(target_os = "macos")]
/// Whether the zerod.sock peer with this audit token may attach as a browser, and why not: Zero Browser by its own
/// signature (its socket is zerod's own, from serve_one), or a process Chrome or Firefox started, as each starts its
/// native host (the signed zerod) from the host manifest. The peer's signature alone wouldn't do: an agent can run
/// the signed zerod with a chrome-extension:// argument itself, but can't make Chrome its parent. What this doesn't
/// stop: an agent running as the same user can edit the host manifest (or Chrome's profile) so Chrome starts its own
/// program, so it raises the bar and isn't a wall.
pub fn may_attach_browser(token: Option<[u32; 8]>) -> Result<(), String> {
    let Some(token) = token else { return Err("the kernel named no peer".into()) };
    let bytes: Vec<u8> = token.iter().flat_map(|word| word.to_ne_bytes()).collect();
    if meets(unsafe { kSecGuestAttributeAudit }, &data(&bytes), &requirement(crate::zero_browser::IDENTIFIER)) {
        return Ok(());
    }
    let pid = token[5] as i32;
    let parent = parent(pid).ok_or_else(|| format!("pid {pid} has no parent to read"))?;
    let number = Cf(unsafe { CFNumberCreate(std::ptr::null(), K_CF_NUMBER_SINT32, (&parent as *const i32).cast()) });
    let started_by = BROWSER_TEAMS.iter().find(|(_, team)| {
        meets(unsafe { kSecGuestAttributePid }, &number, &format!("anchor apple generic and certificate leaf[subject.OU] = \"{team}\""))
    });
    match started_by {
        Some(_) => Ok(()),
        None => Err(format!("pid {pid} is neither Zero Browser nor started by Chrome or Firefox (its parent is pid {parent})")),
    }
}

#[cfg(target_os = "macos")]
/// Whether the process `pid` is `ancestor` or one of its descendants, by the kernel's parents, up to 64 steps.
pub fn descends_from(pid: i32, ancestor: i32) -> bool {
    let mut at = pid;
    for _ in 0..64 {
        if at == ancestor {
            return true;
        }
        match parent(at) {
            Some(up) if at > 1 => at = up,
            _ => return false,
        }
    }
    false
}

#[cfg(target_os = "macos")]
/// The parent of the process `pid`, as the kernel says.
pub(crate) fn parent(pid: i32) -> Option<i32> {
    short_info(pid).map(|info| info.pbsi_ppid as i32)
}

#[cfg(target_os = "macos")]
/// The user the process `pid` acts as (its effective uid: root for sudo, whoever ran it).
pub(crate) fn acts_as(pid: i32) -> Option<u32> {
    short_info(pid).map(|info| info.pbsi_uid)
}

#[cfg(target_os = "macos")]
fn short_info(pid: i32) -> Option<libc::proc_bsdshortinfo> {
    // The short form: the kernel gives it of any user's process, the full one (bsd_info) of the caller's own only. A
    // chain through root's `login` (a terminal's) or `sudo` stopped there, and a real descendant read as none.
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as i32;
    // Safety: the buffer is a proc_bsdshortinfo of the size said, filled whole when that size comes back.
    let read =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDT_SHORTBSDINFO, 0, (&mut info as *mut libc::proc_bsdshortinfo).cast(), size) };
    (read == size).then_some(info)
}

#[cfg(target_os = "macos")]
/// The program the process `pid` runs, as the kernel says.
pub(crate) fn program_of(pid: i32) -> Option<std::path::PathBuf> {
    let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // Safety: the buffer is as long as said; the kernel writes the path's length back.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    (length > 0).then(|| {
        path.truncate(length as usize);
        std::path::PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(path))
    })
}

#[cfg(target_os = "macos")]
/// What a running process must meet to be the program at `path` (its designated requirement: its identifier and
/// team where it's signed by one, else its exact code), and whether that program has the hardened runtime, which keeps
/// another process of the user's from injecting code into it or reading its memory. Read once, at start.
pub fn requirement_of(path: &std::path::Path) -> Option<(String, bool)> {
    // <Security/CSCommon.h>: kSecCSSigningInformation, and the hardened runtime's flag (kSecCodeSignatureRuntime).
    const SIGNING_INFORMATION: u32 = 1 << 1;
    const RUNTIME: i64 = 0x10000;
    let bytes = path.as_os_str().as_encoded_bytes();
    let url = Cf(unsafe { CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 0) });
    let mut code = std::ptr::null();
    if url.0.is_null() || unsafe { SecStaticCodeCreateWithPath(url.0, 0, &mut code) } != 0 {
        return None;
    }
    let code = Cf(code);
    let mut designated = std::ptr::null();
    if unsafe { SecCodeCopyDesignatedRequirement(code.0, 0, &mut designated) } != 0 {
        return None;
    }
    let designated = Cf(designated);
    let mut said = std::ptr::null();
    if unsafe { SecRequirementCopyString(designated.0, 0, &mut said) } != 0 {
        return None;
    }
    let said = Cf(said);
    let requirement = text(said.0)?;
    let mut info = std::ptr::null();
    let mut flags: i64 = 0;
    if unsafe { SecCodeCopySigningInformation(code.0, SIGNING_INFORMATION, &mut info) } == 0 {
        let info = Cf(info);
        let number = unsafe { CFDictionaryGetValue(info.0, kSecCodeInfoFlags) };
        if !number.is_null() {
            unsafe { CFNumberGetValue(number, K_CF_NUMBER_SINT64, (&mut flags as *mut i64).cast()) };
        }
    }
    Some((requirement, flags & RUNTIME != 0))
}

#[cfg(target_os = "macos")]
/// Whether the running process the audit token names has valid code that meets `requirement`.
pub(crate) fn peer_meets(token: [u32; 8], requirement: &str) -> bool {
    is_signed_peer(Some(token), requirement)
}

#[cfg(target_os = "macos")]
/// When the process `pid` started, in microseconds since 1970: with its pid, one process, whatever reuses the pid later.
pub fn started(pid: i32) -> Option<u64> {
    bsd_info(pid).map(|info| info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
}

#[cfg(target_os = "macos")]
fn bsd_info(pid: i32) -> Option<libc::proc_bsdinfo> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    let read = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size) };
    (read == size).then_some(info)
}

#[cfg(target_os = "macos")]
/// <CoreFoundation/CFNumber.h>: kCFNumberSInt32Type.
const K_CF_NUMBER_SINT32: isize = 3;
#[cfg(target_os = "macos")]
/// <CoreFoundation/CFNumber.h>: kCFNumberSInt64Type.
const K_CF_NUMBER_SINT64: isize = 4;

#[cfg(target_os = "macos")]
/// What the app's signature must meet: Apple's chain to zerod's own team, and the app's identifier.
fn app_requirement() -> &'static str {
    static REQUIREMENT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    REQUIREMENT.get_or_init(|| requirement(APP))
}

#[cfg(target_os = "macos")]
/// What code signed as one of Zero's own (`identifier`) must meet: Apple's chain to zerod's own team and that identifier.
fn requirement(identifier: &str) -> String {
    match own_team() {
        Some(team) => format!("anchor apple generic and certificate leaf[subject.OU] = \"{team}\" and identifier \"{identifier}\""),
        // ponytail: an unsigned zerod (built from source and run by hand) has no team to hold the app to, so the
        // identifier alone, which anyone can sign with; the builds `make` signs always have one.
        None => format!("identifier \"{identifier}\""),
    }
}

#[cfg(target_os = "macos")]
/// The team zerod itself is signed by; none when it isn't.
fn own_team() -> Option<String> {
    // <Security/SecCode.h>: kSecCSSigningInformation.
    const SIGNING_INFORMATION: u32 = 1 << 1;
    let mut me = std::ptr::null();
    if unsafe { SecCodeCopySelf(0, &mut me) } != 0 {
        return None;
    }
    let me = Cf(me);
    let mut info = std::ptr::null();
    if unsafe { SecCodeCopySigningInformation(me.0, SIGNING_INFORMATION, &mut info) } != 0 {
        return None;
    }
    let info = Cf(info);
    text(unsafe { CFDictionaryGetValue(info.0, kSecCodeInfoTeamIdentifier) }).filter(|team| !team.is_empty())
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn getsockopt(socket: i32, level: i32, name: i32, value: *mut c_void, length: *mut u32) -> i32;
}

#[cfg(target_os = "macos")]
#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecGuestAttributeAudit: CFTypeRef;
    static kSecGuestAttributePid: CFTypeRef;
    static kSecCodeInfoTeamIdentifier: CFTypeRef;
    static kSecCodeInfoFlags: CFTypeRef;
    fn SecCodeCopyDesignatedRequirement(code: CFTypeRef, flags: u32, requirement: *mut CFTypeRef) -> i32;
    fn SecRequirementCopyString(requirement: CFTypeRef, flags: u32, text: *mut CFTypeRef) -> i32;
    fn SecCodeCopyGuestWithAttributes(host: CFTypeRef, attributes: CFTypeRef, flags: u32, guest: *mut CFTypeRef) -> i32;
    fn SecRequirementCreateWithString(text: CFTypeRef, flags: u32, requirement: *mut CFTypeRef) -> i32;
    fn SecCodeCheckValidity(code: CFTypeRef, flags: u32, requirement: CFTypeRef) -> i32;
    fn SecCodeCopySelf(flags: u32, me: *mut CFTypeRef) -> i32;
    fn SecCodeCopySigningInformation(code: CFTypeRef, flags: u32, information: *mut CFTypeRef) -> i32;
}

#[cfg(target_os = "macos")]
/// Whether the app bundle at `path` is validly signed by zerod's own team as `identifier`: checked before zerod
/// starts it, so a bundle swapped in by anyone else isn't handed a socket to zerod. Unsigned zerod: the identifier alone.
pub fn is_signed_app(path: &std::path::Path, identifier: &str) -> bool {
    signed_as(path, &requirement(identifier))
}

#[cfg(target_os = "macos")]
/// Whether the code at `path` is validly signed and meets `requirement_text` (a code requirement, as `codesign -R`).
pub fn signed_as(path: &std::path::Path, requirement_text: &str) -> bool {
    let bytes = path.as_os_str().as_encoded_bytes();
    let url = Cf(unsafe { CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 1) });
    let mut code = std::ptr::null();
    if url.0.is_null() || unsafe { SecStaticCodeCreateWithPath(url.0, 0, &mut code) } != 0 {
        return false;
    }
    let code = Cf(code);
    let mut requirement = std::ptr::null();
    if unsafe { SecRequirementCreateWithString(string(requirement_text).0, 0, &mut requirement) } != 0 {
        return false;
    }
    let requirement = Cf(requirement);
    unsafe { SecStaticCodeCheckValidity(code.0, 0, requirement.0) == 0 }
}

#[cfg(target_os = "macos")]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFNumberCreate(allocator: CFTypeRef, kind: isize, value: *const c_void) -> CFTypeRef;
    fn CFNumberGetValue(number: CFTypeRef, kind: isize, value: *mut c_void) -> u8;
    fn CFURLCreateFromFileSystemRepresentation(allocator: CFTypeRef, path: *const u8, length: isize, directory: u8) -> CFTypeRef;
}

#[cfg(target_os = "macos")]
#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecStaticCodeCreateWithPath(path: CFTypeRef, flags: u32, code: *mut CFTypeRef) -> i32;
    fn SecStaticCodeCheckValidity(code: CFTypeRef, flags: u32, requirement: CFTypeRef) -> i32;
}

/// Linux: the peer's credentials as the kernel took them at connect (SO_PEERCRED), in the audit token's places (uid
/// second, gid third, pid sixth), its pid as zerod's PID namespace numbers it (a sandboxed task's own is another).
#[cfg(target_os = "linux")]
pub fn audit_token(fd: std::os::fd::RawFd) -> Option<[u32; 8]> {
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let read = unsafe { libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &mut length) };
    (read == 0 && cred.pid > 0).then_some([0, cred.uid, cred.gid, 0, 0, cred.pid as u32, 0, 0])
}

// Elsewhere there is no Zero.app and no code signature to check: no peer is the app, and no bundle is signed.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
pub fn audit_token(_: std::os::fd::RawFd) -> Option<[u32; 8]> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn is_zero_app(_: Option<[u32; 8]>) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn is_mac_app(_: Option<[u32; 8]>) -> bool {
    false
}

/// Linux: by /proc's parents, up to 64 steps. A parent id names a process that may have ended and had its id given to
/// another, so a step to a parent started after its child stops the walk.
#[cfg(target_os = "linux")]
pub fn descends_from(pid: i32, ancestor: i32) -> bool {
    // Its parent and its start, from /proc/<pid>/stat: fields 4 and 22, counted after the name's closing parenthesis.
    let stat = |pid: i32| -> Option<(i32, u64)> {
        let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let fields: Vec<&str> = text.rsplit_once(')')?.1.split_whitespace().collect();
        Some((fields.get(1)?.parse().ok()?, fields.get(19)?.parse().ok()?))
    };
    let mut at = pid;
    for _ in 0..64 {
        if at == ancestor {
            return true;
        }
        let Some((parent, started)) = stat(at) else { return false };
        if parent <= 0 || stat(parent).is_none_or(|(_, before)| before > started) {
            return false;
        }
        at = parent;
    }
    false
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
pub fn descends_from(pid: i32, ancestor: i32) -> bool {
    pid == ancestor
}

/// Windows: an ancestor that leads a job (an agent's, sys::into_job) has inside it what's in the job, by the job's own
/// list (plan-windows.md 1.6): exact, and it holds what left its parent. Any other (a terminal's shell) by one
/// snapshot's parents, up to 64 steps. A parent id names a process that may have ended and had its id given to
/// another, so a step to a parent started after its child stops the walk.
#[cfg(windows)]
pub fn descends_from(pid: i32, ancestor: i32) -> bool {
    if let Some(members) = u32::try_from(ancestor).ok().and_then(crate::sys::job_members) {
        return u32::try_from(pid).is_ok_and(|pid| members.contains(&pid));
    }
    let parents = crate::sys::parents();
    let mut at = pid;
    for _ in 0..64 {
        if at == ancestor {
            return true;
        }
        let Some(&parent) = u32::try_from(at).ok().and_then(|at| parents.get(&at)) else { return false };
        let parent = parent as i32;
        if parent == 0 || parent == at || started(parent).zip(started(at)).is_some_and(|(p, c)| p > c) {
            return false;
        }
        at = parent;
    }
    false
}

/// When the process started, in Windows' 100 ns ticks: compared only with itself.
#[cfg(windows)]
pub fn started(pid: i32) -> Option<u64> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let empty = || FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (empty(), empty(), empty(), empty());
    // Safety: a handle opened, read and closed here.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, u32::try_from(pid).ok()?);
        if process.is_null() {
            return None;
        }
        let read = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
        CloseHandle(process);
        (read != 0).then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
/// /proc's start time, in clock ticks since boot: compared only with itself.
pub fn started(pid: i32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()
}

#[cfg(not(target_os = "macos"))]
pub fn may_attach_browser(_: Option<[u32; 8]>) -> Result<(), String> {
    Err("no code signature to check here".into())
}

#[cfg(not(target_os = "macos"))]
pub fn is_signed_app(_: &std::path::Path, _: &str) -> bool {
    false
}
