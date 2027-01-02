//! What only zerod reads: the integrations' tokens (Slack, Linear) and the switches that let agents write through them.
//! The user's zerod keeps them in a Keychain item of its own, written with the Security framework, so the item trusts
//! zerod's code alone (its designated requirement: its identifier and team, which new builds keep). Any other process
//! of the user's, an agent's `security find-generic-password` or curl script among them, gets the Keychain's prompt for
//! the login password, which the user can deny; nothing is read without it. A zerod on another home (tests, a copy run
//! by hand) keeps its own in a file there. Two items: the tokens and switches (`TOKENS`), and this machine's mesh keys
//! (`MESH`, mesh/home.rs), apart so an older zerod, which rebuilds the first from the fields it knows, can't drop them.

#[cfg(target_os = "macos")]
use std::ffi::c_void;
use std::path::{Path, PathBuf};

/// The Keychain item: what its prompt names.
#[cfg(all(target_os = "macos", not(feature = "dev")))]
const SERVICE: &str = "Zero integrations";
#[cfg(all(target_os = "macos", feature = "dev"))]
const SERVICE: &str = "Zero Dev integrations";
/// The items' accounts.
pub const TOKENS: &str = "zerod";
pub const MESH: &str = "zerod mesh";

pub enum Vault {
    /// zerod's Keychain item of that account: in the user's keychains, or (a test) in the keychain file given.
    Keychain(Option<PathBuf>, &'static str),
    /// A file readable by the user alone.
    File(PathBuf),
}

/// Where a zerod on `home` keeps its tokens and its mesh keys: the user's own (`own`) in its Keychain items; any other
/// (a test's, an isolated build's, any on a system without a Keychain) in files in its home, readable by the user alone.
pub fn for_home(home: &Path, own: bool) -> (Vault, Vault) {
    if own && KEYCHAIN && !crate::own::isolated() {
        (Vault::Keychain(None, TOKENS), Vault::Keychain(None, MESH))
    } else {
        (Vault::File(home.join("secrets.json")), Vault::File(home.join("mesh.json")))
    }
}

/// The standalone never calls the Keychain: its secrets are in files in its Zero folder.
const NO_KEYCHAIN: &str = "Zero keeps nothing in the Keychain";

impl Vault {
    pub fn read(&self) -> Result<Option<Vec<u8>>, String> {
        match self {
            Vault::Keychain(..) if crate::own::STANDALONE => Err(NO_KEYCHAIN.into()),
            Vault::Keychain(keychain, account) => keychain_read(keychain.as_deref(), account),
            Vault::File(file) => match std::fs::read(file) {
                Ok(data) => Ok(Some(data)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.to_string()),
            },
        }
    }

    /// Where it is, for the user: a file's path, or the Keychain item.
    pub fn place(&self) -> String {
        match self {
            Vault::Keychain(_, account) => format!("the Keychain item for {account}"),
            Vault::File(file) => file.display().to_string(),
        }
    }

