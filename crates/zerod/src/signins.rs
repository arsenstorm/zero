//! The CLIs' sign-ins, kept by Zero and handed to each CLI as a task starts, in the form that CLI reads one. The CLIs
//! still make every call to their providers; Zero never does. What a sign-in is (its CLI, kind and name) is kept here,
//! in a file only the user reads; its value is in the Keychain, or (a Codex account) in the home Codex keeps it in.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::model::Provider;
use crate::process::Variables;

/// The Keychain service sign-ins' values are kept under, by the sign-in's id.
#[cfg(not(feature = "dev"))]
pub const KEYCHAIN: &str = "Zero sign-ins";
#[cfg(feature = "dev")]
pub const KEYCHAIN: &str = "Zero Dev sign-ins";

const ACTIVITY: &str = "activity.json";

/// Where a zerod with no Keychain to use (an isolated build, or off macOS) keeps sign-ins' values, in its home.
pub const VALUES: &str = "signins-secrets.json";
/// The logins a zerod held as it became its new build (`hand_over`), and how long that may take to be read as held.
const HELD: &str = "lease-held.json";
pub const HELD_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

/// Reads a value from the Keychain (service, account); a stand-in in tests.
pub type Secrets = Arc<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

/// Reads Claude Code's item of an account folder (service, account): none if there's none (`claude_items`); a
/// stand-in in tests.
pub type ItemReader = Arc<dyn Fn(&str, &str) -> Result<Option<String>, Unread> + Send + Sync>;

/// Why a Claude item wasn't read from the Keychain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// The user's Deny: not asked again until they ask (`ask_keychain_again`) or zerod starts again.
    Denied,
    /// It couldn't ask now (locked, no one at the screen, as over ssh): tried again later, at most once a minute.
    NotNow,
}

/// What's known of each Claude item read from the Keychain, by its service name (`keychain_item`).
#[derive(Default)]
struct Items {
    /// Its value as last read, whether that's current (else read again at the next need), and when it was last tried
    /// (Unix seconds).
    read: std::collections::HashMap<String, (Option<String>, bool, i64)>,
    /// When the user last asked for the Claude logins to be read again (`ask_keychain_again`).
    asked: i64,
    /// Refused (the user's Deny): not asked again until zerod starts again or the user asks (`ask_keychain_again`).
    refused: std::collections::HashSet<String>,
    /// A read under way: one at a time, as a question waits on the user.
    reading: bool,
    /// Items found missing (or not read), and when (Unix seconds): not looked for again within a minute (`read_item`).
    missing: std::collections::HashMap<String, i64>,
}

/// Writes a value to the Keychain (service, account, value; none removes it); a stand-in in tests.
pub type Store = Arc<dyn Fn(&str, &str, Option<&str>) -> Result<(), String> + Send + Sync>;

/// Whether a Claude Code folder has a process running in it (`folder_in_use`); a stand-in in tests.
pub type InUse = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

/// The account an MCP server's sign-in is kept under in KEYCHAIN: "mcp:" and Claude Code's name for it (its name and a
/// hash of where it is).
const MCP_SIGN_IN: &str = "mcp:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// Claude Code's long-lived token (`claude setup-token`).
    Token,
    /// A provider's API key.
    ApiKey,
    /// A Codex home of its own, where Codex keeps (and refreshes) its sign-in.
    CodexHome,
    /// A Claude Code folder of its own (`CLAUDE_CONFIG_DIR`), where Claude Code keeps (and refreshes) its sign-in.
    ClaudeHome,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignIn {
    #[serde(default)]
    pub id: String,
    pub cli: Provider,
    pub kind: Kind,
    /// What it's called: the account's email, or the user's name for a key.
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// An OpenCode provider's key: the variable OpenCode reads it from (OPENCODE_API_KEY, ANTHROPIC_API_KEY…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variable: Option<String>,
    /// Still being signed in (a Codex account waiting on the browser): no one's default, and no task starts as it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending: bool,
    /// Whether a task is carried on as this account when another reaches its limit, is signed out or is refused a
    /// model: the user's word (`set_at_limit`). Unset, as its kind is by itself (`SignIns::at_limit`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_limit: Option<bool>,
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    signins: Vec<SignIn>,
    /// Each CLI's default, by its name.
    #[serde(default)]
    defaults: std::collections::BTreeMap<String, String>,
    /// Each sign-in's usage as its CLI last reported it, by id: what choosing an account goes by.
    #[serde(default)]
    usage: std::collections::BTreeMap<String, crate::model::Usage>,
    /// The models each sign-in's provider refused it (no access), by id: never chosen for them.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    refused: std::collections::BTreeMap<String, Vec<String>>,
    /// Sign-ins removed, by id: what their activity is shown as.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    former: std::collections::BTreeMap<String, SignIn>,
    /// The turns from before Zero counted them have been counted from the transcripts (`count_earlier_turns`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    earlier_counted: bool,
    /// When a turn last ended on each account (Unix seconds), by id: the app's most recently used account.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    last_turn: std::collections::BTreeMap<String, i64>,
    /// The MCP servers' sign-ins Zero keeps (each in the Keychain), by Claude Code's name for each.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    mcp: std::collections::BTreeSet<String>,
    /// When each sign-in was last saved or renamed here (Unix ms), by id: between linked machines the later one wins
    /// (`take_shared`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    changed: std::collections::BTreeMap<String, i64>,
    /// Logins made on another machine, by id, with that Mac's device key: only it gives a copy its name and removal
    /// (`take_login`). Its folder has the access token alone, but while this machine holds its lease (lease.rs).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    copies: std::collections::BTreeMap<String, String>,
    /// The linked Macs, by device key, this one has given its sign-ins to: each is named once in a note (tunnel.rs).
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    given: std::collections::BTreeSet<String>,
    /// The user was told, once, why macOS may ask whether zerod may read a Claude login (`keychain_note_due`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    keychain_noted: bool,
    /// Each rotating login's lease as this machine last knew it, by id (lease.rs).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    leases: std::collections::BTreeMap<String, Lease>,
    /// Copies whose folder's login Zero wrote whole into its Claude Code Keychain item on this Mac (a lease taken here):
    /// read and written there from then on, as Claude Code does.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    keychained: std::collections::BTreeSet<String>,
    /// Claude logins known to have reached their fixed end (`login_ended`), by id, with the generation they ended at: a
    /// later generation (signed in again) isn't ended. Only that clears it, so no linked Mac's word flips it back.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    ended: std::collections::BTreeMap<String, u64>,
    /// Claude logins the user was told would end soon (`end_warnings`), by id, with the end they were told of: once each.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    warned: std::collections::BTreeMap<String, i64>,
}

/// A rotating login's lease (lease.rs): who may refresh it, since which epoch, and the latest generation of its tokens
/// known. Shared with the login over the link, never its tokens in signins.json.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lease {
    pub epoch: u64,
    /// The holder's signing key (base64): none, no machine has held it yet.
    #[serde(default)]
    pub holder: Option<String>,
    #[serde(default)]
    pub generation: u64,
    /// When its holder last renewed it, by the holder's clock (ms): a later one heard is its renewal heard here.
    #[serde(default)]
    pub renewed: i64,
    /// Granted by the witness (else taken lazily): only the witness gives a witnessed lease back to a machine away.
    #[serde(default)]
    pub witnessed: bool,
}

impl Lease {
    /// Whether `other` is a later lease: a higher epoch, or the same epoch claimed by a higher key (two lazy takes).
    pub fn beaten_by(&self, other: &Lease) -> bool {
        other.epoch > self.epoch || (other.epoch == self.epoch && other.holder > self.holder)
    }
}

/// What a lease's round goes by (lease.rs `round`).
pub struct LeaseState {
    pub lease: Lease,
    /// This machine is its holder, as the lease says.
    pub mine: bool,
    /// This machine's CLI may refresh it now: granted and not since doubted.
    pub holding: bool,
    /// Its folder has a refresh token.
    pub folder_refreshes: bool,
    /// The generation of the whole login kept here.
    pub have: u64,
    /// When its access token ends (ms).
    pub ends: Option<i64>,
    /// A task here got a 401 on it.
    pub wanted: bool,
    /// Since its holder's renewal was last heard here (or this machine's own).
    pub since_heard: std::time::Duration,
    /// Since this machine sent the ask the witness last renewed it on.
    pub since_renewed: std::time::Duration,
    /// Its whole login couldn't be written into its folder here: this machine doesn't hold it until back from away.
    pub cant_hold: bool,
    /// Signed in again here: asked for at each round until this machine holds it or another holds this login.
    pub again: bool,
}

/// What of the lease is known in memory alone: a restart is back from away.
#[derive(Default)]
struct Live {
    /// Logins this machine's CLI may refresh now.
    holding: std::collections::HashSet<String>,
    heard: std::collections::HashMap<String, tokio::time::Instant>,
    renewed: std::collections::HashMap<String, tokio::time::Instant>,
    /// Logins a task's 401 asked a take for.
    wanted: std::collections::HashSet<String>,
    /// Logins signed in again here (`signed_in_again`): taken as soon as the witness gives them.
    again: std::collections::HashSet<String>,
    /// Logins whose whole login its folder here refused (`restore`).
    cant_hold: std::collections::HashSet<String>,
    /// What each login's row says of its lease (lease.rs `NOT_IN_ACCOUNT`).
    notes: std::collections::HashMap<String, &'static str>,
    /// Logins whose holder's CLI refused to renew them (`renewal_refused`): said on their rows before any other note.
    refused: std::collections::HashSet<String>,
    /// Logins whose folder lost its refresh token here, their CLIs not yet started again (daemon `restart_lost`).
    lost: std::collections::HashSet<String>,
    /// macOS is going to sleep (`before_sleep`): no round asks the witness, no folder gets its whole login, until back
    /// from away.
    asleep: bool,
    /// Whole logins, where this zerod has no store to keep them in.
    kept: std::collections::HashMap<String, String>,
    /// Logins whose folder here may be older than the linked Macs' (back from away), until one gives it.
    stale: std::collections::HashSet<String>,
    /// How many times a linked Mac has given each login since zerod started (`take_login`).
    gifts: std::collections::HashMap<String, u64>,
    /// The lease was carried over a graceful restart (`carry_over`), until the first round (`started`).
    carried: bool,
}

pub struct SignIns {
    file: PathBuf,
    /// Where accounts' own folders are: `<cli>-homes/<id>`.
    home: PathBuf,
    kept: Mutex<Kept>,
    secrets: Mutex<Secrets>,
    /// Reads Claude Code's item of an account folder of Zero's own, and nothing else (`claude_login`): on a Mac, the
    /// Keychain, even in a build that keeps its own values in a file. The one exception to that build's "never the
    /// Keychain": Claude Code keeps a Mac's /login there, and a linked Mac gets its access token only if it's read.
    /// Read-only, through /usr/bin/security, which the item trusts (`vault::claude_item`): never another item.
    claude_items: Mutex<ItemReader>,
    items: Arc<Mutex<Items>>,
    /// signins.json was there but didn't read: nothing is saved over it.
    unreadable: bool,
    /// Writes to the Keychain: none, Zero writes nothing there (tests not given one, so they never touch the user's).
    store: Mutex<Option<Store>>,
    /// Values kept in VALUES, not the Keychain: `secrets` and `store` are that file's.
    values_in_file: bool,
    in_use: Mutex<InUse>,
    /// The user's own Codex home and Claude Code folder, whose config and history every account's folder shares.
    codex: Mutex<PathBuf>,
    claude: Mutex<PathBuf>,
    /// Each account's finished turns, by the hour (Unix hours) they ended in: its activity, as a contribution graph
    /// shows it. Kept in activity.json, a little over a year of it.
    activity: Mutex<Activity>,
    /// Wakes the accounts' usage reads (server/signins.rs `follow_usage`) to read now: the Accounts page opened, a
    /// limit heard in a task.
    pub read_now: tokio::sync::Notify,
    /// Held while the logins held here let go (`let_go_of_all`).
    letting_go: Mutex<()>,
    /// Accounts a task found signed out (its CLI couldn't renew the sign-in): not chosen until a read of their usage
    /// gives their plan's figures, which only a signed-in account has.
    // ponytail: in memory; after a restart a task finds it signed out again, once, and moves on.
    signed_out: Mutex<std::collections::HashSet<String>>,
    /// Sign-ins that failed, by id: their CLI and why, in zerod's words, and when. Kept ten minutes, for the client
    /// that started one to say why it went.
    failed: Mutex<std::collections::HashMap<String, (Provider, String, i64)>>,
    /// Pending sign-ins that became an account signed in again (`signed_in_again`), by their id: that account's, and
    /// when. Kept ten minutes, for the client that started one to see where it went.
    replaced: Mutex<std::collections::HashMap<String, (String, i64)>>,
    /// The sign-ins each linked Mac has, by its device key, as its last `peerSignIns` said: where an account is.
    elsewhere: Mutex<std::collections::HashMap<String, std::collections::BTreeSet<String>>>,
    /// The linked Mac each sign-in was last taken from, by id: never new to that Mac (`shares_for`), whatever an older
    /// answer of its said it had (two links each carry its word, and one can be behind the other).
    taken_from: Mutex<std::collections::HashMap<String, String>>,
    /// The MCP servers' sign-ins each linked Mac last gave (`take_mcp`), by its device key: what its folders' copies
    /// are, so one it stops giving goes.
    mcp_given: Mutex<std::collections::HashMap<String, serde_json::Map<String, serde_json::Value>>>,
    /// Counts each time a copy's token ran out here: every link to a linked Mac asks it for its sign-ins then
    /// (tunnel.rs), so a holder's new token comes at once.
    wanted: Arc<tokio::sync::watch::Sender<u64>>,
    /// Writes Claude Code's item of an account folder (service, account, value): a lease taken or lost here.
    claude_write: Mutex<Option<Store>>,
    /// This machine's signing key (base64), as the lease names its holder (lease.rs `run`).
    me: Mutex<Option<String>>,
    live: Mutex<Live>,
    /// Wakes the lease's round now: a task's 401 asks for a take (`want_take`).
    pub take_now: tokio::sync::Notify,
    /// A login's folder lost its refresh token: its CLIs are to start again (lease.rs `run`).
    pub lost_now: tokio::sync::Notify,
}

/// How long before a Codex access token ends its holder renews it (Codex itself renews at eight of its ten days) (ms).
const CODEX_ENDING: i64 = 2 * 86_400_000;

/// A Codex account's homes for Auto and Unrestricted tasks, in its folder (`codex_home`).
pub const CODEX_AUTO: &str = "a";
pub const CODEX_UNRESTRICTED: &str = "u";
/// Full access tasks' Codex homes, by account, beside the accounts' folders (outside every profiled task's reach).
const CODEX_FULL: &str = "codex-full";

/// What Codex loads from its home and runs: shared from the user's own, and written by no task (seatbelt.rs).
/// ponytail: by name; a newer Codex that loads another file from its home runs that one from the account's own folder.
pub const CODEX_LOADS: [&str; 9] =
    ["config.toml", "hooks.json", "AGENTS.md", "AGENTS.override.md", "rules", "skills", "plugins", "prompts", "managed_config.toml"];

/// The file of Codex thread `thread` in `folder` (its `sessions`, by date) or below: a plain file, through no link.
pub fn rollout(folder: &Path, thread: &str) -> Option<PathBuf> {
    let suffix = format!("-{thread}.jsonl");
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if let Some(found) = rollout(&entry.path(), thread) {
                return Some(found);
            }
        } else if kind.is_file() && entry.file_name().to_string_lossy().ends_with(&suffix) {
            return Some(entry.path());
        }
    }
    None
}

/// `file` copied to `into`/`rest` through no link: read only if it's a plain file, each folder on the way made or
/// found as a folder, the copy written to a file of its own and moved into place (so a link there is replaced, not
/// written through).
fn copy_plain(file: &Path, into: &Path, rest: &Path) -> std::io::Result<()> {
    let mut source = crate::sys::no_follow(std::fs::File::options().read(true)).open(file)?;
    if !source.metadata()?.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    let mut folder = into.to_path_buf();
    let parts: Vec<_> = rest.components().collect();
    let (name, folders) = parts.split_last().ok_or_else(|| std::io::Error::other("no name"))?;
    for part in folders {
        folder.push(part);
        match std::fs::symlink_metadata(&folder) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(std::io::Error::other("a link on the way")),
            Err(_) => std::fs::create_dir(&folder)?,
        }
    }
    static COPIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = COPIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let copy = folder.join(format!(".zero-carry-{}-{n}", std::process::id()));
    let _ = std::fs::remove_file(&copy);
    let mut written = crate::sys::no_follow(std::fs::File::options().write(true).create_new(true)).open(&copy)?;
    std::io::copy(&mut source, &mut written)?;
    std::fs::rename(&copy, folder.join(name))
}

/// An account's turns by hour, by its id.
pub type Activity = std::collections::BTreeMap<String, std::collections::BTreeMap<i64, u32>>;