    pub fn write(&self, data: &[u8]) -> Result<(), String> {
        match self {
            Vault::Keychain(..) if crate::own::STANDALONE => Err(NO_KEYCHAIN.into()),
            Vault::Keychain(keychain, account) => keychain_write(keychain.as_deref(), account, data),
            Vault::File(file) => crate::integrations::write_private(file, data),
        }
    }
}

/// The Keychain fails rather than prompting, for this process (a test of the Keychain item, which mustn't show the
/// user a dialog).
pub fn no_prompts() {
    #[cfg(target_os = "macos")]
    {
        let _switch = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { SecKeychainSetUserInteractionAllowed(0) };
    }
}

/// The process's Keychain switch, held while it's turned (`no_prompts`).
#[cfg(target_os = "macos")]
static SWITCH: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Whether the Keychain may ask the user, for this process (`no_prompts`).
#[cfg(target_os = "macos")]
pub fn prompts_allowed() -> bool {
    let mut allowed = 0u8;
    unsafe { SecKeychainGetUserInteractionAllowed(&mut allowed) };
    allowed != 0
}

/// Whether this system has a Keychain: only macOS does. Elsewhere the user's own zerod keeps its secrets in files, as
/// any other zerod does.
pub const KEYCHAIN: bool = cfg!(target_os = "macos");

#[cfg(not(target_os = "macos"))]
fn keychain_read(_: Option<&Path>, _: &str) -> Result<Option<Vec<u8>>, String> {
    Err(NO_SYSTEM_KEYCHAIN.into())
}

#[cfg(not(target_os = "macos"))]
fn keychain_write(_: Option<&Path>, _: &str, _: &[u8]) -> Result<(), String> {
    Err(NO_SYSTEM_KEYCHAIN.into())
}

#[cfg(not(target_os = "macos"))]
const NO_SYSTEM_KEYCHAIN: &str = "this system has no Keychain";

/// Whether `home` is the account's own home folder (its passwd entry), not just what HOME says: under another HOME the
/// Keychain looks for the default keychain there, finds none, and asks the user in a dialog.
#[cfg(windows)]
pub fn accounts_home(home: &Path) -> bool {
    // The account's own home is USERPROFILE (std's home_dir), whatever HOME says.
    let own = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
    own.and_then(|own| std::fs::canonicalize(own).ok()).is_some_and(|own| std::fs::canonicalize(home).ok() == Some(own))
}

#[cfg(unix)]
pub fn accounts_home(home: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let entry = unsafe { libc::getpwuid(libc::getuid()) };
    if entry.is_null() || unsafe { (*entry).pw_dir.is_null() } {
        return false;
    }
    let own = std::ffi::OsStr::from_bytes(unsafe { std::ffi::CStr::from_ptr((*entry).pw_dir) }.to_bytes());
    std::fs::canonicalize(own).ok().is_some_and(|own| std::fs::canonicalize(home).ok() == Some(own))
}

#[cfg(target_os = "macos")]
pub(crate) type CFTypeRef = *const c_void;

#[cfg(target_os = "macos")]
/// A Core Foundation object this code owns: released when dropped.
pub(crate) struct Cf(pub CFTypeRef);

#[cfg(target_os = "macos")]
impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

#[cfg(target_os = "macos")]
const UTF8: u32 = 0x0800_0100;
#[cfg(target_os = "macos")]
const NOT_FOUND: i32 = -25300;

#[cfg(target_os = "macos")]
pub(crate) fn string(text: &str) -> Cf {
    Cf(unsafe { CFStringCreateWithBytes(std::ptr::null(), text.as_ptr(), text.len() as isize, UTF8, 0) })
}

#[cfg(target_os = "macos")]
pub(crate) fn data(bytes: &[u8]) -> Cf {
    Cf(unsafe { CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize) })
}

#[cfg(target_os = "macos")]
pub(crate) fn dictionary(pairs: &[(CFTypeRef, CFTypeRef)]) -> Cf {
    let (keys, values): (Vec<_>, Vec<_>) = pairs.iter().copied().unzip();
    Cf(unsafe {
        CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            pairs.len() as isize,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        )
    })
}

#[cfg(target_os = "macos")]
/// A CFString's text, however long (a code's requirement runs past 256 bytes).
pub(crate) fn text(string: CFTypeRef) -> Option<String> {
    if string.is_null() {
        return None;
    }
    let most = unsafe { CFStringGetMaximumSizeForEncoding(CFStringGetLength(string), UTF8) };
    let mut buffer = vec![0u8; most.max(0) as usize + 1];
    (unsafe { CFStringGetCString(string, buffer.as_mut_ptr().cast(), buffer.len() as isize, UTF8) } != 0)
        .then(|| String::from_utf8_lossy(&buffer[..buffer.iter().position(|b| *b == 0).unwrap_or(0)]).to_string())
}

#[cfg(target_os = "macos")]
/// The item's query: by service and account, in the keychain given (or the user's own).
fn with_item<T>(
    keychain: Option<&Path>, account: &str, more: &[(CFTypeRef, CFTypeRef)], body: impl FnOnce(CFTypeRef, CFTypeRef) -> T,
) -> Result<T, String> {
    let (service, account) = (string(SERVICE), string(account));
    let opened = match keychain {
        Some(path) => {
            let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
            let mut opened = std::ptr::null();
            let status = unsafe { SecKeychainOpen(path.as_ptr(), &mut opened) };
            if status != 0 {
                return Err(format!("the keychain didn't open ({status})"));
            }
            Some(Cf(opened))
        }
        None => None,
    };
    let list = opened.as_ref().map(|k| Cf(unsafe { CFArrayCreate(std::ptr::null(), &k.0, 1, &raw const kCFTypeArrayCallBacks) }));
    unsafe {
        let mut pairs = vec![(kSecClass, kSecClassGenericPassword), (kSecAttrService, service.0), (kSecAttrAccount, account.0)];
        pairs.extend_from_slice(more);
        // Where to look (a search list) and where a new item goes (a keychain) are separate keys.
        let mut search = pairs.clone();
        if let Some(list) = &list {
            search.push((kSecMatchSearchList, list.0))
        }
        let search = dictionary(&search);
        let mut add = pairs;
        if let Some(keychain) = &opened {
            add.push((kSecUseKeychain, keychain.0))
        }
        let add = dictionary(&add);
        Ok(body(search.0, add.0))
    }
}