/// Whether `name` is a provider's key variable, as OpenCode reads one: it is set in the agent's process, so never a
/// name that changes what the process runs or where it sends (the loader's, a proxy; NODE_OPTIONS, a base URL, PATH,
/// HOME and SHELL end in none of the three). Typed in a browser, through the relay too.
fn key_variable(name: &str) -> Result<(), String> {
    let plain = name.starts_with(|c: char| c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    let key = ["_API_KEY", "_TOKEN", "_KEY"].iter().any(|end| name.ends_with(end));
    let loader = name.starts_with("DYLD_") || name.starts_with("LD_") || name.contains("PROXY");
    if plain && key && !loader {
        return Ok(());
    }
    Err(format!("{name:?} isn't a provider's key variable: one like OPENCODE_API_KEY, ending _API_KEY, _TOKEN or _KEY"))
}

impl SignIns {
    pub fn open(home: &Path) -> SignIns {
        let file = home.join("signins.json");
        // A file there that doesn't read (another build's shape, damage) is never saved over (`persist`): sign-ins are
        // none until it's fixed, rather than gone for good.
        let read = std::fs::read(&file).ok().map(|data| serde_json::from_slice::<Kept>(&data));
        let unreadable = matches!(read, Some(Err(_)));
        let kept = read.and_then(Result::ok).unwrap_or_default();
        let user = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        // An isolated build started from an agent's shell has that agent's account folder in Zero's: never shared with
        // its own accounts, whose CLIs would write through the links into it.
        let shared = |variable: &str| {
            std::env::var_os(variable).map(PathBuf::from).filter(|dir| !(crate::own::isolated() && crate::own::in_a_zero_folder(dir)))
        };
        let codex = shared("CODEX_HOME").unwrap_or_else(|| user.join(".codex"));
        let claude = shared("CLAUDE_CONFIG_DIR").unwrap_or_else(|| user.join(".claude"));
        let activity = std::fs::read(home.join(ACTIVITY)).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        let values_in_file = crate::own::isolated() || !cfg!(target_os = "macos");
        let (secrets, store): (Secrets, Option<Store>) = if values_in_file {
            let (read, write) = values_in(home.join(VALUES));
            (read, Some(write))
        } else {
            (Arc::new(crate::mcp_servers::keychain), None)
        };
        SignIns {
            file,
            home: home.into(),
            kept: Mutex::new(kept),
            secrets: Mutex::new(secrets),
            unreadable,
            claude_items: Mutex::new(Arc::new(crate::vault::claude_item)),
            items: Arc::default(),
            store: Mutex::new(store),
            values_in_file,
            in_use: Mutex::new(Arc::new(folder_in_use)),
            codex: Mutex::new(codex),
            claude: Mutex::new(claude),
            activity: Mutex::new(activity),
            read_now: tokio::sync::Notify::new(),
            letting_go: Mutex::default(),
            signed_out: Mutex::default(),
            failed: Mutex::default(),
            replaced: Mutex::default(),
            elsewhere: Mutex::default(),
            taken_from: Mutex::default(),
            mcp_given: Mutex::default(),
            wanted: Arc::new(tokio::sync::watch::channel(0).0),
            claude_write: Mutex::new(Some(Arc::new(crate::vault::write_claude_item))),
            me: Mutex::default(),
            live: Mutex::default(),
            take_now: tokio::sync::Notify::new(),
            lost_now: tokio::sync::Notify::new(),
        }
    }

    /// Sign-in `id`, of `cli`, failed: `reason` is zerod's own words, a CLI's screen never.
    pub fn failed(&self, id: &str, cli: Provider, reason: &str) {
        let mut failed = self.failed.lock().unwrap();
        failed.retain(|_, (_, _, at)| crate::now() - *at < 600);
        failed.insert(id.into(), (cli, reason.into(), crate::now()));
    }

    /// A Codex account signed in again: the login a pending sign-in (`pending`) just made, in its own folder, goes
    /// into the account's home (`account`), which keeps its id and all that hangs on it (its tasks, its history, its
    /// threads there); its name is `label` if one was given, its plan `plan` (none: read afresh by whoever names
    /// accounts), and it is signed in again. The pending one is gone, and `replaced` says where it went.
    pub fn signed_in_again(&self, pending: &str, account: &str, label: Option<String>, plan: Option<String>) -> Result<SignIn, String> {
        let cli = self.get(account).ok_or_else(|| format!("No sign-in {account}"))?.cli;
        if cli == Provider::Claude {
            // Claude Code's /login ran in the pending sign-in's own folder: taken into the account's only if it's the
            // same account, else the old login stays as it was.
            if let (Some(new), Some(old)) = (self.folder_email(pending), self.folder_email(account))
                && !new.eq_ignore_ascii_case(&old)
            {
                return Err(format!("This signed in as {new}, not {old}: add it as a new account instead"));
            }
            let login = self.folder_now(pending).filter(|l| refresh_of(cli, l).is_some()).ok_or("Claude Code left no sign-in")?;
            self.set_claude_login(account, &login)?;
            // The pending folder's own item goes with it (`delete` removes it only where Zero keeps a store).
            if cfg!(target_os = "macos")
                && let Some(write) = self.claude_write.lock().unwrap().clone()
            {
                let _ = write(&claude_keychain(Some(&self.home.join("claude-homes").join(pending))), &claude_user(), None);
            }
        } else {
            let (new, old) = (self.folder(Provider::Codex, pending)?, self.folder(Provider::Codex, account)?);
            let login = std::fs::read(new.join("auth.json")).map_err(|e| format!("Codex left no sign-in: {e}"))?;
            // Written beside it and moved over it: the homes of the account's other modes link to this path, and a task's
            // Codex reading it sees the old login or the new, never half of one.
            // ponytail: not under Codex's own auth lock; a refresh at that very moment could write the old login back.
            let beside = old.join("auth.json.new");
            write_private(&beside, &login)?;
            std::fs::rename(&beside, old.join("auth.json")).map_err(|e| e.to_string())?;
        }
        let saved = {
            let mut kept = self.kept.lock().unwrap();
            let signin = kept.signins.iter_mut().find(|s| s.id == account).ok_or_else(|| format!("No sign-in {account}"))?;
            signin.label = label.unwrap_or_else(|| signin.label.clone());
            signin.plan = plan;
            let saved = signin.clone();
            self.persist(&kept)?;
            saved
        };
        // The new login is the next generation at once (an older word of its end is of the old one), taken under the
        // lease as soon as the witness gives it, and given to the linked machines now.
        if self.harvest(account) {
            self.live.lock().unwrap().again.insert(account.into());
            self.take_now.notify_one();
        }
        self.wanted.send_modify(|count| *count += 1);
        self.signed_in_anew(account);
        self.delete(pending)?;
        let mut replaced = self.replaced.lock().unwrap();
        replaced.retain(|_, (_, at)| crate::now() - *at < 600);
        replaced.insert(pending.into(), (account.into(), crate::now()));
        Ok(saved)
    }

    /// The pending sign-ins that became an account signed in again in the last ten minutes: {pending id: its account}.
    pub fn replaced(&self) -> serde_json::Map<String, serde_json::Value> {
        let replaced = self.replaced.lock().unwrap();
        let recent = replaced.iter().filter(|(_, (_, at))| crate::now() - at < 600);
        recent.map(|(id, (account, _))| (id.clone(), account.clone().into())).collect()
    }

    /// The sign-ins that failed in the last ten minutes, by id: {cli, reason, at}.
    pub fn failures(&self) -> serde_json::Map<String, serde_json::Value> {
        let failed = self.failed.lock().unwrap();
        failed
            .iter()
            .filter(|(_, (_, _, at))| crate::now() - at < 600)
            .map(|(id, (cli, reason, at))| (id.clone(), serde_json::json!({"cli": cli, "reason": reason, "at": at})))
            .collect()
    }

    /// A turn the account's task finished at `at` (Unix seconds), counted in its hour; what's over a year old let go.
    /// Kept whatever becomes of the account: `id` is a sign-in's, or a CLI's name for a turn run as its own sign-in.
    pub fn record_turn(&self, id: &str, at: i64) {
        let mut activity = self.activity.lock().unwrap();
        let hours = activity.entry(id.into()).or_default();
        *hours.entry(at / 3600).or_default() += 1;
        let oldest = at / 3600 - 400 * 24;
        hours.retain(|hour, _| *hour >= oldest);
        self.keep_activity(&activity);
        drop(activity);
        let mut kept = self.kept.lock().unwrap();
        if kept.last_turn.get(id).is_none_or(|last| *last < at) {
            kept.last_turn.insert(id.into(), at);
            let _ = self.persist(&kept);
        }
    }

    /// When a turn last ended on each account, by id (Unix seconds); for one with no turn since that was kept, the start
    /// of the hour its activity last counted one in.
    pub fn last_turns(&self) -> std::collections::BTreeMap<String, i64> {
        let mut last: std::collections::BTreeMap<String, i64> = self
            .activity
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(id, hours)| hours.keys().max().map(|hour| (id.clone(), hour * 3600)))
            .collect();
        last.extend(self.kept.lock().unwrap().last_turn.clone());
        last
    }

    fn keep_activity(&self, activity: &Activity) {
        if let Ok(data) = serde_json::to_vec(activity) {
            let _ = std::fs::write(self.home.join(ACTIVITY), data);
        }
    }

    /// The turns tasks finished before Zero counted them, counted once from their transcripts in `folders` (sessions,
    /// archive: each line with when zerod heard it, in milliseconds), by the hour each ended, under the task's CLI's
    /// name (which account each ran as wasn't kept). Only those before the first turn counted, so none counts twice.
    pub fn count_earlier_turns(&self, folders: &[PathBuf]) {
        use std::io::BufRead;
        if self.kept.lock().unwrap().earlier_counted {
            return;
        }
        let first = self.activity.lock().unwrap().values().filter_map(|hours| hours.keys().next().copied()).min();
        let before = first.map_or(i64::MAX, |hour| hour * 3_600_000);
        let mut found = Activity::new();
        for task in folders.iter().flat_map(|f| std::fs::read_dir(f).into_iter().flatten().flatten()) {
            let meta = std::fs::read(task.path().join("meta.json")).ok();
            let Some(cli) = meta
                .and_then(|m| serde_json::from_slice::<serde_json::Value>(&m).ok())
                .and_then(|m| m["provider"].as_str().map(String::from))
            else {
                continue;
            };
            let Ok(file) = std::fs::File::open(task.path().join("transcript.jsonl")) else { continue };
            for line in std::io::BufReader::new(file).split(b'\n').map_while(Result::ok) {
                // Most lines aren't a turn's end: only those that may be are read as JSON.
                if ![&b"\"result\""[..], b"turn/completed"].iter().any(|word| line.windows(word.len()).any(|w| w == *word)) {
                    continue;
                }
                let Ok(heard) = serde_json::from_slice::<serde_json::Value>(&line) else { continue };
                let Some(at) = heard["at"].as_i64().filter(|at| *at < before) else { continue };
                if finished(&heard["in"]) {
                    *found.entry(cli.clone()).or_default().entry(at / 3_600_000).or_default() += 1;
                }
            }
        }
        {
            let mut activity = self.activity.lock().unwrap();
            for (id, hours) in found {
                for (hour, turns) in hours {
                    *activity.entry(id.clone()).or_default().entry(hour).or_default() += turns;
                }
            }
            self.keep_activity(&activity);
        }
        let mut kept = self.kept.lock().unwrap();
        kept.earlier_counted = true;
        let _ = self.persist(&kept);
    }

    pub fn activity(&self) -> Activity {
        self.activity.lock().unwrap().clone()
    }

    /// Every sign-in activity may be counted under, by id: those kept, and those removed since.
    pub fn named(&self) -> std::collections::BTreeMap<String, SignIn> {
        let kept = self.kept.lock().unwrap();
        kept.former.clone().into_iter().chain(kept.signins.iter().map(|s| (s.id.clone(), s.clone()))).collect()
    }

    /// Each Claude account with a folder of its own named by the account Claude Code keeps there (`.claude.json`'s
    /// oauthAccount: its email and plan, nothing else read): the email unless the user gave it a name. True when one
    /// changed.
    pub fn name_claude_folders(&self) -> bool {
        let mut kept = self.kept.lock().unwrap();
        let mut changed = false;
        for signin in kept.signins.iter_mut().filter(|s| s.kind == Kind::ClaudeHome && !s.pending) {
            let file = self.home.join("claude-homes").join(&signin.id).join(".claude.json");
            let Some(account) = std::fs::read(file).ok().and_then(|d| serde_json::from_slice::<serde_json::Value>(&d).ok()) else {
                continue;
            };
            let account = &account["oauthAccount"];
            // ponytail: a name with an @ is taken for an email Zero gave it; a user's own with one is renamed.
            if let Some(email) = account["emailAddress"].as_str()
                && (signin.label == "Claude" || signin.label.contains('@'))
                && signin.label != email
            {
                signin.label = email.into();
                changed = true;
            }
            let plan = account["planDisplayName"]
                .as_str()
                .map(String::from)
                .or_else(|| account["organizationType"].as_str().map(|t| t.trim_start_matches("claude_").into()));
            if plan.is_some() && signin.plan != plan {
                signin.plan = plan;
                changed = true;
            }
        }
        if changed {
            let _ = self.persist(&kept);
        }
        changed
    }

    pub fn set_secrets(&self, secrets: Secrets) {
        let read = secrets.clone();
        *self.claude_items.lock().unwrap() = Arc::new(move |service, account| Ok(read(service, account)));
        *self.secrets.lock().unwrap() = secrets
    }
    /// What reads Claude Code's items of Zero's own folders (`claude_items`); `set_secrets` sets it too.
    pub fn set_claude_items(&self, read: ItemReader) {
        *self.claude_items.lock().unwrap() = read
    }
    pub fn set_store(&self, store: Store) {
        *self.claude_write.lock().unwrap() = Some(store.clone());
        *self.store.lock().unwrap() = Some(store)
    }
    /// This machine's signing key (base64), as a lease names its holder.
    pub fn set_me(&self, me: &str) {
        *self.me.lock().unwrap() = Some(me.into())
    }
    /// Whether values are kept in VALUES (no Keychain): then no other store is to be set.
    pub fn values_in_file(&self) -> bool {
        self.values_in_file
    }

    /// Keeps a sign-in's value (a token, a key) where `environment` reads it; none removes it.
    pub fn keep_value(&self, id: &str, value: Option<&str>) -> Result<(), String> {
        let store = self.store.lock().unwrap().clone().ok_or("This zerod keeps no sign-in's value")?;
        store(KEYCHAIN, id, value)
    }
    pub fn set_in_use(&self, in_use: InUse) {
        *self.in_use.lock().unwrap() = in_use
    }
    pub fn set_codex_dir(&self, dir: PathBuf) {
        *self.codex.lock().unwrap() = dir
    }
    pub fn set_claude_dir(&self, dir: PathBuf) {
        *self.claude.lock().unwrap() = dir
    }

    /// The user's own Claude Code state file (its MCP servers among it), beside their ~/.claude as `folder` reads it.
    pub fn claude_json(&self) -> PathBuf {
        self.claude.lock().unwrap().parent().map(|p| p.join(".claude.json")).unwrap_or_default()
    }

    pub fn list(&self) -> Vec<SignIn> {
        self.kept.lock().unwrap().signins.clone()
    }
    pub fn get(&self, id: &str) -> Option<SignIn> {
        self.kept.lock().unwrap().signins.iter().find(|s| s.id == id).cloned()
    }

    /// A CLI's default: the one chosen, else the first of its kept.
    pub fn default_for(&self, cli: Provider) -> Option<SignIn> {
        let kept = self.kept.lock().unwrap();
        let chosen = kept.defaults.get(&name(cli)).and_then(|id| kept.signins.iter().find(|s| &s.id == id && s.cli == cli));
        chosen.filter(|s| !s.pending).or_else(|| kept.signins.iter().find(|s| s.cli == cli && !s.pending)).cloned()
    }

    /// Kept (a new one given an id), the same id replacing what it was.
    pub fn save(&self, mut signin: SignIn) -> Result<SignIn, String> {
        if !signin.id.is_empty() {
            own_id(&signin.id)?
        }
        signin.label = signin.label.trim().to_string();
        if signin.label.is_empty() {
            return Err("A sign-in needs a name".into());
        }
        if let (Provider::Opencode, Some(variable)) = (signin.cli, &signin.variable) {
            key_variable(variable)?
        }
        let mut kept = self.kept.lock().unwrap();
        if signin.id.is_empty() {
            signin.id = crate::ask::new_id()
        }
        match kept.signins.iter_mut().find(|s| s.id == signin.id) {
            Some(old) => {
                // The user's word on carrying tasks on to it is `set_at_limit`'s: a save that says none keeps it.
                signin.at_limit = signin.at_limit.or(old.at_limit);
                // A Claude account's folder of its own given up for a token (the user's own folder from now on): gone.
                if old.kind == Kind::ClaudeHome && signin.kind != Kind::ClaudeHome {
                    let _ = std::fs::remove_dir_all(self.home.join("claude-homes").join(&signin.id));
                }
                *old = signin.clone()
            }
            None => kept.signins.push(signin.clone()),
        }
        kept.changed.insert(signin.id.clone(), crate::now_ms());
        self.persist(&kept)?;
        Ok(signin)
    }

    /// An account renamed: its name alone, taken as a device's (no hidden characters, 64 at most); one still signing
    /// in isn't there yet.
    pub fn rename(&self, id: &str, label: &str) -> Result<SignIn, String> {
        let label = crate::devices::plain_name(label).ok_or("A name, please")?;
        let mut kept = self.kept.lock().unwrap();
        let signin = kept.signins.iter_mut().find(|s| s.id == id && !s.pending).ok_or("No such account")?;
        signin.label = label;
        let renamed = signin.clone();
        kept.changed.insert(id.into(), crate::now_ms());
        self.persist(&kept)?;
        Ok(renamed)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        self.delete_but(id, None)
    }

    /// The same, leaving the folder `left` (a Claude account's, until Claude Code has signed out of it).
    pub fn delete_but(&self, id: &str, left: Option<&Path>) -> Result<(), String> {
        own_id(id)?;
        let mut kept = self.kept.lock().unwrap();
        let Some(at) = kept.signins.iter().position(|s| s.id == id) else { return Err(format!("No sign-in {id}")) };
        let removed = kept.signins.remove(at);
        kept.former.insert(removed.id.clone(), removed.clone());
        kept.defaults.retain(|_, chosen| chosen != id);
        kept.copies.remove(id);
        kept.leases.remove(id);
        kept.keychained.remove(id);
        // A value in the file goes with its sign-in (Zero.app removes the Keychain's), and a rotating login's whole one.
        if let Some(store) = self.store.lock().unwrap().clone() {
            if self.values_in_file {
                let _ = store(KEYCHAIN, id, None);
            }
            let _ = store(KEYCHAIN, &whole_account(id), None);
        }
        {
            let mut live = self.live.lock().unwrap();
            live.holding.remove(id);
            live.kept.remove(id);
            live.notes.remove(id);
            live.lost.remove(id);
        }
        // What was read of its item goes with it.
        let service = claude_keychain(Some(&self.home.join("claude-homes").join(id)));
        self.items.lock().unwrap().read.remove(&service);
        // Claude Code's item for its folder (its account's sign-in and MCP servers') goes with the folder.
        if removed.kind == Kind::ClaudeHome
            && let Some(store) = self.store.lock().unwrap().clone()
        {
            let _ = store(&claude_keychain(Some(&self.home.join("claude-homes").join(id))), &claude_user(), None);
        }
        for folder in ["codex-homes", "claude-homes", CODEX_FULL].map(|folder| self.home.join(folder).join(id)) {
            if left != Some(folder.as_path()) {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
        self.persist(&kept)
    }

    /// What this machine gives a linked Mac of its sign-ins (tunnel.rs `peerSignIns`, over their link alone): each one
    /// that's a value alone (`shared_kind`) with its value and when it last changed, the ids of those removed here, and
    /// the ids of every sign-in it has.
    pub fn shared(&self) -> serde_json::Value {
        let (signins, changed, removed) = {
            let kept = self.kept.lock().unwrap();
            (kept.signins.clone(), kept.changed.clone(), kept.former.keys().cloned().collect::<Vec<_>>())
        };
        let read = self.secrets.lock().unwrap().clone();
        let values: Vec<serde_json::Value> = signins
            .iter()
            .filter(|s| shared_kind(s))
            .filter_map(|s| {
                read(KEYCHAIN, &s.id).map(|value| serde_json::json!({"signin": s, "value": value, "changed": changed.get(&s.id)}))
            })
            .collect();
        let has: Vec<&str> = signins.iter().filter(|s| !s.pending).map(|s| s.id.as_str()).collect();
        // Rotating logins under a lease (lease.rs): whole, with their generation and lease, from every machine that has
        // one, so a new holder's tokens reach the rest. An older zerod reads the same fields and strips the refresh token.
        let leased: Vec<serde_json::Value> = signins
            .iter()
            .filter(|s| rotating(s))
            .filter_map(|s| {
                let (login, have, _) = self.whole(&s.id)?;
                // Held here and running out: its CLI is asked for its usage now, which renews it before the others'
                // tokens end and they ask the witness for it.
                let soon = if s.cli == Provider::Codex { CODEX_ENDING } else { crate::lease::ENDING };
                // Not one its CLI refused to renew: read again at its own pace, not at every exchange.
                let refused = self.renewal_is_refused(&s.id);
                if self.holds(&s.id) && !refused && ends_of(s.cli, &login).is_some_and(|at| at < crate::now_ms() + soon) {
                    self.read_now.notify_one()
                }
                let lease = self.lease(&s.id).unwrap_or_default();
                let field = if s.cli == Provider::Codex { "codex" } else { "login" };
                let mut entry = serde_json::json!({"signin": s, "generation": have, "lease": lease, "changed": changed.get(&s.id)});
                // The holder's word alone, either way: a copy says nothing of it (it would undo the holder's).
                if self.holds(&s.id) {
                    entry["refused"] = refused.into();
                }
                // Its end, from any machine that knows it: the holder lets go of an ended login.
                if login_ended(&login) || self.kept.lock().unwrap().ended.get(&s.id).is_some_and(|at| *at >= have) {
                    entry["ended"] = true.into();
                }
                entry[field] = login;
                Some(entry)
            })
            .collect();
        let leased_ids: Vec<String> = leased.iter().filter_map(|l| l["signin"]["id"].as_str().map(String::from)).collect();
        let under_lease = |s: &SignIn| leased_ids.contains(&s.id);
        // The Claude logins held here (a refresh token in their folder) with no lease yet: their access alone.
        let logins: Vec<serde_json::Value> = signins
            .iter()
            .filter(|s| !under_lease(s))
            .filter(|s| s.cli == Provider::Claude && s.kind == Kind::ClaudeHome && !s.pending && !self.is_copy(&s.id))
            .filter_map(|s| {
                let login = self.claude_login(&s.id).filter(|l| l["refreshToken"].is_string())?;
                // Running out: its Claude Code is asked for its usage now, which renews it, and the new one goes next.
                if login["expiresAt"].as_i64().is_some_and(|at| at < crate::now_ms() + 10 * 60_000) {
                    self.read_now.notify_one()
                }
                Some(serde_json::json!({"signin": s, "login": access_alone(&login), "changed": changed.get(&s.id)}))
            })
            .chain(
                signins
                    .iter()
                    .filter(|s| !under_lease(s) && s.cli == Provider::Codex && s.kind == Kind::CodexHome && !s.pending)
                    .filter_map(|s| {
                        // A ChatGPT login held here (its refresh token in its home): its tokens but that one.
                        let mut login =
                            self.codex_login(&s.id).filter(|l| l["tokens"]["refresh_token"].as_str().is_some_and(|t| !t.is_empty()))?;
                        // Within two days of its end (Codex renews at eight of its ten): its CLI is asked for its usage now,
                        // which renews it, and the new one goes next. Zero calls no provider: the CLI does.
                        if jwt_expiry(login["tokens"]["access_token"].as_str().unwrap_or_default())
                            .is_some_and(|at| at < crate::now() + 2 * 86_400)
                        {
                            self.read_now.notify_one()
                        }
                        login["tokens"]["refresh_token"] = "".into();
                        Some(serde_json::json!({"signin": s, "codex": login, "changed": changed.get(&s.id)}))
                    }),
            )
            .chain(leased)
            .collect();
        serde_json::json!({"signins": values, "logins": logins, "removed": removed, "has": has, "mcp": self.mcp_to_give(&signins)})
    }

    /// The MCP servers' sign-ins Claude Code keeps in the folders held here (`mcpOAuth`, read as their logins are),
    /// for the linked Macs: one Claude Code refreshes as its access token and expiry alone (its refresh token never
    /// leaves: one use spends it), one with no refresh token whole. One with an expiry and nothing to renew it is a
    /// copy itself, not given on. Each server's latest, by expiry.
    fn mcp_to_give(&self, signins: &[SignIn]) -> serde_json::Map<String, serde_json::Value> {
        let held = signins.iter().filter(|s| s.cli == Provider::Claude && s.kind == Kind::ClaudeHome && !s.pending && !self.is_copy(&s.id));
        let mut given = serde_json::Map::new();
        for signin in held {
            let Some(item) = self.claude_item_of(&signin.id) else { continue };
            for (name, entry) in item["mcpOAuth"].as_object().into_iter().flatten() {
                let refreshed = entry["refreshToken"].as_str().is_some_and(|t| !t.is_empty());
                if !entry["accessToken"].is_string() || (!refreshed && !entry["expiresAt"].is_null()) {
                    continue;
                }
                let mut entry = entry.clone();
                if let Some(fields) = entry.as_object_mut() {
                    fields.remove("refreshToken");
                    fields.remove("clientSecret");
                }
                if later(&entry, given.get(name)) {
                    given.insert(name.clone(), entry);
                }
            }
        }
        given
    }

    /// The MCP servers' sign-ins the linked Mac `from` gave (`mcp_to_give`), written into each Claude folder here whose
    /// sign-ins Claude Code reads from its `.credentials.json` (`mcp_targets`): one the folder lacks or has older, never
    /// over one the folder's Claude Code signed in to itself (a refresh token in it), and one `from` stopped giving
    /// taken out where it is still the copy. An older zerod gives none (no `mcp`): nothing changes. Whether any did.
    fn take_mcp(&self, from: &str, given: &serde_json::Value) -> bool {
        let Some(given) = given.as_object() else { return false };
        // Never a refresh token, whoever sends one: a copy holding one would pass for the folder's own (`give_mcp`).
        let mut given = given.clone();
        for entry in given.values_mut().filter_map(|e| e.as_object_mut()) {
            entry.remove("refreshToken");
            entry.remove("clientSecret");
        }
        let given = &given;
        let before = self.mcp_given.lock().unwrap().insert(from.into(), given.clone()).unwrap_or_default();
        let gone: Vec<(&String, &serde_json::Value)> = before.iter().filter(|(name, _)| !given.contains_key(*name)).collect();
        if *given == before {
            return false;
        }
        let mut changed = false;
        for folder in self.mcp_targets() {
            changed |= give_mcp(&folder, given, &gone);
        }
        changed
    }

    /// Whether a linked Mac gave a sign-in its Claude Code holds for the MCP server `server` (`take_mcp`) that hasn't
    /// run out.
    pub fn mcp_from_linked(&self, server: &str) -> bool {
        let given = self.mcp_given.lock().unwrap();
        let live = |entry: &serde_json::Value| entry["expiresAt"].as_i64().is_none_or(|at| at > crate::now_ms());
        given.values().flatten().any(|(name, entry)| name.split('|').next() == Some(server) && live(entry))
    }

    /// The Claude folders whose sign-ins Claude Code reads from `.credentials.json`, and none it's running in now (it
    /// writes that file itself; a folder in use gets them at its next start, `task_environment`): every folder off a
    /// Mac, and a copied login's folder on a Mac whose Zero keeps no Keychain item. Never a Keychain item.
    fn mcp_targets(&self) -> Vec<PathBuf> {
        let in_use = self.in_use.lock().unwrap().clone();
        self.mcp_folders().into_iter().filter(|folder| !in_use(folder)).collect()
    }

    fn mcp_folders(&self) -> Vec<PathBuf> {
        let folders = self.list().into_iter().filter(|s| s.cli == Provider::Claude && s.kind == Kind::ClaudeHome && !s.pending);
        folders
            .filter(|s| !cfg!(target_os = "macos") || (self.values_in_file && self.is_copy(&s.id)))
            .map(|s| self.home.join("claude-homes").join(&s.id))
            .collect()
    }

    /// A Claude login's own part of its folder's item (`claudeAiOauth`: tokens, expiry, scopes, plan), as Claude Code
    /// keeps it: its Keychain item on a Mac (`claude_items`), the folder's `.credentials.json` elsewhere and for a copy
    /// in a Mac build without the Keychain.
    pub fn claude_login(&self, id: &str) -> Option<serde_json::Value> {
        Some(self.claude_item_of(id)?["claudeAiOauth"].clone()).filter(usable)
    }

    /// A Claude folder's whole item, as `claude_login` reads it: its login and its MCP servers' sign-ins (`mcpOAuth`).
    fn claude_item_of(&self, id: &str) -> Option<serde_json::Value> {
        own_id(id).ok()?;
        let folder = self.home.join("claude-homes").join(id);
        // On a Mac a held login is Claude Code's Keychain item alone: a file in the folder (a task on the account writes
        // there) is never given on as its login. The file is Zero's own only for a copy in a build without the Keychain.
        let item: serde_json::Value = if !self.claude_in_keychain(id) {
            serde_json::from_slice(&std::fs::read(folder.join(".credentials.json")).ok()?).ok()?
        } else if !self.values_in_file && self.is_copy(id) {
            // A copy's item is one Zero wrote (`set_claude_login`): what it wrote, never read back from the Keychain,
            // whose read on its own thread could land after a newer write and put the older value back.
            let service = claude_keychain(Some(&folder));
            let written = self.items.lock().unwrap().read.get(&service).and_then(|(value, _, _)| value.clone());
            serde_json::from_str(&written?).ok()?
        } else {
            // Its own folder's item, by the name Claude Code gives it: never another.
            serde_json::from_str(&self.keychain_item(&claude_keychain(Some(&folder)))?).ok()?
        };
        Some(item)
    }

    /// Claude Code's item of `folder` read now (`claude_items`). A miss (or a read refused) is kept a minute: an item
    /// Claude Code never made on this Mac isn't looked for at each gift (seen 2027-01-02: several times a second). Only
    /// Claude Code started there makes one, and its start (`environment`) has it looked for again (2026-12-25).
    fn read_item(&self, folder: &Path) -> Option<String> {
        let (now, service) = (crate::now(), claude_keychain(Some(folder)));
        let service = service.as_str();
        if self.items.lock().unwrap().missing.get(service).is_some_and(|at| now - at < 60) {
            return None;
        }
        let reader = self.claude_items.lock().unwrap().clone();
        let read = reader(service, &claude_user()).ok().flatten();
        let mut items = self.items.lock().unwrap();
        match &read {
            Some(_) => items.missing.remove(service),
            None => items.missing.insert(service.into(), now),
        };
        read
    }

    /// Whether Claude Code keeps `id`'s login in its folder's Keychain item here: on a Mac, but for a copy in a build
    /// without the Keychain, which Claude Code reads from its file until its folder has an item (`found_claude_item`).
    fn claude_in_keychain(&self, id: &str) -> bool {
        cfg!(target_os = "macos") && !(self.values_in_file && self.is_copy(id) && !self.kept.lock().unwrap().keychained.contains(id))
    }

    /// A copy's folder, in a build without the Keychain, that has a Claude Code item: a lease taken here put it there, or
    /// Claude Code made one itself (seen on a linked Mac, 2026-12-25), and from then on it reads that item alone, never
    /// the file. Kept as keychained, so the copy's login is read and written there.
    fn found_claude_item(&self, id: &str) {
        if !cfg!(target_os = "macos") || !self.values_in_file || !self.is_copy(id) || self.kept.lock().unwrap().keychained.contains(id) {
            return;
        }
        if self.read_item(&self.home.join("claude-homes").join(id)).is_none() {
            return;
        }
        let mut kept = self.kept.lock().unwrap();
        if kept.keychained.insert(id.into()) {
            let _ = self.persist(&kept);
        }
    }

    /// A Claude item from the Keychain (`claude_items`), as last read: never waited on. The Keychain's question can wait
    /// on the user for minutes, so the read is on a thread of its own, one at a time, and whoever asks gets the value
    /// read last (none the first time). Once a read brings a new value, the links give it at once (`wanted`). Read once,
    /// then again only when its CLI may have renewed it (`read_again`) or the user asks (`ask_keychain_again`): never on
    /// a timer, so a user who chose Allow (not Always) is asked only at those points. A Deny isn't asked again on its
    /// own; a Keychain that couldn't ask is tried again at the next need a minute on.
    fn keychain_item(&self, service: &str) -> Option<String> {
        let mut items = self.items.lock().unwrap();
        if items.refused.contains(service) {
            return None;
        }
        let known = items.read.get(service).cloned();
        let due = known.as_ref().is_none_or(|(_, current, tried)| !current && crate::now() - tried >= 60);
        if due && !items.reading {
            items.reading = true;
            let (reader, shared, told) = (self.claude_items.lock().unwrap().clone(), self.items.clone(), self.wanted.clone());
            let service = service.to_string();
            std::thread::spawn(move || {
                let answer = reader(&service, &claude_user());
                let mut items = shared.lock().unwrap();
                items.reading = false;
                let before = items.read.get(&service).and_then(|(value, _, _)| value.clone());
                match answer {
                    Ok(value) => {
                        let new = before != value;
                        items.read.insert(service, (value, true, crate::now()));
                        drop(items);
                        if new {
                            told.send_modify(|count| *count += 1)
                        }
                    }
                    Err(Unread::Denied) => {
                        items.read.remove(&service);
                        items.refused.insert(service);
                    }
                    Err(Unread::NotNow) => {
                        items.read.insert(service, (before, false, crate::now()));
                    }
                }
            });
        }
        known.and_then(|(value, _, _)| value)
    }

    /// Account `id`'s CLI may have renewed its login (Zero just ran its usage read): its item marked to be read again,
    /// if what was read of it ends within 15 minutes (Claude Code renews it in its last minutes), and the links told.
    /// Never read here: only a link's round reads it (`shared`), so a Mac linked to none is never asked, and a user who
    /// chose Allow (not Always) isn't asked at every usage read.
    pub fn read_again(&self, id: &str) {
        if self.get(id).is_none_or(|s| s.kind != Kind::ClaudeHome || s.pending) {
            return;
        }
        // Without a Keychain the login is a file, read as it is at each link round: the links are only told.
        if !cfg!(target_os = "macos") {
            self.wanted.send_modify(|count| *count += 1);
            return;
        }
        let service = claude_keychain(Some(&self.home.join("claude-homes").join(id)));
        let mut items = self.items.lock().unwrap();
        let Some((value, current, tried)) = items.read.get_mut(&service) else { return };
        let ends = value
            .as_deref()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok())
            .and_then(|v| v["claudeAiOauth"]["expiresAt"].as_i64());
        // Its CLI also renews its MCP servers' sign-ins in the same item, each on its own clock: the linked Macs'
        // copies follow.
        if ends.is_none_or(|at| at < crate::now_ms() + 15 * 60_000) || mcp_renewing(value.as_deref()) {
            (*current, *tried) = (false, 0);
            drop(items);
            self.wanted.send_modify(|count| *count += 1)
        }
    }

    /// Account `id` was signed in anew (a /login finished in its folder): its item read again at the next link round,
    /// whenever its token ends, and the links told.
    pub fn login_changed(&self, id: &str) {
        self.signed_in_anew(id);
        if self.get(id).is_none_or(|s| s.kind != Kind::ClaudeHome || s.pending) || self.is_copy(id) {
            return;
        }
        let service = claude_keychain(Some(&self.home.join("claude-homes").join(id)));
        if let Some((_, current, tried)) = self.items.lock().unwrap().read.get_mut(&service) {
            (*current, *tried) = (false, 0)
        }
        self.wanted.send_modify(|count| *count += 1)
    }

    /// The user asks Zero to read their Claude logins from the Keychain again (`readClaudeLogins`): what they refused is
    /// asked again, and every item read afresh. Once a minute at most.
    pub fn ask_keychain_again(&self) -> Result<(), String> {
        if !cfg!(target_os = "macos") {
            return Err("This machine has no Keychain: its Claude logins are files Zero reads as they are".into());
        }
        let mut items = self.items.lock().unwrap();
        if crate::now() - items.asked < 60 {
            return Err("Zero asked macOS a moment ago: answer its question, or ask again in a minute".into());
        }
        items.asked = crate::now();
        items.refused.clear();
        items.read.values_mut().for_each(|(_, current, tried)| (*current, *tried) = (false, 0));
        drop(items);
        self.wanted.send_modify(|count| *count += 1);
        Ok(())
    }

    /// The same written: the rest of the item (its MCP servers' sign-ins) as it was.
    pub fn set_claude_login(&self, id: &str, login: &serde_json::Value) -> Result<(), String> {
        own_id(id)?;
        let folder = self.folder(Provider::Claude, id)?;
        self.found_claude_item(id);
        // Claude Code on a Mac reads the file when its folder has no Keychain item (tried 2026-12-06): where a build
        // without the Keychain keeps a copy. A whole login (a lease taken here) goes in the item, where Claude Code
        // keeps what it refreshes, and the folder's login stays there from then on.
        let whole = refresh_of(Provider::Claude, login).is_some();
        if cfg!(target_os = "macos") && (self.claude_in_keychain(id) || whole) {
            let (service, user) = (claude_keychain(Some(&folder)), claude_user());
            // Read as each build reads the Keychain: the app's zerod its own way, the standalone through Claude Code's
            // item alone (`claude_items`).
            let before = match self.values_in_file {
                true => (self.claude_items.lock().unwrap().clone())(&service, &user).ok().flatten(),
                false => (self.secrets.lock().unwrap().clone())(&service, &user),
            };
            let mut item = before.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| serde_json::json!({}));
            item["claudeAiOauth"] = login.clone();
            let write = self.claude_write.lock().unwrap().clone().ok_or("This zerod writes no Claude Code item")?;
            let text = item.to_string();
            write(&service, &user, Some(&text))?;
            let mut items = self.items.lock().unwrap();
            items.missing.remove(&service);
            items.read.insert(service, (Some(text), true, crate::now()));
            drop(items);
            if self.values_in_file && self.is_copy(id) {
                let mut kept = self.kept.lock().unwrap();
                if kept.keychained.insert(id.into()) {
                    self.persist(&kept)?;
                }
            }
            Ok(())
        } else {
            let file = folder.join(".credentials.json");
            let mut item = std::fs::read(&file).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_else(|| serde_json::json!({}));
            item["claudeAiOauth"] = login.clone();
            write_private(&file, item.to_string().as_bytes())
        }
    }

    /// A Codex account's ChatGPT login, as Codex keeps it in its home (`auth.json`).
    pub fn codex_login(&self, id: &str) -> Option<serde_json::Value> {
        own_id(id).ok()?;
        let file = self.home.join("codex-homes").join(id).join(CODEX_AUTO).join("auth.json");
        let login: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        Some(login).filter(|l| l["tokens"]["access_token"].is_string())
    }

    /// The same written, beside and moved over it: a Codex reading it sees the old or the new, never half of one.
    pub fn set_codex_login(&self, id: &str, login: &serde_json::Value) -> Result<(), String> {
        own_id(id)?;
        let home = self.folder(Provider::Codex, id)?;
        let beside = home.join("auth.json.new");
        write_private(&beside, login.to_string().as_bytes())?;
        std::fs::rename(&beside, home.join("auth.json")).map_err(|e| e.to_string())
    }

    /// The access token a copy's CLI has now: what a renewal (daemon `renew_copy`) waits to see change.
    pub fn copy_token(&self, id: &str) -> Option<serde_json::Value> {
        match self.get(id)?.cli {
            Provider::Codex => self.codex_login(id).map(|l| l["tokens"]["access_token"].clone()),
            _ => self.claude_login(id).map(|l| l["accessToken"].clone()),
        }
    }

    /// Copies whose holder is no longer a linked Mac (none of `linked`, device keys): gone, and nothing kept of them,
    /// so the same Mac linked again under a new key gives them again (a removal would refuse them for good).
    pub fn drop_copies_not_of(&self, linked: &[String]) {
        let orphans: Vec<String> = {
            let kept = self.kept.lock().unwrap();
            kept.copies.iter().filter(|(_, holder)| !linked.contains(holder)).map(|(id, _)| id.clone()).collect()
        };
        for id in orphans {
            if self.delete(&id).is_ok() {
                let mut kept = self.kept.lock().unwrap();
                kept.former.remove(&id);
                kept.changed.remove(&id);
                let _ = self.persist(&kept);
            }
        }
    }

    /// Whether `id` is a copy of a login held on another machine.
    pub fn is_copy(&self, id: &str) -> bool {
        self.kept.lock().unwrap().copies.contains_key(id)
    }

    /// Whether the user is to be told now, once, why macOS may ask whether zerod may read a Claude login: a Mac build
    /// without the Keychain about to read the item of a Claude account it holds (`claude_items`). The item is Claude
    /// Code's, so macOS asks before zerod reads it the first time.
    pub fn keychain_note_due(&self) -> bool {
        if !cfg!(target_os = "macos") || !self.values_in_file {
            return false;
        }
        let mut kept = self.kept.lock().unwrap();
        let from_keychain = |s: &SignIn| {
            s.kind == Kind::ClaudeHome
                && !s.pending
                && !kept.copies.contains_key(&s.id)
                && !self.home.join("claude-homes").join(&s.id).join(".credentials.json").exists()
        };
        if kept.keychain_noted || !kept.signins.iter().any(from_keychain) {
            return false;
        }
        kept.keychain_noted = true;
        let _ = self.persist(&kept);
        true
    }

    /// Whether this is the first time this machine gives its sign-ins to the Mac `key`: kept, so it's said once.
    pub fn first_given(&self, key: &str) -> bool {
        let mut kept = self.kept.lock().unwrap();
        let first = kept.given.insert(key.into());
        if first {
            let _ = self.persist(&kept);
        }
        first
    }

    /// What this machine gives a linked Mac, in the user's words: what `shared` would carry now.
    pub fn shares(&self) -> Vec<&'static str> {
        self.shares_for(None)
    }

    /// The same, but what the Mac `key` said it has already (its own, given back): what it gets that's new.
    pub fn shares_for(&self, key: Option<&str>) -> Vec<&'static str> {
        let has = key.and_then(|key| self.elsewhere.lock().unwrap().get(key).cloned()).unwrap_or_default();
        let taken_from = self.taken_from.lock().unwrap().clone();
        let new_to = |s: &SignIn| !has.contains(&s.id) && key.is_none_or(|key| taken_from.get(&s.id).is_none_or(|from| from != key));
        let signins: Vec<SignIn> = self.list().into_iter().filter(new_to).collect();
        let any = |test: &dyn Fn(&SignIn) -> bool| signins.iter().any(|s| !s.pending && test(s));
        let mut shares = vec![];
        if any(&|s| s.kind == Kind::ApiKey && shared_kind(s)) {
            shares.push("API keys")
        }
        if any(&|s| s.kind == Kind::Token) {
            shares.push("Claude Code tokens")
        }
        let held = |s: &SignIn| !self.is_copy(&s.id);
        // Said by the accounts it has, read or not: a pairing's words never wait on the Keychain.
        if any(&|s| s.kind == Kind::ClaudeHome && held(s)) {
            shares.push("Claude logins")
        }
        let codex_held =
            |s: &SignIn| self.codex_login(&s.id).is_some_and(|l| l["tokens"]["refresh_token"].as_str().is_some_and(|t| !t.is_empty()));
        if any(&|s| s.kind == Kind::CodexHome && held(s) && codex_held(s)) {
            shares.push("Codex logins")
        }
        shares
    }

    /// Whether `id`'s folder has what the linked Macs gave of it since this machine was back from away.
    fn current(&self, id: &str) -> bool {
        !self.live.lock().unwrap().stale.contains(id)
    }

    /// How many times a linked Mac has given `id` (`take_login`): a wait for its holder's answer (daemon `renew_copy`)
    /// ends when this passes what it was as it asked.
    pub fn gifts(&self, id: &str) -> u64 {
        self.live.lock().unwrap().gifts.get(id).copied().unwrap_or(0)
    }

    /// A linked Mac gave `id`, its folder written: it's current, and a wait for its answer ends.
    fn given(&self, id: &str) {
        let mut live = self.live.lock().unwrap();
        live.stale.remove(id);
        *live.gifts.entry(id.into()).or_default() += 1;
    }

    /// Before a task's CLI starts on `id` and reads its login: back from away, a borrowed one waits up to `limit` for a
    /// linked Mac to give it, or for this machine to hold it again, once per time away; then it starts as it is.
    /// Whether it's current, or held.
    pub async fn wait_current(&self, id: &str, limit: std::time::Duration) -> bool {
        let waits = || self.borrowed(id) && !self.current(id);
        if waits() {
            self.want_fresh();
        }
        // ponytail: looked at five times a second, ten seconds at most once per time away; a notice if that ever costs.
        let until = tokio::time::Instant::now() + limit;
        while waits() && tokio::time::Instant::now() < until {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let current = !waits();
        self.live.lock().unwrap().stale.remove(id);
        current
    }

    /// A copy's token ran out here: every linked Mac is asked for its sign-ins, so its holder gives the new one.
    pub fn want_fresh(&self) {
        self.wanted.send_modify(|count| *count += 1)
    }

    /// What `want_fresh` says, for a link to wait on.
    pub fn wanted(&self) -> tokio::sync::watch::Receiver<u64> {
        self.wanted.subscribe()
    }

    /// What the linked Mac `from` gave (`shared`), taken: a sign-in it has that this one lacks is kept here with its
    /// value, one it changed later than this one did replaces this one's name and value, and one it removed goes. One
    /// removed here is never taken back. Whether anything changed.
    pub fn take_shared(&self, from: &str, given: &serde_json::Value) -> bool {
        let ids = |field: &str| -> Vec<String> {
            given[field].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(String::from)).collect()
        };
        // ponytail: as many ids as a machine has sign-ins for, a thousand at most.
        self.elsewhere.lock().unwrap().insert(from.into(), ids("has").into_iter().take(1000).collect());
        let mut changed = false;
        for id in ids("removed") {
            let holder = self.kept.lock().unwrap().copies.get(&id).cloned();
            // A copy by its holder alone; a value alone by any linked Mac, its value too (no app here removed it).
            let removable = holder.map_or_else(|| self.get(&id).is_some_and(|s| shared_kind(&s)), |holder| holder == from);
            if removable && self.delete(&id).is_ok() {
                let _ = self.keep_value(&id, None);
                changed = true
            }
        }
        for entry in given["signins"].as_array().into_iter().flatten() {
            let Ok(mut signin) = serde_json::from_value::<SignIn>(entry["signin"].clone()) else { continue };
            let Some(value) = entry["value"].as_str().filter(|v| !v.trim().is_empty()) else { continue };
            let Some(label) = crate::devices::plain_name(&signin.label) else { continue };
            let at = entry["changed"].as_i64().unwrap_or(0);
            if ahead(at) {
                continue;
            }
            let checked = shared_kind(&signin)
                && own_id(&signin.id).is_ok()
                && (signin.cli != Provider::Opencode || signin.variable.as_deref().is_some_and(|v| key_variable(v).is_ok()));
            if !checked {
                continue;
            }
            {
                let kept = self.kept.lock().unwrap();
                let mine = kept.signins.iter().find(|s| s.id == signin.id);
                let newer = mine.is_none_or(|_| at > kept.changed.get(&signin.id).copied().unwrap_or(0));
                if kept.former.contains_key(&signin.id) || !newer || mine.is_some_and(|s| !shared_kind(s)) {
                    continue;
                }
            }
            if self.keep_value(&signin.id, Some(value)).is_err() {
                continue;
            }
            let mut kept = self.kept.lock().unwrap();
            signin.label = label;
            match kept.signins.iter_mut().find(|s| s.id == signin.id) {
                // Whether tasks carry on to it is this machine's word.
                Some(mine) => *mine = SignIn { at_limit: mine.at_limit, ..signin.clone() },
                None => kept.signins.push(SignIn { at_limit: None, ..signin.clone() }),
            }
            kept.changed.insert(signin.id.clone(), at);
            self.taken_from.lock().unwrap().insert(signin.id.clone(), from.into());
            changed |= self.persist(&kept).is_ok();
        }
        for entry in given["logins"].as_array().into_iter().flatten() {
            changed |= self.take_login(from, entry);
        }
        changed |= self.take_mcp(from, &given["mcp"]);
        changed
    }

    /// A Claude login held on a linked Mac, as it gave it: kept here as a copy (its account, and its access token in
    /// the account's folder, where Claude Code reads it), or the copy's token renewed. Never over a login of this
    /// machine's own, and never one removed here.
    fn take_login(&self, from: &str, entry: &serde_json::Value) -> bool {
        let Ok(signin) = serde_json::from_value::<SignIn>(entry["signin"].clone()) else { return false };
        let codex = signin.cli == Provider::Codex;
        // Under a lease (lease.rs): the whole login, from any linked Mac with a later generation or lease.
        let leased = entry["generation"].as_u64().zip(serde_json::from_value::<Lease>(entry["lease"].clone()).ok());
        let whole = if codex { entry["codex"].clone() } else { entry["login"].clone() };
        let login = if leased.is_some() {
            stripped(signin.cli, &whole)
        } else if codex {
            // Never a refresh token, whatever was sent; Codex refuses an auth.json without the field, so it's empty. Its
            // last refresh is now: Codex here doesn't try one (it has nothing to try with) before the holder's next.
            let mut login = entry["codex"].clone();
            if login["tokens"].is_object() {
                login["tokens"]["refresh_token"] = "".into();
                login["last_refresh"] = crate::ask::Time::now().iso().into();
            }
            login
        } else {
            access_alone(&entry["login"])
        };
        let token = |login: &serde_json::Value| if codex { login["tokens"]["access_token"].clone() } else { login["accessToken"].clone() };
        let kind = if codex { Kind::CodexHome } else { Kind::ClaudeHome };
        let fits = matches!(signin.cli, Provider::Claude | Provider::Codex)
            && signin.kind == kind
            && !signin.pending
            && own_id(&signin.id).is_ok();
        let Some(label) = crate::devices::plain_name(&signin.label).filter(|_| fits && token(&login).is_string()) else {
            return false;
        };
        let at = entry["changed"].as_i64().unwrap_or(0);
        if ahead(at) {
            return false;
        }
        let mut changed = false;
        {
            let mut kept = self.kept.lock().unwrap();
            let mine = kept.signins.iter().any(|s| s.id == signin.id);
            // Held here, removed here, or a copy of another Mac's: nothing of it taken from this one, but its tokens
            // and lease from any linked Mac when it's under a lease.
            let held_by = kept.copies.get(&signin.id);
            let from_holder = held_by.is_some_and(|holder| holder == from);
            if kept.former.contains_key(&signin.id) || (mine && !from_holder && leased.is_none()) {
                return false;
            }
            let renamed = mine && from_holder && at > kept.changed.get(&signin.id).copied().unwrap_or(0);
            if !mine || renamed {
                let copy = SignIn { label, plan: signin.plan.clone(), at_limit: None, ..signin.clone() };
                match kept.signins.iter_mut().find(|s| s.id == signin.id) {
                    Some(old) => *old = SignIn { at_limit: old.at_limit, ..copy },
                    None => kept.signins.push(copy),
                }
                kept.copies.insert(signin.id.clone(), from.into());
                kept.changed.insert(signin.id.clone(), at);
                changed |= self.persist(&kept).is_ok();
            }
        }
        if let Some((generation, lease)) = leased {
            // Its end, as any linked Mac knows it, of a login no older than this machine's: before its folder is touched.
            if entry["ended"] == true && self.whole(&signin.id).is_none_or(|(_, have, _)| generation >= have) {
                changed |= self.mark_ended(&signin.id, generation);
            }
            let before = self.copy_token(&signin.id);
            changed |= self.take_leased(&signin.id, signin.cli, &whole, generation, &lease);
            // Its holder's word on whether its CLI renews it (`renewal_refused`), on this machine's row too: not on an
            // older login than this machine's (signed in again here, the holder not given it yet).
            let me = self.me.lock().unwrap().clone();
            if let Some(refused) = entry["refused"].as_bool()
                && self.whole(&signin.id).is_none_or(|(_, have, _)| generation >= have)
                && self.lease(&signin.id).is_some_and(|l| l.holder.is_some() && l.holder == lease.holder && l.holder != me)
            {
                changed |= self.set_refused(&signin.id, refused);
            }
            if self.copy_token(&signin.id) != before {
                self.signed_out.lock().unwrap().remove(&signin.id);
            }
            self.given(&signin.id);
            return changed;
        }
        // An older zerod's access token alone: never over a folder that may refresh now.
        if !self.holds(&signin.id) && self.copy_token(&signin.id).is_none_or(|ours| ours != token(&login)) {
            let written = if codex { self.set_codex_login(&signin.id, &login) } else { self.set_claude_login(&signin.id, &login) };
            changed |= written.is_ok();
            self.signed_out.lock().unwrap().remove(&signin.id);
        }
        self.given(&signin.id);
        changed
    }

    /// The rotating logins this machine has (a Claude /login, a Codex ChatGPT login), by id.
    pub fn rotating(&self) -> Vec<String> {
        self.list().into_iter().filter(rotating).map(|s| s.id).collect()
    }

    /// A rotating login's lease as this machine knows it.
    pub fn lease(&self, id: &str) -> Option<Lease> {
        self.kept.lock().unwrap().leases.get(id).cloned()
    }

    /// Whether this machine's CLI may refresh `id` now: the lease's holder, granted and not since doubted.
    pub fn holds(&self, id: &str) -> bool {
        self.live.lock().unwrap().holding.contains(id)
    }

    /// Whether `id`'s folder here has its access token alone, its refresh token elsewhere: a copy, or a rotating login
    /// whose lease another machine holds, or this one held until it reads the lease again (back from away). A 401
    /// there is a token to wait for or a lease to take, not a sign-out. One no machine ever held is this one's own.
    pub fn borrowed(&self, id: &str) -> bool {
        let borrowed =
            self.is_copy(id) || (!self.holds(id) && self.lease(id).is_some_and(|l| l.holder.is_some()) && self.whole(id).is_some());
        // An ended login has no newer token anywhere to wait for: signed out.
        borrowed && !self.ended(id)
    }

    /// Whether `id`'s usage read here is to have Codex renew it: a ChatGPT login this machine may refresh (the lease's
    /// holder, or one never leased) within `CODEX_ENDING` of its access token's end, or past it. Codex renews only as
    /// a task calls the model: a holder running no task would otherwise let it lapse on every machine.
    pub fn renew_due(&self, id: &str) -> bool {
        let Some(signin) = self.get(id).filter(|s| s.cli == Provider::Codex && rotating(s)) else { return false };
        let Some(login) = self.codex_login(id).filter(|l| refresh_of(signin.cli, l).is_some()) else { return false };
        let may = self.holds(id) || self.lease(id).is_none_or(|l| l.holder.is_none());
        may && ends_of(signin.cli, &login).is_some_and(|at| at < crate::now_ms() + CODEX_ENDING)
    }

    /// A usage read of `id` here failed with `error`: where the read asked its CLI to renew (`renewed`, as `renew_due`
    /// had it then), it's this machine's to renew still, and its CLI refused (the renewal, or a 401 after it), its row
    /// says so (`lease::RENEWAL_REFUSED`, given on with the login), it isn't chosen for tasks here, and its reads go
    /// back to their own pace. A read that renewed nothing proves nothing of the refresh token. Whether that's new.
    pub fn renewal_refused(&self, id: &str, error: &str, renewed: bool) -> bool {
        let refused = error.starts_with(crate::codex_login::RENEWAL_REFUSED) || error.contains("401");
        if !refused || !renewed || !self.renew_due(id) {
            return false;
        }
        self.signed_out(id);
        self.set_refused(id, true)
    }

    /// Account `id` signed in anew (any CLI, here or given by the machine that did): what a refused renewal or a task's
    /// sign-out said of its old login goes, here and with the login, and its usage is read now. A refusal then says so
    /// again.
    fn signed_in_anew(&self, id: &str) {
        self.signed_out.lock().unwrap().remove(id);
        self.set_refused(id, false);
        self.read_now.notify_one();
    }

    /// A usage read of `id` here worked: a refused renewal's note goes, here and with the login.
    pub fn renewal_worked(&self, id: &str) {
        self.set_refused(id, false);
    }

    /// Whether `id`'s holder's CLI refused to renew it, as this machine knows. Whether that changed: logged then.
    fn set_refused(&self, id: &str, refused: bool) -> bool {
        let mut live = self.live.lock().unwrap();
        let changed = if refused { live.refused.insert(id.into()) } else { live.refused.remove(id) };
        drop(live);
        if changed {
            let label = self.get(id).map(|s| s.label).unwrap_or_default();
            let said = if refused { crate::lease::RENEWAL_REFUSED } else { "its sign-in renews again" };
            eprintln!("zerod: {label}'s lease: {said}");
        }
        changed
    }

    fn renewal_is_refused(&self, id: &str) -> bool {
        self.live.lock().unwrap().refused.contains(id)
    }

    /// Whether Claude login `id` has reached its fixed end (`login_ended`), as this machine knows: its whole login kept
    /// here says so, or it was marked at this generation (`mark_ended`). Signed out on every machine until it's signed in
    /// again (a later generation): never chosen, renewed, restored, or stripped back to an older login.
    pub fn ended(&self, id: &str) -> bool {
        if self.get(id).is_none_or(|s| s.cli != Provider::Claude || !rotating(&s)) {
            return false;
        }
        let whole = self.whole(id);
        let have = whole.as_ref().map_or(0, |(_, have, _)| *have);
        self.kept.lock().unwrap().ended.get(id).is_some_and(|at| *at >= have) || whole.is_some_and(|(login, _, _)| login_ended(&login))
    }

    /// The email Claude Code says `id`'s folder is signed in as (its `.claude.json`).
    fn folder_email(&self, id: &str) -> Option<String> {
        let file = self.home.join("claude-homes").join(id).join(".claude.json");
        let account: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        account["oauthAccount"]["emailAddress"].as_str().map(String::from)
    }

    /// When Claude login `id` reaches its fixed end (`refreshTokenExpiresAt`, Unix ms), as its whole login kept here or
    /// its folder's item says (a folder not holding has the access token alone). Only the date leaves here.
    pub fn login_ends(&self, id: &str) -> Option<i64> {
        self.get(id).filter(|s| s.cli == Provider::Claude && rotating(s))?;
        let date = |login: &serde_json::Value| login["refreshTokenExpiresAt"].as_i64().filter(|at| *at > 0);
        let whole = self.whole(id).and_then(|(login, _, _)| date(&login));
        whole.or_else(|| self.claude_item_of(id).and_then(|item| date(&item["claudeAiOauth"])))
    }

    /// The Claude logins made on this machine (a copy's is its holder's to say) that end within three days of `now`
    /// (Unix ms) and the user wasn't told of yet: each with its label and end, once, kept as told.
    pub fn end_warnings(&self, now: i64) -> Vec<(String, i64)> {
        let due: Vec<(SignIn, i64)> = self
            .list()
            .into_iter()
            .filter(|s| !self.is_copy(&s.id))
            .filter_map(|s| Some((s.clone(), self.login_ends(&s.id)?)))
            .filter(|(_, end)| *end > now && *end - now <= 3 * 86_400_000)
            .collect();
        let mut kept = self.kept.lock().unwrap();
        let mut told = vec![];
        for (signin, end) in due {
            if kept.warned.insert(signin.id, end) != Some(end) {
                told.push((signin.label, end));
            }
        }
        if !told.is_empty() {
            let _ = self.persist(&kept);
        }
        told
    }

    fn all_ended(&self) -> Vec<String> {
        self.list().into_iter().map(|s| s.id).filter(|id| self.ended(id)).collect()
    }

    /// `id` ended at `generation` (its CLI marked it here, or a linked Mac said so). Whether that's new: logged then.
    fn mark_ended(&self, id: &str, generation: u64) -> bool {
        let mut kept = self.kept.lock().unwrap();
        if kept.ended.get(id).is_some_and(|at| *at >= generation) {
            return false;
        }
        kept.ended.insert(id.into(), generation);
        let _ = self.persist(&kept);
        let label = kept.signins.iter().find(|s| s.id == id).map(|s| s.label.clone()).unwrap_or_default();
        drop(kept);
        eprintln!("zerod: {label}'s login reached its end: signed out until it's signed in again");
        true
    }

    /// A lease round's first look at `id` (lease.rs `round`): whether it has ended, as its folder here says (its CLI
    /// marked it) or as this machine already knows, and if so whether that changed anything to share. Ended, it's let go
    /// of if held here, and no witness is asked for it.
    pub fn at_end(&self, id: &str) -> Option<bool> {
        if self.get(id).is_none_or(|s| s.cli != Provider::Claude || !rotating(&s)) {
            return None;
        }
        let marked = self.claude_item_of(id).is_some_and(|item| login_ended(&item["claudeAiOauth"]));
        let mut changed = marked && self.mark_ended(id, self.whole(id).map_or(0, |(_, have, _)| have));
        if !self.ended(id) {
            return None;
        }
        if self.holds(id) {
            changed |= self.lose(id, None);
        }
        Some(changed)
    }

    /// A task's 401 on `id` here: the lease's next round asks the witness to take it, now.
    pub fn want_take(&self, id: &str) {
        self.live.lock().unwrap().wanted.insert(id.into());
        self.take_now.notify_one();
    }

    /// Before a graceful restart's exec (Daemon::hand_off): the logins held here, how long since each was renewed, and
    /// this machine's signing key, for the next build (`carry_over`). Memory alone has them, and a start without them
    /// is back from away: the holder's folder stripped, and every CLI on it stopped to start again (2026-12-30, three
    /// idle agents just taken over).
    pub fn hand_over(&self) {
        let now = tokio::time::Instant::now();
        let me = self.me.lock().unwrap().clone();
        let live = self.live.lock().unwrap();
        // A lazy take has no renewal of the witness's to count from.
        let held: Vec<(String, Option<u64>)> =
            live.holding.iter().map(|id| (id.clone(), live.renewed.get(id).map(|at| now.duration_since(*at).as_millis() as u64))).collect();
        let carried = serde_json::json!({"zerod": std::process::id(), "at": crate::now_ms(), "me": me, "held": held});
        let _ = std::fs::write(self.home.join(HELD), carried.to_string());
    }

    /// As zerod opens (Daemon::take_over), before any linked Mac's word or lease round: what its own build before it
    /// handed over a moment ago (the same pid, through exec) is held still, each renewal's clock running on from
    /// before the exec. The first round then reads nothing again (`started`).
    pub fn carry_over(&self) {
        let file = self.home.join(HELD);
        let carried: Option<serde_json::Value> = std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok());
        let _ = std::fs::remove_file(&file);
        let gap = carried
            .as_ref()
            .filter(|c| c["zerod"].as_u64() == Some(std::process::id() as u64))
            .and_then(|c| u64::try_from(crate::now_ms() - c["at"].as_i64()?).ok())
            .filter(|gap| *gap <= HELD_WITHIN.as_millis() as u64);
        let (Some(carried), Some(gap)) = (carried, gap) else { return };
        if let Some(me) = carried["me"].as_str() {
            self.set_me(me)
        }
        let (now, rotating) = (tokio::time::Instant::now(), self.rotating());
        let held: Vec<(String, Option<u64>)> = serde_json::from_value(carried["held"].clone()).unwrap_or_default();
        let mut live = self.live.lock().unwrap();
        for (id, ago) in held {
            // A renewal older than this clock can say is none: a witnessed lease then lets go unless renewed at once.
            if let Some(renewed) = ago.and_then(|ago| now.checked_sub(std::time::Duration::from_millis(ago + gap))) {
                live.renewed.insert(id.clone(), renewed);
            }
            live.holding.insert(id);
        }
        // Every holder heard now, as back from away has it: five minutes of silence from here, never from a restart.
        for id in rotating {
            live.heard.insert(id, now);
        }
        live.carried = true;
    }

    /// zerod's first lease round: back from away, unless the lease was carried over (`carry_over`). Whether it was.
    pub fn started(&self) -> bool {
        if std::mem::take(&mut self.live.lock().unwrap().carried) {
            // Any login not carried (one whose folder refreshes, not held) is read at once.
            self.take_now.notify_one();
            return true;
        }
        self.back_from_away();
        false
    }

    /// Back from away (a start, a sleep, links up after none): nothing here refreshes until the lease is read again.
    pub fn back_from_away(&self) {
        self.let_go_of_all(false);
        // Each folder may be older than the linked Macs' until one gives it again (`wait_current`).
        let rotating = self.rotating();
        self.live.lock().unwrap().stale.extend(rotating);
        self.take_now.notify_one();
    }

    /// macOS is about to sleep (lease.rs's power hook): every login held here lets go, its folder with the access token
    /// alone, so no CLI can refresh on wake before the lease is read again (`back_from_away` on wake). Rounds ask
    /// nothing meanwhile.
    pub fn before_sleep(&self) {
        self.let_go_of_all(true);
    }

    /// Whether macOS is going to sleep, since `before_sleep` and until back from away.
    pub fn asleep(&self) -> bool {
        self.live.lock().unwrap().asleep
    }

    fn let_go_of_all(&self, asleep: bool) {
        // One at a time: a letting go before sleep that outlasted its bound ends before the wake's starts, never after.
        // ponytail: one whose thread hadn't even started by then still marks the machine asleep after the wake; a
        // thread stalled five seconds before its first lock, then frozen, so taken as never.
        let _one = self.letting_go.lock().unwrap();
        {
            let mut live = self.live.lock().unwrap();
            live.holding.clear();
            live.cant_hold.clear();
            live.asleep = asleep;
        }
        // Until the lease is read again, a folder whose login has a holder has its access token alone; what its CLI
        // did first is kept. Its holder counts as heard now: five minutes of silence from here, never from a restart.
        let now = tokio::time::Instant::now();
        for id in self.rotating() {
            self.harvest(&id);
            if self.lease(&id).is_some_and(|l| l.holder.is_some()) {
                self.strip(&id);
                self.live.lock().unwrap().heard.insert(id, now);
            }
        }
    }

    /// The whole login kept for `id` (refresh token and all), its generation, and the folder's fingerprint as last seen.
    fn whole(&self, id: &str) -> Option<(serde_json::Value, u64, String)> {
        // One the store wouldn't take is newer than the store's: kept in memory, read first.
        let held = self.live.lock().unwrap().kept.get(id).cloned();
        // No lock held over the read: a slow Keychain (the Mac going to sleep) holds up no one else.
        let (stored, read) = (self.store.lock().unwrap().is_some(), self.secrets.lock().unwrap().clone());
        let text = match held {
            Some(text) => text,
            None if stored => read(KEYCHAIN, &whole_account(id))?,
            None => return None,
        };
        let kept: serde_json::Value = serde_json::from_str(&text).ok()?;
        Some((kept["login"].clone(), kept["generation"].as_u64()?, kept["seen"].as_str().unwrap_or_default().into()))
    }

    fn keep_whole(&self, id: &str, login: &serde_json::Value, generation: u64, seen: &str) {
        let text = serde_json::json!({"login": login, "generation": generation, "seen": seen}).to_string();
        let store = self.store.lock().unwrap().clone();
        let kept = match store {
            Some(store) => store(KEYCHAIN, &whole_account(id), Some(&text)).is_ok(),
            None => false,
        };
        // Where the store has none or won't take it (a locked Keychain), in memory, read before the store's older one.
        // ponytail: a restart has it again from a linked machine.
        let mut live = self.live.lock().unwrap();
        if kept {
            live.kept.remove(id);
        } else {
            live.kept.insert(id.into(), text);
        }
    }

    fn set_lease(&self, id: &str, change: impl FnOnce(&mut Lease)) -> Lease {
        let mut kept = self.kept.lock().unwrap();
        let lease = kept.leases.entry(id.into()).or_default();
        change(lease);
        let lease = lease.clone();
        let _ = self.persist(&kept);
        lease
    }

    /// `id`'s folder's login as its CLI has it now: read at once from its store (the lease's round, once a minute).
    fn folder_now(&self, id: &str) -> Option<serde_json::Value> {
        let signin = self.get(id)?;
        if signin.cli == Provider::Codex {
            return self.codex_login(id);
        }
        self.found_claude_item(id);
        if !self.claude_in_keychain(id) {
            return self.claude_login(id);
        }
        let folder = self.home.join("claude-homes").join(id);
        let text = self.read_item(&folder)?;
        self.items.lock().unwrap().read.insert(claude_keychain(Some(&folder)), (Some(text.clone()), true, crate::now()));
        Some(serde_json::from_str::<serde_json::Value>(&text).ok()?["claudeAiOauth"].clone()).filter(usable)
    }

    /// `login` (whole or its access alone) written into `id`'s folder, where its CLI reads it, and seen there.
    fn write_folder(&self, id: &str, login: &serde_json::Value) -> bool {
        let Some(signin) = self.get(id) else { return false };
        let written = match signin.cli {
            Provider::Codex => self.set_codex_login(id, login),
            _ => self.set_claude_login(id, login),
        };
        if let Err(why) = &written {
            eprintln!("zerod: {}'s login not written into its folder: {why}", signin.label);
            return false;
        }
        if let Some((whole, have, _)) = self.whole(id) {
            self.keep_whole(id, &whole, have, &fingerprint(signin.cli, login));
        }
        true
    }

    /// What `id`'s CLI did since the last look: a folder that refreshes, its tokens changed, is the next generation,
    /// kept whole. A login first seen here (made here) is generation 1. Whether there was one.
    pub fn harvest(&self, id: &str) -> bool {
        let Some(signin) = self.get(id).filter(rotating) else { return false };
        let Some(folder) = self.folder_now(id).filter(|l| refresh_of(signin.cli, l).is_some()) else { return false };
        let print = fingerprint(signin.cli, &folder);
        let kept = self.whole(id);
        if let Some((whole, have, seen)) = &kept {
            if *seen == print {
                return false;
            }
            if fingerprint(signin.cli, whole) == print {
                self.keep_whole(id, whole, *have, &print);
                return false;
            }
        }
        let known = self.lease(id).map_or(0, |l| l.generation).max(kept.map_or(0, |k| k.1));
        let generation = known + 1;
        self.keep_whole(id, &folder, generation, &print);
        self.set_lease(id, |lease| lease.generation = lease.generation.max(generation));
        true
    }

    /// What a lease's round goes by for `id`, `me` this machine's signing key; none until a whole login is kept here.
    pub fn lease_state(&self, id: &str, me: &str) -> Option<LeaseState> {
        let signin = self.get(id).filter(rotating)?;
        let (whole, have, _) = self.whole(id)?;
        let lease = self.lease(id).unwrap_or_default();
        let folder = match signin.cli {
            Provider::Codex => self.codex_login(id),
            _ => self.claude_login(id),
        };
        let folder_refreshes = folder.as_ref().is_some_and(|l| refresh_of(signin.cli, l).is_some());
        let ends = ends_of(signin.cli, folder.as_ref().unwrap_or(&whole));
        let now = tokio::time::Instant::now();
        let live = self.live.lock().unwrap();
        let since = |at: Option<&tokio::time::Instant>| at.map_or(std::time::Duration::MAX, |at| now.duration_since(*at));
        Some(LeaseState {
            mine: lease.holder.as_deref() == Some(me),
            holding: live.holding.contains(id),
            folder_refreshes,
            have,
            ends,
            wanted: live.wanted.contains(id),
            since_heard: since(live.heard.get(id)),
            since_renewed: since(live.renewed.get(id)),
            cant_hold: live.cant_hold.contains(id),
            again: live.again.contains(id),
            lease,
        })
    }

    /// The witness granted `id`'s lease to this machine (`me`) on an ask sent at `sent`: its CLI may refresh, the
    /// whole login in its folder. A folder that refuses it doesn't hold: the lease lapses for another to take.
    pub fn granted(&self, id: &str, me: &str, row: &crate::lease::Row, sent: tokio::time::Instant) -> bool {
        self.set_lease(id, |lease| {
            *lease = Lease {
                epoch: row.epoch,
                holder: Some(me.into()),
                generation: lease.generation.max(row.generation),
                renewed: crate::now_ms().max(lease.renewed + 1),
                witnessed: true,
            }
        });
        let held = self.restore(id);
        let mut live = self.live.lock().unwrap();
        live.heard.insert(id.into(), tokio::time::Instant::now());
        if held {
            live.holding.insert(id.into());
            live.again.remove(id);
            live.renewed.insert(id.into(), sent);
        } else {
            live.holding.remove(id);
            live.cant_hold.insert(id.into());
        }
        true
    }

    /// Taken without the witness (lazy, lease.rs): the next epoch, this machine its holder.
    pub fn claim(&self, id: &str, me: &str) -> bool {
        if !self.restore(id) {
            self.live.lock().unwrap().cant_hold.insert(id.into());
            return false;
        }
        self.set_lease(id, |lease| {
            *lease = Lease {
                epoch: lease.epoch + 1,
                holder: Some(me.into()),
                renewed: crate::now_ms().max(lease.renewed + 1),
                witnessed: false,
                ..lease.clone()
            }
        });
        {
            let mut live = self.live.lock().unwrap();
            live.holding.insert(id.into());
            live.again.remove(id);
            live.heard.insert(id.into(), tokio::time::Instant::now());
        }
        true
    }

    /// The holder renewed `id` over the mesh alone (no witness): its renewal, heard by the others.
    pub fn renewed_lazily(&self, id: &str) -> bool {
        // Always later than the last, so the others hear each one, whatever this clock did.
        self.set_lease(id, |lease| lease.renewed = crate::now_ms().max(lease.renewed + 1));
        self.live.lock().unwrap().heard.insert(id.into(), tokio::time::Instant::now());
        true
    }

    /// The whole login written into `id`'s folder, where it has none: this machine holds the lease.
    fn restore(&self, id: &str) -> bool {
        // A round that was under way as macOS went to sleep gives nothing back: the folder stays stripped.
        if self.asleep() || self.ended(id) {
            return false;
        }
        let Some(signin) = self.get(id) else { return false };
        if self.folder_now(id).is_some_and(|l| refresh_of(signin.cli, &l).is_some()) {
            return true;
        }
        self.whole(id).is_some_and(|(whole, _, _)| self.write_folder(id, &whole))
    }

    /// This machine lost `id`'s lease (to `row`, or by its own doubt): what its CLI did is kept first, then its folder
    /// gets the access token alone.
    pub fn lose(&self, id: &str, row: Option<&crate::lease::Row>) -> bool {
        self.harvest(id);
        if let Some(row) = row {
            self.adopt(id, row);
        }
        self.live.lock().unwrap().holding.remove(id);
        self.strip(id);
        true
    }

    /// `id`'s folder with its access token alone, the latest kept here: its CLI can't refresh.
    fn strip(&self, id: &str) {
        // Ended, its folder keeps what its CLI left there: never an older login written back over it.
        let Some(signin) = self.get(id).filter(|_| !self.ended(id)) else { return };
        let Some((whole, _, _)) = self.whole(id) else { return };
        let access = stripped(signin.cli, &whole);
        let folder = self.folder_now(id);
        let same = folder
            .as_ref()
            .is_some_and(|l| refresh_of(signin.cli, l).is_none() && access_of(signin.cli, l) == access_of(signin.cli, &access));
        if !same && self.write_folder(id, &access) && folder.as_ref().is_some_and(|l| refresh_of(signin.cli, l).is_some()) {
            // Its CLIs may have read the refresh token as they started: they start again, between turns.
            self.live.lock().unwrap().lost.insert(id.into());
            self.lost_now.notify_one();
        }
    }

    /// The witness's row for `id`, as this machine knows the lease from now on.
    pub fn adopt(&self, id: &str, row: &crate::lease::Row) -> bool {
        let before = self.lease(id).unwrap_or_default();
        let after = self.set_lease(id, |lease| {
            lease.generation = lease.generation.max(row.generation);
            if lease.epoch != row.epoch || lease.holder != row.holder {
                (lease.epoch, lease.holder, lease.witnessed) = (row.epoch, row.holder.clone(), true);
            }
        });
        if (before.epoch, &before.holder) != (after.epoch, &after.holder) {
            self.live.lock().unwrap().heard.insert(id.into(), tokio::time::Instant::now());
        }
        before != after
    }

    /// What `id`'s row says of its lease, or none. Whether it changed: logged then, by its label and the reason alone.
    pub fn note_lease(&self, id: &str, note: Option<&'static str>) -> bool {
        let mut live = self.live.lock().unwrap();
        let before = match note {
            Some(note) => live.notes.insert(id.into(), note),
            None => live.notes.remove(id),
        };
        if before == note {
            return false;
        }
        drop(live);
        let label = self.get(id).map(|s| s.label).unwrap_or_default();
        eprintln!("zerod: {label}'s lease: {}", note.unwrap_or("the witness answers again"));
        true
    }

    pub fn lease_note(&self, id: &str) -> Option<String> {
        self.lease_notes().get(id).map(|n| n.to_string())
    }

    /// Each login's lease note, for the sign-ins' rows: a refused renewal's before the witness's.
    pub fn lease_notes(&self) -> std::collections::HashMap<String, &'static str> {
        let live = self.live.lock().unwrap();
        let mut notes = live.notes.clone();
        notes.extend(live.refused.iter().map(|id| (id.clone(), crate::lease::RENEWAL_REFUSED)));
        drop(live);
        notes.extend(self.all_ended().into_iter().map(|id| (id, crate::lease::RENEWAL_REFUSED)));
        notes
    }

    /// The logins whose renewal was refused (`lease::RENEWAL_REFUSED`): signed out, so the page offers Sign in again.
    pub fn refused_renewals(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.live.lock().unwrap().refused.iter().cloned().collect();
        ids.extend(self.all_ended().into_iter().filter(|id| !ids.contains(id)).collect::<Vec<_>>());
        ids.sort();
        ids
    }

    /// The logins whose folder lost its refresh token since the last call: their CLIs to start again.
    pub fn take_lost(&self) -> Vec<String> {
        self.live.lock().unwrap().lost.drain().collect()
    }

    /// The round asked the witness for `id`: a 401's want is answered.
    pub fn asked(&self, id: &str) {
        self.live.lock().unwrap().wanted.remove(id);
    }

    /// A rotating login as a linked Mac gave it under its lease (`shared`): its whole login kept where it's a later
    /// generation, its lease taken where it's later (this machine letting go if it held), and its holder's renewal
    /// heard. A folder not holding gets the newest access token alone. Whether anything changed.
    fn take_leased(&self, id: &str, cli: Provider, login: &serde_json::Value, generation: u64, theirs: &Lease) -> bool {
        let me = self.me.lock().unwrap().clone();
        // What this machine's CLI did first: its own refresh is a generation too.
        let mut changed = self.harvest(id);
        let kept = self.whole(id);
        if refresh_of(cli, login).is_some() && kept.as_ref().is_none_or(|(_, have, _)| generation > *have) {
            let seen = kept.map(|k| k.2).unwrap_or_default();
            self.keep_whole(id, login, generation, &seen);
            // Held here: a later login (signed in again on another machine) is the one its CLI refreshes from now on.
            if self.holds(id) {
                self.write_folder(id, login);
                self.signed_in_anew(id);
            }
            changed = true;
        }
        let ours = self.lease(id).unwrap_or_default();
        let now = tokio::time::Instant::now();
        if ours.beaten_by(theirs) {
            self.set_lease(id, |lease| *lease = Lease { generation: lease.generation.max(theirs.generation), ..theirs.clone() });
            self.live.lock().unwrap().heard.insert(id.into(), now);
            if self.holds(id) && theirs.holder != me {
                self.lose(id, None);
            }
            changed = true;
        } else {
            self.set_lease(id, |lease| {
                lease.generation = lease.generation.max(theirs.generation);
                if (lease.epoch, &lease.holder) == (theirs.epoch, &theirs.holder) && theirs.renewed > lease.renewed {
                    lease.renewed = theirs.renewed;
                    changed = true;
                }
            });
            if changed {
                self.live.lock().unwrap().heard.insert(id.into(), now);
            }
        }
        let lease = self.lease(id).unwrap_or_default();
        // Another machine holds the login signed in again here: it's theirs to refresh.
        if theirs.holder.is_some() && theirs.holder != me && self.whole(id).is_some_and(|(_, have, _)| generation >= have) {
            self.live.lock().unwrap().again.remove(id);
        }
        let folder_refreshes = self.folder_now(id).as_ref().is_some_and(|l| refresh_of(cli, l).is_some());
        let mine = me.is_some() && lease.holder == me;
        let current = self.whole(id).is_some_and(|(_, have, _)| have >= lease.generation);
        // A folder that may refresh where the lease is another machine's (back from away, the round not run yet): let go.
        if folder_refreshes && !self.holds(id) && lease.holder.is_some() && !mine {
            self.lose(id, None);
            return true;
        }
        if !self.holds(id) && mine && !lease.witnessed && !folder_refreshes && current {
            // Back from away, its lazy lease unbeaten as the mesh knows it: its CLI may refresh again.
            self.live.lock().unwrap().holding.insert(id.into());
            self.restore(id);
            return true;
        }
        // Not holding: the folder follows the newest access token, never with a refresh token in it.
        if !self.holds(id) && !folder_refreshes {
            self.strip(id);
        }
        changed
    }

    /// The linked Macs that have each sign-in, by its id: their device keys, as each last said.
    pub fn elsewhere(&self) -> std::collections::BTreeMap<String, Vec<String>> {
        let mut by_id: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for (key, ids) in self.elsewhere.lock().unwrap().iter() {
            for id in ids {
                by_id.entry(id.clone()).or_default().push(key.clone());
            }
        }
        by_id
    }

    pub fn set_default(&self, cli: Provider, id: &str) -> Result<(), String> {
        let mut kept = self.kept.lock().unwrap();
        if !kept.signins.iter().any(|s| s.id == id && s.cli == cli) {
            return Err(format!("No {} sign-in {id}", cli.title()));
        }
        kept.defaults.insert(name(cli), id.into());
        self.persist(&kept)
    }

    /// A sign-in's usage, as a task running as it was told by its CLI.
    pub fn record_usage(&self, id: &str, usage: &crate::model::Usage) {
        self.keep_usage(id, usage, true)
    }

    /// A sign-in's usage as a read of its plan gave it: every window it has, so one it no longer reports goes. A read
    /// with no window at all (its CLI answered without its limits) read nothing, so what's known stays, unless it said
    /// the plan has none.
    pub fn replace_usage(&self, id: &str, usage: &crate::model::Usage) {
        if !usage.windows.is_empty() {
            self.signed_out.lock().unwrap().remove(id);
        }
        self.keep_usage(id, usage, false)
    }

    /// A task found this account signed out: not chosen again until it's signed in (`replace_usage`).
    pub fn signed_out(&self, id: &str) {
        self.signed_out.lock().unwrap().insert(id.into());
    }

    fn keep_usage(&self, id: &str, usage: &crate::model::Usage, report: bool) {
        let mut kept = self.kept.lock().unwrap();
        let mut merged = usage.clone();
        if report && let Some(before) = kept.usage.get(id) {
            let read_at = |u: &crate::model::Usage| u.windows.iter().filter_map(|w| w.read_at).max();
            // A task's old usage is heard again on unrelated events, even after a plan read removed its limit.
            if read_at(usage).zip(read_at(before)).is_some_and(|(new, old)| new < old) {
                return;
            }
            for window in &before.windows {
                if !merged.windows.iter().any(|w| w.name == window.name) {
                    merged.windows.push(window.clone())
                }
            }
        }
        let usage = &merged;
        let known = kept.usage.get(id).is_some_and(|u| !u.windows.is_empty());
        let read_nothing = usage.windows.is_empty() && !usage.no_limits && !usage.limited;
        if !kept.signins.iter().any(|s| s.id == id) || kept.usage.get(id) == Some(usage) || (read_nothing && known) {
            return;
        }
        let full = |u: &crate::model::Usage| u.limited || u.windows.iter().any(|w| w.used >= 1.0);
        let verify_limit =
            report && full(usage) && kept.usage.get(id).is_none_or(|before| !full(before) || before.resets_at != usage.resets_at);
        kept.usage.insert(id.into(), usage.clone());
        let _ = self.persist(&kept);
        if verify_limit {
            self.read_now.notify_one();
        }
    }

    /// Its usage, now known to be at a limit its CLI said in an error (no figures, no reset): kept as limited (an hour,
    /// until a read says otherwise) so it isn't chosen again at once, and read now for the real figures. False when it
    /// was already known to be.
    /// On `model`, the limit is that model's (`Usage::heard_on`).
    pub fn limit_said(&self, id: &str, now: i64, model: Option<&str>) -> bool {
        let mut usage = self.usage(id).unwrap_or_default();
        let live = |at: Option<i64>| at.is_some_and(|at| at > now);
        let known = (usage.limited && live(usage.resets_at))
            || usage.windows.iter().any(|w| w.used >= 1.0 && live(w.resets_at) && w.model.is_some() && w.stops(model));
        if known {
            return false;
        }
        // ponytail: a guessed hour; the read it wakes (or the account's next) corrects it.
        let said = crate::model::Usage { limited: true, resets_at: Some(now + 3600), ..Default::default() };
        let heard = crate::model::Usage::heard_on(&said, model);
        match heard.limited {
            true => (usage.limited, usage.resets_at) = (true, heard.resets_at),
            false => {
                usage.windows.retain(|w| !heard.windows.iter().any(|h| h.name == w.name));
                usage.windows.extend(heard.windows)
            }
        }
        self.record_usage(id, &usage);
        self.read_now.notify_one();
        true
    }

    pub fn usage(&self, id: &str) -> Option<crate::model::Usage> {
        self.kept.lock().unwrap().usage.get(id).cloned()
    }

    /// The provider refused this sign-in `model` (it has no access): learnt from its CLI's error, as nothing in Zero
    /// asks a provider what an account may use.
    pub fn refuse(&self, id: &str, model: &str) {
        let mut kept = self.kept.lock().unwrap();
        if !kept.signins.iter().any(|s| s.id == id) {
            return;
        }
        let models = kept.refused.entry(id.into()).or_default();
        if models.iter().any(|m| m == model) {
            return;
        }
        models.push(model.into());
        let _ = self.persist(&kept);
    }

    pub fn refused(&self, id: &str) -> Vec<String> {
        self.kept.lock().unwrap().refused.get(id).cloned().unwrap_or_default()
    }

    /// The account a task of `cli` runs as (`except` one, the account it's leaving): of those not at a limit (a 5-hour
    /// or 7-day window full and not reset yet), the one with the least of its 7-day allowance left, so one account is
    /// used up before the next; ties go to the one resetting sooner, then to the default. A week that's reset, or an
    /// account never used, counts as whole. None: every account is at a limit.
    pub fn choose(&self, cli: Provider, now: i64, except: Option<&str>) -> Option<SignIn> {
        self.choose_for(cli, now, except, None)
    }

    /// Whether a task is carried on as `signin` when another account can't go on: as the user set it; unset, a
    /// personal subscription is and the rest aren't. A Team, Business or Enterprise plan is someone else's to pay for
    /// and to read, and an API key is billed for each use: neither is taken up unasked.
    pub fn at_limit(&self, signin: &SignIn) -> bool {
        signin.at_limit.unwrap_or_else(|| {
            let plan = signin.plan.as_deref().unwrap_or_default().to_lowercase();
            signin.kind != Kind::ApiKey && !["team", "business", "enterprise"].iter().any(|shared| plan.contains(shared))
        })
    }

    /// The user's word on `at_limit` for an account (none: as its kind is by itself).
    pub fn set_at_limit(&self, id: &str, at_limit: Option<bool>) -> Result<SignIn, String> {
        let mut kept = self.kept.lock().unwrap();
        let signin = kept.signins.iter_mut().find(|s| s.id == id && !s.pending).ok_or("No such account")?;
        signin.at_limit = at_limit;
        let set = signin.clone();
        self.persist(&kept)?;
        Ok(set)
    }

    /// The account a task is carried on as when it leaves `leaving` (at its limit, signed out, refused its model):
    /// `choose_for`, of those the user would have used so (`at_limit`). None: it stays, and waits.
    pub fn switch_to(&self, cli: Provider, now: i64, leaving: &str, model: Option<&str>) -> Option<SignIn> {
        self.choose_among(cli, now, Some(leaving), model, true)
    }

    /// As `choose`, for a task on `model`: an account refused it, or found signed out, isn't one to choose.
    pub fn choose_for(&self, cli: Provider, now: i64, except: Option<&str>, model: Option<&str>) -> Option<SignIn> {
        self.choose_among(cli, now, except, model, false)
    }

    /// The account a new task of `cli` starts as: its CLI's default, the user's own choice; with that one not free
    /// (at a limit, signed out, refused `model`), an account they would have used so (`at_limit`), by `choose`'s
    /// order. Never, by itself, a Team account or a key the user didn't make the default. None: none to start as.
    pub fn start_as(&self, cli: Provider, now: i64, model: Option<&str>) -> Option<SignIn> {
        let default = self.default_for(cli).map(|s| s.id);
        let open = self.free(cli, now, None, model);
        let chosen = open.iter().find(|s| Some(&s.id) == default.as_ref()).or_else(|| open.iter().find(|s| self.at_limit(s)));
        chosen.cloned()
    }

    /// Why `start_as` has no account for a task of `cli` on `model`, in words for the user, as it is: none signed in
    /// to Zero; its account signed out; no account that may use the model; every one at its limit (until the first
    /// resets, `clock` its time as the user reads one); or the first free one there is, not allowed to take over (`at_limit`).
    pub fn none_to_start(&self, cli: Provider, now: i64, model: Option<&str>, clock: impl Fn(i64) -> String) -> String {
        let title = cli.title();
        let accounts: Vec<SignIn> = self.list().into_iter().filter(|s| s.cli == cli && !s.pending).collect();
        let Some(first) = self.default_for(cli) else {
            return format!("{title} needs an account: add one in Settings › Agents");
        };
        let mut signed_out = self.signed_out.lock().unwrap().clone();
        signed_out.extend(self.all_ended());
        let signed_in: Vec<&SignIn> = accounts.iter().filter(|s| !signed_out.contains(&s.id)).collect();
        // The default first: it is the one a task starts as, and signing it in again is the user's nearest step,
        // whatever other accounts there are.
        if signed_out.contains(&first.id) || signed_in.is_empty() {
            return format!("{} is signed out: sign in again in Settings › Agents", first.label);
        }
        let refused = |s: &&SignIn| model.is_some_and(|model| self.refused(&s.id).iter().any(|m| m == model));
        if let Some(model) = model.filter(|_| signed_in.iter().all(refused)) {
            return format!("No {title} account can use {model}");
        }
        if let Some(free) = self.free(cli, now, None, model).first() {
            // Its default stopped on the task's model alone: that model's limit, and until when.
            let why = match model.and_then(|model| Some((model, self.model_limit(&first.id, now, model)?))) {
                Some((model, at)) => format!("{} has used its {model} limit until {}. ", first.label, clock(at)),
                None => String::new(),
            };
            return format!("{why}{} has room, but takes over only when you allow it: Settings › Agents", free.label);
        }
        // When the first of them is free again: what it said of its limit, else its full windows' resets.
        let resets = |s: &&SignIn| {
            let usage = self.usage(&s.id)?;
            let full = usage.windows.iter().filter(|w| w.used >= 1.0).filter_map(|w| w.resets_at);
            usage.resets_at.into_iter().chain(full).filter(|at| *at > now).min()
        };
        match signed_in.iter().filter_map(resets).min() {
            Some(at) => format!("Every {title} account is at its limit until {}", clock(at)),
            None => format!("Every {title} account is at its limit"),
        }
    }

    /// When `id`'s limit on `model` alone resets: the limit its CLI said with none of the account's windows full
    /// (`Usage::heard_on`'s "limit · <model>"), not one of those windows, full on any model. None: no such limit now.
    pub fn model_limit(&self, id: &str, now: i64, model: &str) -> Option<i64> {
        let usage = self.usage(id)?;
        let full = |w: &&crate::model::UsageWindow| w.used >= 1.0 && w.resets_at.is_some_and(|at| at > now);
        let own = |w: &&crate::model::UsageWindow| w.model.is_some() && w.name.starts_with("limit · ") && w.stops(Some(model));
        if usage.limited || usage.windows.iter().filter(full).any(|w| !own(&w)) {
            return None;
        }
        usage.windows.iter().filter(full).find(own).and_then(|w| w.resets_at)
    }

    /// `choose_for`; `carried`, only of the accounts a task is carried on to (`at_limit`).
    fn choose_among(&self, cli: Provider, now: i64, except: Option<&str>, model: Option<&str>, carried: bool) -> Option<SignIn> {
        self.free(cli, now, except, model).into_iter().find(|s| !carried || self.at_limit(s))
    }

    /// The accounts of `cli` a task on `model` could run as now, in `choose`'s order: not `except`, not at a limit,
    /// not signed out, not refused the model.
    fn free(&self, cli: Provider, now: i64, except: Option<&str>, model: Option<&str>) -> Vec<SignIn> {
        let mut signed_out = self.signed_out.lock().unwrap().clone();
        signed_out.extend(self.all_ended());
        let kept = self.kept.lock().unwrap();
        let refused =
            |id: &str| signed_out.contains(id) || model.is_some_and(|m| kept.refused.get(id).is_some_and(|r| r.iter().any(|x| x == m)));
        let default = kept.defaults.get(&name(cli)).cloned();
        let live = |w: &crate::model::UsageWindow| w.resets_at.is_some_and(|at| at > now);
        let mut open: Vec<(f64, i64, bool, usize, &SignIn)> = kept
            .signins
            .iter()
            .enumerate()
            .filter(|(_, s)| s.cli == cli && !s.pending && except != Some(s.id.as_str()) && !refused(&s.id))
            .filter_map(|(order, signin)| {
                let usage = kept.usage.get(&signin.id);
                let stopped = usage.is_some_and(|u| {
                    (u.limited && u.resets_at.is_some_and(|at| at > now))
                        || u.windows.iter().any(|w| live(w) && w.used >= 1.0 && w.stops(model))
                });
                if stopped {
                    return None;
                }
                let week = usage.and_then(|u| u.windows.iter().find(|w| w.name == "7 days" && w.model.is_none())).filter(|w| live(w));
                let left = week.map_or(1.0, |w| (1.0 - w.used).max(0.0));
                Some((
                    left,
                    week.and_then(|w| w.resets_at).unwrap_or(i64::MAX),
                    default.as_deref() != Some(signin.id.as_str()),
                    order,
                    signin,
                ))
            })
            .collect();
        open.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
        open.into_iter().map(|chosen| chosen.4.clone()).collect()
    }

    /// A task's CLI's environment for this sign-in (`environment`), its folder given the MCP servers' sign-ins first.
    /// Only a task's start writes the folder's item: every write is a chance to lose a refresh Claude Code makes at
    /// the same time (`share_mcp_sign_ins`), so Zero's own short runs of it (usage, models) don't.
    /// Not the servers Zero gives the task itself (`zeros`, by name), whose own of that name the CLI doesn't use.
    pub fn task_environment(&self, signin: &SignIn, zeros: &[&str]) -> Result<Variables, String> {
        if signin.kind == Kind::ClaudeHome && !signin.pending {
            let folder = self.folder(Provider::Claude, &signin.id)?;
            self.share_mcp_sign_ins_but(Some(&folder), zeros);
            // The linked Macs' MCP sign-ins, where this folder missed them while in use.
            if self.mcp_folders().contains(&folder) {
                let zeros_own = |name: &String| zeros.contains(&name.split('|').next().unwrap_or_default());
                let given: Vec<serde_json::Map<String, serde_json::Value>> = self
                    .mcp_given
                    .lock()
                    .unwrap()
                    .values()
                    .map(|g| g.clone().into_iter().filter(|(name, _)| !zeros_own(name)).collect())
                    .collect();
                for given in &given {
                    give_mcp(&folder, given, &[]);
                }
            }
        }
        self.environment(signin)
    }

    /// What the CLI's process is given for this sign-in: a missing value is an error to show, never a CLI started
    /// signed in as whatever it finds.
    pub fn environment(&self, signin: &SignIn) -> Result<Variables, String> {
        if signin.pending {
            return Err(format!("{} is still signing in", signin.label));
        }
        let value = || {
            (self.secrets.lock().unwrap())(KEYCHAIN, &signin.id)
                .ok_or_else(|| format!("{} isn't in the Keychain any more: sign in again", signin.label))
        };
        Ok(match (signin.cli, signin.kind) {
            (Provider::Claude, Kind::Token) => vec![("CLAUDE_CODE_OAUTH_TOKEN".into(), value()?)],
            (Provider::Claude, Kind::ApiKey) => vec![("ANTHROPIC_API_KEY".into(), value()?)],
            (Provider::Opencode, Kind::ApiKey) => {
                let variable = signin.variable.clone().ok_or_else(|| format!("{} doesn't say which provider it's for", signin.label))?;
                key_variable(&variable)?;
                vec![(variable, value()?)]
            }
            (Provider::Codex, _) => vec![("CODEX_HOME".into(), self.folder(Provider::Codex, &signin.id)?.to_string_lossy().into())],
            (Provider::Claude, Kind::ClaudeHome) => {
                let folder = self.folder(Provider::Claude, &signin.id)?;
                // Claude Code started there may make its item: looked for again at the next need (`read_item`).
                self.items.lock().unwrap().missing.remove(&claude_keychain(Some(&folder)));
                vec![("CLAUDE_CONFIG_DIR".into(), folder.to_string_lossy().into())]
            }
            (cli, kind) => return Err(format!("{} doesn't sign in with {kind:?}", cli.title())),
        })
    }

    /// The sign-in of `cli` that a CLI started with `env` runs as, by what `environment` gave it: its account's folder
    /// (a Claude Code folder, a Codex home in any mode), or its token or key. For a task from before Zero kept its
    /// sign-in with it (session.rs Meta).
    pub fn of_environment(&self, cli: Provider, env: &[(String, String)]) -> Option<String> {
        let ours: Vec<SignIn> = self.list().into_iter().filter(|s| s.cli == cli && !s.pending).collect();
        let homes = [self.home.join(format!("{}-homes", name(cli))), self.home.join(CODEX_FULL)];
        let in_home = |folder: &str| {
            let folder = Path::new(folder);
            homes.iter().find_map(|home| folder.strip_prefix(home).ok()?.components().next()?.as_os_str().to_str().map(String::from))
        };
        let folders: Vec<String> = env
            .iter()
            .filter(|(name, _)| ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "ZERO_AGENT_HOME"].contains(&name.as_str()))
            .filter_map(|(_, folder)| in_home(folder))
            .collect();
        if let Some(by_folder) = ours.iter().find(|s| folders.contains(&s.id)) {
            return Some(by_folder.id.clone());
        }
        let values = |s: &&SignIn| matches!(s.kind, Kind::Token | Kind::ApiKey);
        ours.iter()
            .filter(values)
            .find(|s| self.environment(s).is_ok_and(|given| given.iter().all(|pair| env.contains(pair))))
            .map(|s| s.id.clone())
    }

    /// An account's own folder for its CLI (a Codex home, a Claude Code folder): everything of the user's own linked
    /// in (config, plugins, conversations, so they resume under any account) but the sign-in, which the CLI writes
    /// there itself as it signs in and refreshes. Claude Code's state file starts as a copy of the user's, without
    /// who they're signed in as.
    pub fn folder(&self, cli: Provider, id: &str) -> Result<PathBuf, String> {
        let (shared, sign_in) = match cli {
            Provider::Codex => (self.codex.lock().unwrap().clone(), "auth.json"),
            Provider::Claude => (self.claude.lock().unwrap().clone(), ".credentials.json"),
            Provider::Opencode => return Err("OpenCode's sign-ins are keys".into()),
        };
        let account = self.home.join(format!("{}-homes", name(cli))).join(id);
        // A Codex account's sign-in is in its Auto home (`codex_home`); a home from before had it at the top.
        let folder = if cli == Provider::Codex { account.join(CODEX_AUTO) } else { account.clone() };
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        if cli == Provider::Codex {
            // The sign-in's locks, made here: no task may make them (seatbelt.rs), and Codex takes them as it refreshes.
            for lock in ["auth.json.lock", "auth.lock"] {
                let _ = crate::sys::no_follow(std::fs::File::options().append(true).create(true)).open(folder.join(lock));
            }
            for name in ["auth.json", "sessions"] {
                let (old, new) = (account.join(name), folder.join(name));
                if old.symlink_metadata().is_ok_and(|m| m.is_file() || m.is_dir()) && new.symlink_metadata().is_err() {
                    std::fs::rename(&old, &new).map_err(|e| e.to_string())?;
                }
            }
        }
        // Claude Code made a real `projects` before Zero linked the user's (a task there resumes nothing): its
        // conversations and memory merged into the user's, nothing there overwritten, and it moved aside to be linked.
        let projects = folder.join("projects");
        if cli == Provider::Claude && projects.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            merge_into(&projects, &shared.join("projects")).map_err(|e| format!("Couldn't merge {}: {e}", projects.display()))?;
            std::fs::rename(&projects, folder.join(format!("projects.before-link-{}", crate::now()))).map_err(|e| e.to_string())?;
        }
        self.share(cli, &shared, sign_in, &folder)?;
        if cli == Provider::Claude
            && !folder.join(".claude.json").exists()
            && let Some(user) = shared.parent().map(|p| p.join(".claude.json"))
            && let Ok(Ok(mut state)) = std::fs::read(&user).map(|data| serde_json::from_slice::<serde_json::Value>(&data))
        {
            if let Some(state) = state.as_object_mut() {
                state.remove("oauthAccount");
            }
            write_private(&folder.join(".claude.json"), &serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?)?;
        }
        Ok(folder)
    }

    /// The user's own folder `shared` linked into `folder`, but its sign-in. A Codex home shares only what Codex loads:
    /// its threads, state and sockets are its own (a home from before loses its links to the user's), as its tasks write
    /// them and the user's own Codex runs outside every profile.
    fn share(&self, cli: Provider, shared: &Path, sign_in: &str, folder: &Path) -> Result<(), String> {
        let loads = |name: &std::ffi::OsStr| cli != Provider::Codex || CODEX_LOADS.iter().any(|l| name == *l);
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if !loads(&entry.file_name()) && std::fs::read_link(entry.path()).is_ok_and(|to| to.starts_with(shared)) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        for entry in std::fs::read_dir(shared).into_iter().flatten().flatten() {
            let entry_name = entry.file_name();
            if entry_name == sign_in || !loads(&entry_name) || folder.join(&entry_name).symlink_metadata().is_ok() {
                continue;
            }
            crate::sys::symlink(&entry.path(), &folder.join(&entry_name)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// A Codex task's home on `signin` in a task of `permissions`, and its own folder (seatbelt.rs OWN). One per mode,
    /// as what an Auto task writes in its home (what Codex sources before a command, loads as it starts, resumes) would
    /// otherwise run in an Unrestricted one: Auto's holds the sign-in and is an Auto task's own; Unrestricted's links to
    /// that sign-in (Codex rewrites it in place: one refresh token, one holder), and the account's whole folder is an
    /// Unrestricted task's own. A sign-in an Auto task made a link (a file elsewhere for Unrestricted to write) refuses.
    pub fn codex_home(&self, signin: &SignIn, permissions: crate::model::Permissions) -> Result<(PathBuf, PathBuf), String> {
        let auto = self.folder(Provider::Codex, &signin.id)?;
        if permissions == crate::model::Permissions::Auto {
            return Ok((auto.clone(), auto));
        }
        let account = auto.parent().ok_or("No account folder")?.to_path_buf();
        if ["auth.json", "auth.json.lock", "auth.lock"].iter().any(|n| auto.join(n).symlink_metadata().is_ok_and(|m| !m.is_file())) {
            return Err(format!("{}'s sign-in was changed by a task: sign in again", signin.label));
        }
        // Full access runs with no profile: in a folder of its own no profiled task reaches (an Unrestricted task's own
        // is its account's whole folder), linked to the sign-in by its path.
        let full = permissions == crate::model::Permissions::Full;
        let (free, own, to_auth) = if full {
            let folder = self.home.join(CODEX_FULL).join(&signin.id);
            (folder.clone(), folder, auto.clone())
        } else {
            (account.join(CODEX_UNRESTRICTED), account.clone(), Path::new("..").join(CODEX_AUTO))
        };
        std::fs::create_dir_all(&free).map_err(|e| e.to_string())?;
        let shared = self.codex.lock().unwrap().clone();
        self.share(Provider::Codex, &shared, "auth.json", &free)?;
        // With its locks, so a refresh in one mode waits for one in the other: two at once would spend the token twice.
        for name in ["auth.json", "auth.json.lock", "auth.lock"] {
            if free.join(name).symlink_metadata().is_err() {
                crate::sys::symlink(&to_auth.join(name), &free.join(name)).map_err(|e| e.to_string())?;
            }
        }
        Ok((free, own))
    }

    /// Codex thread `thread`'s record, from home `from` (of the account or mode the task leaves) into home `to`, where
    /// Codex looks for it: Codex resumes a thread from its file alone. With no `from`, the user's own Codex's (a thread
    /// taken in, or a task from before), only if no home of Zero's has one. Not in `from` (a task with no account of its
    /// own runs as whichever is free): the longest copy of any account's home, in any mode. Copied, never moved.
    /// None anywhere: refused in words, as Codex would refuse to resume it.
    /// zerod copies outside every profile, from and into homes tasks write: it follows no link (`rollout`, `copy_plain`).
    pub fn carry_thread(&self, from: Option<&Path>, to: &Path, thread: &str) -> Result<(), String> {
        let found = |home: &Path| {
            let file = rollout(&home.join("sessions"), thread)?;
            let length = file.symlink_metadata().ok()?.len();
            Some((home.to_path_buf(), file, length))
        };
        // No home it leaves, or none of it there: the longest copy of Zero's, `to`'s on a tie, as Codex only appends to
        // one; none, the user's own Codex's (a thread taken in, which the user may go on with apart).
        let homes = std::iter::once(to.to_path_buf()).chain(self.codex_homes().into_iter().filter(|home| home != to));
        let longest = || homes.filter_map(|home| found(&home)).reduce(|best, next| if next.2 > best.2 { next } else { best });
        let user = || found(&self.codex.lock().unwrap().clone());
        let Some((source, file, _)) = from.filter(|from| *from != to).and_then(found).or_else(longest).or_else(user) else {
            return Err("Codex kept this conversation on no account, so it can't go on: start a new task".into());
        };
        if source == to {
            return Ok(());
        }
        let rest = file.strip_prefix(&source).map_err(|e| e.to_string())?;
        copy_plain(&file, to, rest).map_err(|e| format!("Couldn't take the Codex thread along: {e}"))
    }

    /// Every Codex home of Zero's a thread may be in: each account's, in each mode.
    fn codex_homes(&self) -> Vec<PathBuf> {
        let accounts = |folder: &str| std::fs::read_dir(self.home.join(folder)).into_iter().flatten().flatten().map(|e| e.path());
        let modes = accounts("codex-homes").flat_map(|account| [account.join(CODEX_AUTO), account.join(CODEX_UNRESTRICTED)]);
        modes.chain(accounts(CODEX_FULL)).collect()
    }

    /// MCP servers' sign-ins (their OAuth), which Claude Code keeps in each folder's Keychain item, made every Claude
    /// account's: each server's latest (the one expiring last, as Claude Code refreshed it in whichever folder) kept by
    /// Zero, and given to `into`'s item (a folder whose task is starting) if it has an older one or none. Only a
    /// folder signed in (one with an item) is given any, and only while no Claude runs in it: Claude Code rewrites the
    /// item as it renews the account's sign-in, rotating its refresh token, and a write at the same time would lose
    /// that. A folder in use gets them at its next start with none. What's written is the item as read just before,
    /// with only the servers' sign-ins added or renewed changed. Zero never calls a server: Claude Code signs in and
    /// refreshes, Zero copies what it kept.
    pub fn share_mcp_sign_ins(&self, into: Option<&Path>) {
        self.share_mcp_sign_ins_but(into, &[])
    }

    fn share_mcp_sign_ins_but(&self, into: Option<&Path>, given: &[&str]) {
        let Some(store) = self.store.lock().unwrap().clone() else { return };
        let read = self.secrets.lock().unwrap().clone();
        let user = claude_user();
        let item = |service: &str| read(service, &user).and_then(|v| serde_json::from_str::<serde_json::Value>(&v).ok());
        let (names, folders): (Vec<String>, Vec<PathBuf>) = {
            let kept = self.kept.lock().unwrap();
            let folders = kept.signins.iter().filter(|s| s.kind == Kind::ClaudeHome && !s.pending);
            (kept.mcp.iter().cloned().collect(), folders.map(|s| self.home.join("claude-homes").join(&s.id)).collect())
        };
        let mut latest: serde_json::Map<String, serde_json::Value> = names
            .iter()
            .filter_map(|name| {
                read(KEYCHAIN, &format!("{MCP_SIGN_IN}{name}")).and_then(|v| serde_json::from_str(&v).ok()).map(|e| (name.clone(), e))
            })
            .collect();
        let zeros = latest.clone();
        let own = self.claude.lock().unwrap().clone();
        let user_home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".claude");
        let own = (own != user_home).then_some(own);
        // A copy a linked Mac gave (an expiry and nothing to renew it) is never kept as Zero's: it'd outlive the link.
        let copy = |entry: &serde_json::Value| !entry["refreshToken"].is_string() && !entry["expiresAt"].is_null();
        for service in std::iter::once(claude_keychain(own.as_deref())).chain(folders.iter().map(|f| claude_keychain(Some(f)))) {
            for (name, entry) in item(&service).and_then(|i| i["mcpOAuth"].as_object().cloned()).unwrap_or_default() {
                if !copy(&entry) && later(&entry, latest.get(&name)) {
                    latest.insert(name, entry);
                }
            }
        }
        let mut kept_names = false;
        for (name, entry) in &latest {
            if zeros.get(name) != Some(entry) && store(KEYCHAIN, &format!("{MCP_SIGN_IN}{name}"), Some(&entry.to_string())).is_ok() {
                kept_names |= self.kept.lock().unwrap().mcp.insert(name.clone());
            }
        }
        if kept_names {
            let _ = self.persist(&self.kept.lock().unwrap());
        }
        // The linked Macs' copies (`take_mcp`), for a folder whose Claude Code reads its Keychain item: each where no
        // sign-in of this machine's own (a refresh token) is there. Never kept as Zero's: they're given, not given on.
        let copies: Vec<serde_json::Map<String, serde_json::Value>> = self.mcp_given.lock().unwrap().values().cloned().collect();
        for (name, entry) in copies.into_iter().flatten() {
            if latest.get(&name).is_none_or(|e| !e["refreshToken"].is_string()) && later(&entry, latest.get(&name)) {
                latest.insert(name, entry);
            }
        }
        let Some(folder) = into else { return };
        // ponytail: a Claude started in the folder between this look and the write below (milliseconds) isn't seen.
        if (self.in_use.lock().unwrap())(folder) {
            return;
        }
        let service = claude_keychain(Some(folder));
        let Some(text) = read(&service, &user) else { return };
        let Ok(theirs) = serde_json::from_str::<serde_json::Value>(&text) else { return };
        // An entry's name is "<server>|<hash>".
        let zeros_own = |name: &str| given.contains(&name.split('|').next().unwrap_or_default());
        // A copy (no refresh token) never goes over the folder's own sign-in, which its Claude Code renews.
        let over_own = |entry: &serde_json::Value, name: &String| {
            !entry["refreshToken"].is_string() && theirs["mcpOAuth"][name.as_str()]["refreshToken"].is_string()
        };
        let mut renewed: Vec<(String, serde_json::Value)> = latest
            .into_iter()
            .filter(|(name, entry)| !zeros_own(name) && later(entry, theirs["mcpOAuth"].get(name)) && !over_own(entry, name))
            .collect();
        // The item goes on one line of `security -i`: as many as fit, the servers used last first (Claude Code renews
        // a server's sign-in as it uses it, so the latest to expire); the rest wait for the folder's next start.
        renewed.sort_by_key(|(_, entry)| std::cmp::Reverse(entry["expiresAt"].as_i64().unwrap_or(0)));
        let (mut taken, mut left, mut written) = (vec![], vec![], None);
        for (name, entry) in renewed {
            taken.push((name.clone(), entry.to_string()));
            match with_servers(&text, &taken).filter(|item| crate::mcp_servers::fits_keychain(&service, &user, item)) {
                Some(item) => written = Some(item),
                None => {
                    taken.pop();
                    left.push(name)
                }
            }
        }
        if !left.is_empty() {
            eprintln!("zerod: {} has no room for {} on a line of `security -i`: left for its next start", folder.display(), left.join(", "))
        }
        let Some(written) = written else { return };
        if let Err(error) = store(&service, &user, Some(&written)) {
            eprintln!("zerod: couldn't give a Claude folder its MCP sign-ins: {error}")
        }
    }

    /// A Claude Code token signed in again in a folder of its own (`account`, as Claude Code said who signed in there):
    /// the same id, so tasks set to it carry on and its activity and usage stay; the token goes from the Keychain.
    pub fn switched_to_folder(&self, id: &str, account: crate::codex_login::Account) -> Result<SignIn, String> {
        let mut signin = self.get(id).ok_or_else(|| format!("No sign-in {id}"))?;
        signin.kind = Kind::ClaudeHome;
        signin.label = account.email.unwrap_or(signin.label);
        signin.plan = account.plan.or(signin.plan);
        let saved = self.save(signin)?;
        if let Some(store) = self.store.lock().unwrap().clone() {
            store(KEYCHAIN, id, None)?
        }
        Ok(saved)
    }

    fn persist(&self, kept: &Kept) -> Result<(), String> {
        if self.unreadable {
            return Err(format!("{} didn't read as sign-ins, so nothing is saved over it", self.file.display()));
        }
        let data = serde_json::to_vec_pretty(kept).map_err(|e| e.to_string())?;
        if let Some(parent) = self.file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?
        }
        write_private(&self.file, &data)
    }
}

/// A sign-in's id as zerod makes one (`ask::new_id`) or Zero.app did (a UUID): letters, digits, - and _. It names the
/// account's folders, which `delete` removes, so no other id is taken: none reaches a folder elsewhere.
/// When a JWT ends (its `exp`, Unix seconds), read without checking it: only to know when to renew.
fn jwt_expiry(token: &str) -> Option<i64> {
    let payload = token.split('.').nth(1)?;
    let standard: String = payload
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    let padded = format!("{standard}{}", "=".repeat((4 - standard.len() % 4) % 4));
    let claims: serde_json::Value = serde_json::from_slice(&crate::images::unbase64(&padded)?).ok()?;
    claims["exp"].as_i64()
}

/// A change stamped further ahead of this machine's clock than a clock's skew (five minutes): refused, as it would win
/// every later exchange for that sign-in.
fn ahead(at: i64) -> bool {
    at > crate::now_ms() + 5 * 60_000
}

/// A Claude login without what renews it (its refresh token and that token's expiry): what another machine is given.
fn access_alone(login: &serde_json::Value) -> serde_json::Value {
    let mut login = login.clone();
    if let Some(fields) = login.as_object_mut() {
        fields.remove("refreshToken");
        fields.remove("refreshTokenExpiresAt");
    }
    login
}