/// Whether `service` is the name Claude Code gives an account folder's item: "Claude Code-credentials-" and eight hex
/// digits (signins.rs `claude_keychain`). Never the user's own folder's item, which has no suffix.
pub fn claude_folder_item(service: &str) -> bool {
    service.strip_prefix("Claude Code-credentials-").is_some_and(|hash| hash.len() == 8 && hash.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Claude Code's item of an account folder (signins.rs `claude_items`), read-only, by that name alone: the one thing a
/// build that keeps its own secrets in files reads from the Keychain, as Claude Code keeps a Mac's /login only there.
/// Read through `/usr/bin/security`, as Claude Code writes the item: it trusts that tool already (its partition is
/// `apple-tool:`), so macOS asks nothing, and reading through it trusts no one new. (Through the Security framework in
/// zerod's own process, macOS asked the user for each item and again after each renewal: 2026-12-07.) Any process of
/// the user that can run `security` could read it so: that is Claude Code's choice for its item, not zerod's. One
/// read at a time, on a thread of its own (signins.rs). None: no such item, or a name not that one. An error: the
/// user's Deny, not asked again on its own, or not now.
#[cfg(target_os = "macos")]
pub fn claude_item(service: &str, account: &str) -> Result<Option<String>, crate::signins::Unread> {
    if cfg!(feature = "dev") || !claude_folder_item(service) {
        return Ok(None);
    }
    // Through /usr/bin/security, as Claude Code writes the item: the item trusts that tool, so macOS asks nothing
    // (through the Security framework in zerod's own process, it asked the user for each item, again at each renewal).
    let ran = std::process::Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", service, "-a", account, "-w"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    let read = match &ran {
        Ok(out) => security_answer(out.status.code(), &out.stdout),
        Err(_) => security_answer(None, b""),
    };
    // A read that brought no login leaves one line: the item's name and security's status, never a value. Once per
    // cause for each item, not at every try.
    static SAID: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> = std::sync::Mutex::new(None);
    let mut said = SAID.lock().unwrap();
    let said = said.get_or_insert_with(Default::default);
    if let Ok(None) | Err(_) = read {
        let status = ran.as_ref().ok().and_then(|out| out.status.code());
        let cause = format!("security exited {status:?} ({read:?})");
        if said.get(service) != Some(&cause) {
            eprintln!("zerod: Keychain item {service:?} not read: {cause}");
            said.insert(service.into(), cause);
        }
    } else {
        said.remove(service);
    }
    read
}

/// What `security find-generic-password -w` said, by its exit status: 0 its value (one line, as printed); 44 no such
/// item; 128 the user's Deny (when the item doesn't trust it and macOS asked); anything else, or none, not now.
pub fn security_answer(status: Option<i32>, printed: &[u8]) -> Result<Option<String>, crate::signins::Unread> {
    match status {
        Some(0) => Ok(std::str::from_utf8(printed).ok().map(|text| text.strip_suffix('\n').unwrap_or(text).to_string())),
        Some(44) => Ok(None),
        Some(128) => Err(crate::signins::Unread::Denied),
        _ => Err(crate::signins::Unread::NotNow),
    }
}

/// Claude Code's item of an account folder written (none removes it), by that name alone: a rotating login's lease
/// taken here (its whole login) or lost (its access token alone), lease.rs. Through `security -i`, the value on its
/// input, never a command line, as Claude Code writes the item: it keeps trusting `security`, and Claude Code with it.
/// What it kept is read back. Never in a dev build.
#[cfg(target_os = "macos")]
pub fn write_claude_item(service: &str, account: &str, value: Option<&str>) -> Result<(), String> {
    use std::io::Write;
    if cfg!(feature = "dev") || !claude_folder_item(service) {
        return Err(format!("{service} isn't a Claude Code folder's item"));
    }
    let Some(value) = value else {
        let output = std::process::Command::new("/usr/bin/security")
            .args(["delete-generic-password", "-s", service, "-a", account])
            .output()
            .map_err(|e| e.to_string())?;
        return if output.status.success() || output.status.code() == Some(44) { Ok(()) } else { Err("the Keychain refused".into()) };
    };
    if !crate::mcp_servers::fits_keychain(service, account, value) {
        return Err(format!("too long to give the Keychain without a command line ({} bytes)", value.len()));
    }
    let mut child = std::process::Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let line = crate::mcp_servers::security_line(service, account, value);
    child.stdin.take().ok_or("no input")?.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())?;
    if claude_item(service, account).ok().flatten().as_deref() != Some(value) {
        return Err("the Keychain didn't keep it".into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn write_claude_item(_: &str, _: &str, _: Option<&str>) -> Result<(), String> {
    Err("this system has no Keychain".into())
}

#[cfg(not(target_os = "macos"))]
pub fn claude_item(_: &str, _: &str) -> Result<Option<String>, crate::signins::Unread> {
    Ok(None)
}

#[cfg(target_os = "macos")]
fn keychain_read(keychain: Option<&Path>, account: &str) -> Result<Option<Vec<u8>>, String> {
    let status_and_data = with_item(keychain, account, &unsafe { [(kSecReturnData, kCFBooleanTrue)] }, |query, _| {
        let mut found = std::ptr::null();
        let status = unsafe { SecItemCopyMatching(query, &mut found) };
        let found = Cf(found);
        let bytes = (status == 0 && !found.0.is_null())
            .then(|| unsafe { std::slice::from_raw_parts(CFDataGetBytePtr(found.0), CFDataGetLength(found.0) as usize).to_vec() });
        (status, bytes)
    })?;
    match status_and_data {
        (0, bytes) => Ok(bytes),
        (NOT_FOUND, _) => Ok(None),
        (status, _) => Err(format!("the Keychain refused zerod its item ({status})")),
    }
}

#[cfg(target_os = "macos")]
/// Updated in place, so the item keeps the access it was made with; made, the first time, trusting zerod alone (the
/// Security framework's default for an item a program adds: the program, and its team's partition).
fn keychain_write(keychain: Option<&Path>, account: &str, bytes: &[u8]) -> Result<(), String> {
    let value = data(bytes);
    let label = string(SERVICE);
    let status = with_item(keychain, account, &[], |query, _| {
        let change = dictionary(&unsafe { [(kSecValueData, value.0)] });
        unsafe { SecItemUpdate(query, change.0) }
    })?;
    let status = match status {
        NOT_FOUND => with_item(keychain, account, &unsafe { [(kSecValueData, value.0), (kSecAttrLabel, label.0)] }, |_, add| unsafe {
            SecItemAdd(add, std::ptr::null_mut())
        })?,
        status => status,
    };
    if status == 0 { Ok(()) } else { Err(format!("the Keychain didn't keep zerod's item ({status})")) }
}

#[cfg(target_os = "macos")]
#[repr(C)]
pub(crate) struct Callbacks {
    _private: [u8; 0],
}

#[cfg(target_os = "macos")]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: Callbacks;
    static kCFTypeDictionaryValueCallBacks: Callbacks;
    static kCFTypeArrayCallBacks: Callbacks;
    static kCFBooleanTrue: CFTypeRef;
    fn CFRelease(object: CFTypeRef);
    fn CFStringCreateWithBytes(allocator: CFTypeRef, bytes: *const u8, length: isize, encoding: u32, external: u8) -> CFTypeRef;
    fn CFStringGetCString(string: CFTypeRef, buffer: *mut i8, size: isize, encoding: u32) -> u8;
    fn CFStringGetLength(string: CFTypeRef) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFDataCreate(allocator: CFTypeRef, bytes: *const u8, length: isize) -> CFTypeRef;
    fn CFDataGetBytePtr(data: CFTypeRef) -> *const u8;
    fn CFDataGetLength(data: CFTypeRef) -> isize;
    fn CFArrayCreate(allocator: CFTypeRef, values: *const CFTypeRef, count: isize, callbacks: *const Callbacks) -> CFTypeRef;
    fn CFDictionaryCreate(
        allocator: CFTypeRef, keys: *const CFTypeRef, values: *const CFTypeRef, count: isize, key_callbacks: *const Callbacks,
        value_callbacks: *const Callbacks,
    ) -> CFTypeRef;
    pub(crate) fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
}

#[cfg(target_os = "macos")]
#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecClass: CFTypeRef;
    static kSecClassGenericPassword: CFTypeRef;
    static kSecAttrService: CFTypeRef;
    static kSecAttrAccount: CFTypeRef;
    static kSecAttrLabel: CFTypeRef;
    static kSecValueData: CFTypeRef;
    static kSecReturnData: CFTypeRef;
    static kSecMatchSearchList: CFTypeRef;
    static kSecUseKeychain: CFTypeRef;
    fn SecItemCopyMatching(query: CFTypeRef, result: *mut CFTypeRef) -> i32;
    fn SecItemUpdate(query: CFTypeRef, change: CFTypeRef) -> i32;
    fn SecItemAdd(attributes: CFTypeRef, result: *mut CFTypeRef) -> i32;
    fn SecKeychainOpen(path: *const std::ffi::c_char, keychain: *mut CFTypeRef) -> i32;
    fn SecKeychainSetUserInteractionAllowed(allowed: u8) -> i32;
    fn SecKeychainGetUserInteractionAllowed(allowed: *mut u8) -> i32;
}