/// A Claude login with an access token to use: Claude Code empties it at the login's end.
fn usable(login: &serde_json::Value) -> bool {
    login["accessToken"].as_str().is_some_and(|token| !token.is_empty())
}

/// Whether a Claude login has reached its fixed end (about 30 days after its /login): Claude Code marked it
/// (`loginEnded`), or its refresh token's end has passed. It is never renewed again: only a new /login mends it.
pub fn login_ended(login: &serde_json::Value) -> bool {
    let marked = !login["loginEnded"].is_null() && login["loginEnded"] != false && login["loginEnded"] != "";
    marked || login["refreshTokenExpiresAt"].as_i64().is_some_and(|at| at > 0 && at <= crate::now_ms())
}

/// A login its CLI refreshes with a single-use token, kept whole on every linked machine under a lease (lease.rs).
fn rotating(signin: &SignIn) -> bool {
    !signin.pending && matches!((signin.cli, signin.kind), (Provider::Claude, Kind::ClaudeHome) | (Provider::Codex, Kind::CodexHome))
}

/// Where a rotating login's whole value is kept, beside its sign-in's own (KEYCHAIN).
fn whole_account(id: &str) -> String {
    format!("login-{id}")
}

/// Its refresh token, if it has one.
fn refresh_of(cli: Provider, login: &serde_json::Value) -> Option<&str> {
    let token = if cli == Provider::Codex { &login["tokens"]["refresh_token"] } else { &login["refreshToken"] };
    token.as_str().filter(|t| !t.is_empty())
}

fn access_of(cli: Provider, login: &serde_json::Value) -> &serde_json::Value {
    if cli == Provider::Codex { &login["tokens"]["access_token"] } else { &login["accessToken"] }
}

/// When its access token ends (ms).
fn ends_of(cli: Provider, login: &serde_json::Value) -> Option<i64> {
    match cli {
        Provider::Codex => jwt_expiry(login["tokens"]["access_token"].as_str()?).map(|at| at * 1000),
        _ => login["expiresAt"].as_i64(),
    }
}

/// The login with its access token alone, as a machine not holding its lease has it. Codex refuses an auth.json
/// without the field, so it's empty there, and its last refresh is now: Codex doesn't try one with nothing to try.
fn stripped(cli: Provider, login: &serde_json::Value) -> serde_json::Value {
    if cli != Provider::Codex {
        return access_alone(login);
    }
    let mut login = login.clone();
    if login["tokens"].is_object() {
        login["tokens"]["refresh_token"] = "".into();
        login["last_refresh"] = crate::ask::Time::now().iso().into();
    }
    login
}

/// Which tokens a folder has: a hash of its access and refresh tokens, never the tokens.
fn fingerprint(cli: Provider, login: &serde_json::Value) -> String {
    let both = format!("{}\n{}", access_of(cli, login), refresh_of(cli, login).unwrap_or_default());
    crate::integrations::sha256(both.as_bytes())[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// A sign-in that is a value alone (a Claude Code token, an API key): the same value works on every machine at once,
/// so linked machines each keep a copy. A login its CLI refreshes isn't: its refresh token is spent by one use.
pub fn shared_kind(signin: &SignIn) -> bool {
    !signin.pending && matches!(signin.kind, Kind::Token | Kind::ApiKey) && signin.cli != Provider::Codex
}

fn own_id(id: &str) -> Result<(), String> {
    match !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        true => Ok(()),
        false => Err(format!("Not a sign-in's id: {id:?}")),
    }
}

/// Sign-ins' values in `file` (0600) by account, as the Keychain would keep them under KEYCHAIN: reading and writing
/// Zero's own; any other item (a Claude folder's) is none, and refused.
fn values_in(file: PathBuf) -> (Secrets, Store) {
    let file = Arc::new((file, Mutex::new(())));
    let all = |file: &Path| -> serde_json::Map<String, serde_json::Value> {
        std::fs::read(file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()
    };
    let reading = file.clone();
    let read: Secrets = Arc::new(move |service, account| {
        let _held = reading.1.lock().unwrap();
        (service == KEYCHAIN).then(|| all(&reading.0).get(account).and_then(|v| v.as_str()).map(String::from)).flatten()
    });
    let write: Store = Arc::new(move |service, account, value| {
        if service != KEYCHAIN {
            return Err(format!("{service} isn't kept here: this zerod has no Keychain"));
        }
        let _held = file.1.lock().unwrap();
        let mut values = all(&file.0);
        match value {
            Some(value) => values.insert(account.into(), value.into()),
            None => values.remove(account),
        };
        // Made 0600 as it's created, never readable by others for a moment.
        crate::integrations::write_private(&file.0, &serde_json::to_vec(&values).map_err(|e| e.to_string())?)
    });
    (read, write)
}

/// When to read an account's usage again, after a read at `now`: `read` what it gave, or None when it failed, the
/// `failures`th time running. A quarter of an hour on, or just after a window resets if sooner (a limit's end seen at
/// once); a failing read less and less often, half an hour apart at most, so a provider that's down isn't hammered.
pub fn next_read(now: i64, read: Option<&crate::model::Usage>, failures: u32) -> i64 {
    let Some(usage) = read else { return now + (60i64 << failures.saturating_sub(1).min(5)).min(30 * 60) };
    let limit = usage.resets_at.filter(|_| usage.limited);
    usage.windows.iter().filter_map(|w| w.resets_at).chain(limit).filter(|at| *at > now).map(|at| at + 30).fold(now + 15 * 60, i64::min)
}

/// Claude Code's Keychain item for a folder (its CLAUDE_CONFIG_DIR; none, the user's own), where it keeps the
/// account's sign-in and its MCP servers' (`mcpOAuth`) as one JSON: its name and a hash of the folder's path.
pub fn claude_keychain(folder: Option<&Path>) -> String {
    match folder {
        None => "Claude Code-credentials".into(),
        Some(folder) => {
            let hash = crate::integrations::sha256(folder.to_string_lossy().as_bytes());
            format!("Claude Code-credentials-{}", hash[..4].iter().map(|b| format!("{b:02x}")).collect::<String>())
        }
    }
}

/// The Keychain account Claude Code keeps its items under: the user's name, as it reads it.
pub fn claude_user() -> String {
    let user = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_default();
    let fits = !user.is_empty() && user.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if fits { user } else { "claude-code-user".into() }
}

/// Whether a Claude Code folder has a process running in it: one whose environment has CLAUDE_CONFIG_DIR set to it (a
/// task's Claude, one the user started there, an MCP server either started). `ps` reads the environment of the user's
/// own processes (not Apple's own programs', which Claude Code isn't). Unsure (`ps` failed) is in use.
/// Windows: no other process's environment to read without debug rights, so unsure: in use.
#[cfg(windows)]
pub fn folder_in_use(_: &Path) -> bool {
    true
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn folder_in_use(folder: &Path) -> bool {
    let wanted = format!("CLAUDE_CONFIG_DIR={}", folder.to_string_lossy());
    crate::uses::all_pids().into_iter().any(|pid| crate::uses::arguments(pid).is_some_and(|(_, env)| env.contains(&wanted)))
}

#[cfg(target_os = "macos")]
pub fn folder_in_use(folder: &Path) -> bool {
    // One listing for every folder looked at together: a resume looks at each Claude folder in turn, and each ran `ps`
    // over every process and its environment, waited for where it was asked. ponytail: up to 250 ms old, so a process
    // started that recently isn't seen; the look was already a moment's (share_mcp_sign_ins_but).
    static LISTED: Mutex<Option<(std::time::Instant, Arc<String>)>> = Mutex::new(None);
    let listed = {
        let mut kept = LISTED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match kept.as_ref().filter(|(at, _)| at.elapsed() < std::time::Duration::from_millis(250)) {
            Some((_, listed)) => listed.clone(),
            None => {
                let Ok(output) = std::process::Command::new("/bin/ps").args(["-axE", "-ww", "-o", "command="]).output() else {
                    return true;
                };
                if !output.status.success() {
                    return true;
                }
                let listed = Arc::new(String::from_utf8_lossy(&output.stdout).into_owned());
                *kept = Some((std::time::Instant::now(), listed.clone()));
                listed
            }
        }
    };
    let wanted = format!("CLAUDE_CONFIG_DIR={}", folder.to_string_lossy());
    listed.lines().any(|line| {
        line.match_indices(&wanted).any(|(at, _)| {
            let after = &line[at + wanted.len()..];
            line[..at].ends_with(' ') && (after.is_empty() || after.starts_with(' '))
        })
    })
}

/// A folder's item (Claude Code's JSON, as read) with `servers`' sign-ins (name, JSON) put in its `mcpOAuth`: each
/// replacing the one there by that name, or added after them. Every other byte as it was.
fn with_servers(item: &str, servers: &[(String, String)]) -> Option<String> {
    let span = |raw: &serde_json::value::RawValue, within: &str| {
        let start = raw.get().as_ptr() as usize - within.as_ptr() as usize;
        start..start + raw.get().len()
    };
    let top = members(item)?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = vec![];
    let pair = |name: &str, entry: &str| format!("{}:{entry}", serde_json::Value::from(name));
    match top.iter().find(|(name, _)| name == "mcpOAuth") {
        Some((_, raw)) => {
            let at = span(raw, item);
            let inner = members(raw.get())?;
            let mut added = vec![];
            for (name, entry) in servers {
                match inner.iter().find(|(n, _)| n == name) {
                    Some((_, old)) => {
                        let old = span(old, raw.get());
                        edits.push((at.start + old.start..at.start + old.end, entry.clone()))
                    }
                    None => added.push(pair(name, entry)),
                }
            }
            if !added.is_empty() {
                let close = at.start + raw.get().rfind('}')?;
                let comma = if inner.is_empty() { "" } else { "," };
                edits.push((close..close, format!("{comma}{}", added.join(","))))
            }
        }
        None => {
            let close = item.rfind('}')?;
            let comma = if top.is_empty() { "" } else { "," };
            let all: Vec<String> = servers.iter().map(|(name, entry)| pair(name, entry)).collect();
            edits.push((close..close, format!("{comma}\"mcpOAuth\":{{{}}}", all.join(","))))
        }
    }
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut written = item.to_string();
    for (range, text) in edits {
        written.replace_range(range, &text)
    }
    serde_json::from_str::<serde_json::Value>(&written).ok().map(|_| written)
}

/// A JSON object's members in order, each value as its own text within `json`.
fn members(json: &str) -> Option<Vec<(String, &serde_json::value::RawValue)>> {
    struct Members;
    impl<'de> serde::de::Visitor<'de> for Members {
        type Value = Vec<(String, &'de serde_json::value::RawValue)>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an object")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut all = vec![];
            while let Some(member) = map.next_entry()? {
                all.push(member)
            }
            Ok(all)
        }
    }
    serde::Deserializer::deserialize_map(&mut serde_json::Deserializer::from_str(json), Members).ok()
}

/// Whether what a CLI said ends a turn it finished: Claude Code's result, Codex's turn completed, an ACP prompt's
/// answer (OpenCode) ending its turn. One that failed, or was stopped, isn't.
fn finished(said: &serde_json::Value) -> bool {
    (said["type"] == "result" && said["subtype"] == "success" && said["is_error"] != true)
        || (said["method"] == "turn/completed" && said["params"]["turn"]["status"] == "completed")
        || said["result"]["stopReason"] == "end_turn"
}

/// Whether an MCP server's sign-in is a later one than `than`: one that signs in at all, expiring later (a refresh), or
/// able to refresh where the other isn't.
fn later(entry: &serde_json::Value, than: Option<&serde_json::Value>) -> bool {
    let usable = |e: &serde_json::Value| e["accessToken"].is_string() || e["refreshToken"].is_string();
    let rank = |e: &serde_json::Value| (e["expiresAt"].as_i64().unwrap_or(0), e["refreshToken"].is_string());
    usable(entry) && than.is_none_or(|than| !usable(than) || rank(entry) > rank(than))
}

/// Whether a Claude item holds an MCP server's sign-in its CLI renews (a refresh token) that ends within 15 minutes or
/// has ended: renewed, it's read again. ponytail: one ended and never used again has it read at every usage read (15
/// minutes apart); bound it by how long ago it ended if that shows.
fn mcp_renewing(item: Option<&str>) -> bool {
    let Some(item) = item.and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok()) else { return false };
    let soon = crate::now_ms() + 15 * 60_000;
    item["mcpOAuth"]
        .as_object()
        .into_iter()
        .flatten()
        .any(|(_, e)| e["refreshToken"].as_str().is_some_and(|t| !t.is_empty()) && e["expiresAt"].as_i64().is_some_and(|at| at < soon))
}

/// `given` (MCP servers' sign-ins, by Claude Code's name for each) written into `folder`'s `.credentials.json`: each
/// it lacks, has older, or has otherwise when it never runs out, but never over one with a refresh token (the folder's
/// own); and each of `gone` (as given before) taken out where the folder still has that copy. Only a file that's there
/// (a folder signed in). Whether it changed.
fn give_mcp(folder: &Path, given: &serde_json::Map<String, serde_json::Value>, gone: &[(&String, &serde_json::Value)]) -> bool {
    let file = folder.join(".credentials.json");
    let Some(mut item) = std::fs::read(&file).ok().and_then(|d| serde_json::from_slice::<serde_json::Value>(&d).ok()) else { return false };
    if !item.is_object() {
        return false;
    }
    if !item["mcpOAuth"].is_object() {
        item["mcpOAuth"] = serde_json::json!({});
    }
    let Some(servers) = item["mcpOAuth"].as_object_mut() else { return false };
    let own = |e: &serde_json::Value| e["refreshToken"].as_str().is_some_and(|t| !t.is_empty());
    let mut changed = false;
    for (name, entry) in gone {
        if servers.get(*name) == Some(*entry) {
            servers.remove(*name);
            changed = true;
        }
    }
    for (name, entry) in given {
        let ours = servers.get(name);
        if ours.is_some_and(own) || ours == Some(entry) {
            continue;
        }
        if ours.is_none() || entry["expiresAt"].is_null() || later(entry, ours) {
            servers.insert(name.clone(), entry.clone());
            changed = true;
        }
    }
    changed && crate::integrations::write_private(&file, item.to_string().as_bytes()).is_ok()
}

/// Every file under `from` copied to the same place under `to`, but where `to` has one: never overwritten. Links skipped.
pub(crate) fn merge_into(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)?.flatten() {
        let (kind, target) = (entry.file_type()?, to.join(entry.file_name()));
        if kind.is_dir() {
            merge_into(&entry.path(), &target)?;
        } else if kind.is_file() && target.symlink_metadata().is_err() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Written for the user alone to read.
fn write_private(path: &Path, data: &[u8]) -> Result<(), String> {
    std::fs::write(path, data).map_err(|e| e.to_string())?;
    let _ = crate::sys::set_mode(path, 0o600);
    Ok(())
}

/// A CLI as the file names it: "claude", "codex", "opencode".
pub(crate) fn name(cli: Provider) -> String {
    format!("{cli:?}").to_lowercase()
}

/// Whether a CLI's error says the account can't use the model asked for (no access, or none by that name for it), not
/// that the model is busy, nor that a limit stops it until a reset (kept as a limit, never for good): the CLIs say so
/// in words, not codes.
pub fn refuses_model(message: &str) -> bool {
    let text = message.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| text.contains(w));
    crate::model::FailureKind::of(message) != crate::model::FailureKind::Limit
        && text.contains("model")
        && any(&[
            "may not have access",
            "do not have access",
            "does not have access",
            "don't have access",
            "not supported when using",
            "model_not_found",
            "may not exist",
            "does not exist",
        ])
}
