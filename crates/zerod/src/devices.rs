//! Devices: other Zero installs (a Mac, an iPhone) the user paired with this one, each known by its public key and
//! given a level here. A device's link through the tunnel (tunnel.rs) is a connection bound to it by the key its
//! handshake proved (an older app binds one with `asDevice`); from then on every op on it is checked against LEVELS. Agents' own connections are never bound, so this leaves
//! them as they were. Kept in zerod's vault (vault.rs) with the integrations' tokens, never in a file any of the
//! user's processes can edit: an agent can't give a device of its own a level.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a device may do, each level all of the one before. `Never` is no device's: an op no level reaches.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    /// Sees tasks, conversations, the board and asks.
    Watch,
    /// Answers asks, approvals and questions; speaks to, starts, stops, pauses and archives tasks.
    Work,
    /// Changes settings, workspaces, permissions, MCP servers, connections and sign-ins (never reading one).
    Owner,
    Never,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Mac,
    Phone,
    /// A browser paired with the standalone's web UI (web.rs): a phone's grant, and in an isolated build SIGN_INS.
    Browser,
    /// Zero for Chrome's link build, paired with the standalone (tunnel.rs, its link on loopback): EXTENSION's ops alone,
    /// whatever its level.
    Extension,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// Its public key, base64: who it is.
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub level: Level,
    /// When it was added, in seconds since 1970.
    #[serde(default)]
    pub added_at: i64,
    /// A Mac's zerod: where it's reached, its relay and its id there (tunnel.rs), from its hello when it paired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    /// A phone or a browser in the iPhone app: where Apple's push reaches it, once it has said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push: Option<String>,
    /// The key its pushes' words are sealed for (X25519, base64), kept by the iPhone app for its Notify extension: a
    /// browser's own key never leaves WebKit. None: sealed for its own key (a phone).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A Mac: its addresses on the user's own networks, for the direct path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<String>,
    /// A Mac at Owner: this Mac's switch to share its setup with it (trustDevice). In effect only with `theirs` the same.
    #[serde(default)]
    pub trusted: bool,
    /// A Mac: its own level for this one and its own switch, as its last `peerHello` said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theirs: Option<Peer>,
    /// Joined with the account's Secret Key (join.rs): it knows the key, so it reads it again (account.rs accountKey),
    /// and once removed it could join again with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_key: bool,
    /// Read the Secret Key from this Mac (accountKey): once removed, it could join again with it until a new one is set.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_key: bool,
    /// A browser's passkey for Terminal (terminal.rs), once the user allowed it on that device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<crate::terminal::Passkey>,
    /// A Mac: how this one reaches it over SSH, set by the user here (`deviceSsh`), over what it says (`sshAddress`).
    /// This machine's alone: never told to another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<String>,
}

/// One Mac's view of another: the level it gives it and whether it trusts it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Peer {
    pub level: Level,
    pub trusted: bool,
}

impl Device {
    /// Its name as notes say it: a browser's with what it is there, as the pages name it, so Zero's page in a Chrome and
    /// Zero for Chrome there never read alike.
    pub fn named(&self) -> String {
        match self.kind {
            Kind::Browser => format!("{} (Zero's page)", self.name),
            Kind::Extension => format!("{} (Zero for Chrome)", self.name),
            Kind::Mac | Kind::Phone => self.name.clone(),
        }
    }

    /// Trust in effect: both switches on, Owner both ways.
    pub fn in_effect(&self) -> bool {
        // Paired zerod to zerod (`mac`), never a device that said it's a Mac.
        self.kind == Kind::Mac
            && self.mac.is_some()
            && self.trusted
            && self.level == Level::Owner
            && self.theirs == Some(Peer { level: Level::Owner, trusted: true })
    }
}

/// The devices, as the vault holds them; changed only once the vault has kept the change (Integrations).
pub struct Devices {
    list: Mutex<Vec<Device>>,
    /// Told of every change, so live connections take a new level, or close with their device gone.
    changed: tokio::sync::watch::Sender<()>,
    /// The network's phones served now (mesh/node.rs), by their mesh key: each a phone at Work, never saved. The
    /// membership is the grant, read as it is at each check.
    phones: Mutex<Option<tokio::sync::watch::Receiver<std::collections::BTreeSet<crate::mesh::Identity>>>>,
}

impl Devices {
    pub fn new(list: Vec<Device>) -> Devices {
        Devices { list: Mutex::new(list), changed: tokio::sync::watch::channel(()).0, phones: Mutex::default() }
    }

    /// The network's phones, from now on (mesh/phone.rs).
    pub fn follow_phones(&self, phones: tokio::sync::watch::Receiver<std::collections::BTreeSet<crate::mesh::Identity>>) {
        *self.phones.lock().unwrap() = Some(phones);
        self.touch()
    }

    /// Live connections check their device again: a phone the network no longer has closes.
    pub fn touch(&self) {
        self.changed.send_replace(());
    }

    fn member_phone(&self, key: &str) -> bool {
        let phones = self.phones.lock().unwrap();
        phones.as_ref().is_some_and(|phones| phones.borrow().iter().any(|p| crate::images::base64(&p.noise) == key))
    }

    pub fn list(&self) -> Vec<Device> {
        self.list.lock().unwrap().clone()
    }

    /// A device's level, by its key; none for a key that isn't one, or one at `never`. One level for every device
    /// (`reads_as`), whatever its row was saved with.
    pub fn level(&self, key: &str) -> Option<Level> {
        let list = self.list.lock().unwrap();
        let Some(device) = list.iter().find(|d| d.key == key) else {
            return self.member_phone(key).then_some(Level::Work);
        };
        Some(reads_as(device.kind, device.level)).filter(|level| *level != Level::Never)
    }

    pub fn kind(&self, key: &str) -> Option<Kind> {
        let kind = self.list.lock().unwrap().iter().find(|d| d.key == key).map(|d| d.kind);
        kind.or_else(|| self.member_phone(key).then_some(Kind::Phone))
    }

    /// Adds a device, or changes the name, kind and level of the one with its key (when it was added stays), once
    /// `keep` has kept the list it makes.
    pub fn save(&self, device: Device, keep: impl FnOnce(&[Device]) -> Result<(), String>) -> Result<Device, String> {
        Ok(self.save_all(vec![device], keep)?.remove(0))
    }

    /// The same for several at once: all of them kept, or none.
    pub fn save_all(&self, devices: Vec<Device>, keep: impl FnOnce(&[Device]) -> Result<(), String>) -> Result<Vec<Device>, String> {
        let mut list = self.list.lock().unwrap();
        let mut changed = list.clone();
        let mut saved = vec![];
        for mut device in devices {
            device.key = device.key.trim().to_string();
            device.name = device.name.trim().to_string();
            if device.key.is_empty() {
                return Err("A device needs its key".into());
            }
            if device.level == Level::Never {
                return Err("A device's level is watch, work or owner".into());
            }
            match changed.iter_mut().find(|d| d.key == device.key) {
                Some(kept) => {
                    // The app sets a name and a level: where the device is reached stays as the tunnel learnt it.
                    device.added_at = kept.added_at;
                    // What it knew is never unlearnt by a save (a rejoin under the same key, a rename): one that joined
                    // with the key and is saved without that mark has still read it.
                    device.read_key = kept.read_key || device.read_key || (kept.by_key && !device.by_key);
                    device.relay = device.relay.or(kept.relay.take());
                    device.mac = device.mac.or(kept.mac.take());
                    device.push = device.push.or(kept.push.take());
                    // Terminal's passkey is terminalAllow's and terminalForbid's to set (Integrations::change_device).
                    device.terminal = kept.terminal.take();
                    if device.addresses.is_empty() {
                        device.addresses = std::mem::take(&mut kept.addresses)
                    }
                    // Trust is trustDevice's to set, and their view peerHello's. A Mac below Owner loses it, so
                    // raising it again doesn't bring it back unasked.
                    device.trusted = kept.trusted && device.kind == Kind::Mac && device.level == Level::Owner;
                    device.theirs = kept.theirs;
                    *kept = device.clone()
                }
                None => {
                    (device.trusted, device.theirs) = (false, None);
                    // One a linked machine gave keeps when it was paired there (integrations.rs `take_devices`).
                    if device.added_at <= 0 {
                        device.added_at = crate::now();
                    }
                    changed.push(device.clone())
                }
            }
            saved.push(device)
        }
        keep(&changed)?;
        *list = changed;
        self.changed.send_modify(|_| {});
        Ok(saved)
    }

    /// One device changed by `change`, kept or not at all.
    pub fn change(
        &self, key: &str, change: impl FnOnce(&mut Device) -> Result<(), String>, keep: impl FnOnce(&[Device]) -> Result<(), String>,
    ) -> Result<Device, String> {
        let mut list = self.list.lock().unwrap();
        let mut changed = list.clone();
        let device = changed.iter_mut().find(|d| d.key == key).ok_or("No such device")?;
        change(device)?;
        let device = device.clone();
        keep(&changed)?;
        *list = changed;
        self.changed.send_modify(|_| {});
        Ok(device)
    }

    /// A new Secret Key kept, set by `setter`: every other device's marks of the old key go (that key admits no one now,
    /// so it neither reads the new one nor gives Allows by it); the setter knows the new one.
    pub fn renewed_key(&self, setter: &str, keep: impl FnOnce(&[Device]) -> Result<(), String>) -> Result<(), String> {
        let mut list = self.list.lock().unwrap();
        let mut changed = list.clone();
        for device in &mut changed {
            if device.key == setter {
                device.read_key = true;
            } else {
                (device.by_key, device.read_key) = (false, false);
            }
        }
        keep(&changed)?;
        *list = changed;
        self.changed.send_modify(|_| {});
        Ok(())
    }

    pub fn remove(&self, key: &str, keep: impl FnOnce(&[Device]) -> Result<(), String>) -> Result<(), String> {
        let mut list = self.list.lock().unwrap();
        let changed: Vec<Device> = list.iter().filter(|d| d.key != key).cloned().collect();
        if changed.len() == list.len() {
            return Err("No such device".into());
        }
        keep(&changed)?;
        *list = changed;
        self.changed.send_modify(|_| {});
        Ok(())
    }

    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<()> {
        self.changed.subscribe()
    }
}

/// Whether a device at `level` may make `op`: one not in LEVELS is refused, so a new op is safe until it's given one.
pub fn allows(level: Level, op: &str) -> bool {
    level != Never && LEVELS.iter().find(|(o, _)| *o == op).is_some_and(|(_, needs)| *needs != Never && *needs <= level)
}

/// What a phone makes beyond Work (the user, 2026-11-30): its accounts' use, the MCP servers listed (values hidden),
/// and a task's permissions, set or started with. Never settings, MCP writes, workspaces, sign-in writes, connections
/// or the network's.
pub const PHONE: [&str; 3] = ["signIns", "mcpServers", "setPermissions"];

/// What a browser makes beyond a phone, in an isolated build for now (the lead, 2026-12-01): signing an account in by
/// the CLI's own flow, the value staying on this machine, and renaming one (connection.rs: on the loopback bridge
/// only). Claude's /login is TYPED's: the loopback bridge's only.
pub const SIGN_INS: [&str; 8] =
    ["claudeToken", "codexSignIn", "codexSignInCallback", "signInCode", "deleteSignIn", "defaultSignIn", "renameSignIn", "signInAtLimit"];

/// The user's own ops a day of work needs, which a browser makes too in an isolated build (DIRECTION.md: there its
/// non-extractable key meets the bar): settings, workspaces, MCP servers, connections. Still refused to every
/// connection not bound to a device (agents' `zero`, the local socket: APP_ONLY), and to phones. Not a value typed in
/// the browser (a key in `saveSignIn`, a Slack token in `connectSlack`): those wait for sealing. With the Mac's
/// Settings and Accounts (job 16): usage, Git's lookups, an MCP server's sign-in link, a restart as the standalone was
/// started (`refused_args`); none carries a value typed in, nor answers one. And another browser added without a
/// restart, the browsers and phones paired, removing one (tunnel::browsers_pairing): never a Mac, nor the mesh. And
/// what only this Mac signs for the Zero account (account.rs): over the relay too, as nothing in them is typed.
pub const OWN_OPS: [&str; 38] = [
    "configure",
    // A machine's memory budget and where its heavy work goes (budget.rs).
    "setMachineLimits",
    // The Move button: a task to another machine (moving.rs).
    "move",
    "saveWorkspace",
    "deleteWorkspace",
    "reorderWorkspaces",
    "arrangeTasks",
    "saveMcpServer",
    "deleteMcpServer",
    "reloadMcpServer",
    "disconnectSlack",
    "refreshSlack",
    "connectLinear",
    "disconnectLinear",
    "readUsage",
    "readClaudeLogins",
    "accountActivity",
    "gitAccount",
    "gitCheck",
    "gitTokenStatus",
    "mcpSignIn",
    "restart",
    "pairBrowser",
    "pairExtension",
    "devices",
    "removeDevice",
    "renameDevice",
    // A linked Mac's SSH host, set here (Open in on its tasks).
    "deviceSsh",
    "accountStatement",
    "accountSecretKey",
    "accountKept",
    "accountKey",
    "storage",
    "worktrees",
    "tailscale",
    "tailscaleServe",
    "tailscaleStop",
    "tailscaleCode",
];

/// Why a device's op is refused for what it asks, whatever its grant, in an isolated build: a restart "fresh" leaves
/// for launchd, which has no standalone, so the standalone would end and no page could start it again. Zero itself is as
/// it was.
pub fn refused_args(op: &str, args: Option<&Value>) -> Option<&'static str> {
    let fresh = op == "restart" && args.is_some_and(|a| a["fresh"] == true);
    (fresh && crate::own::isolated()).then_some("A device restarts Zero as it was started, never fresh")
}

/// A task's folder read (files.rs): a browser at Work or above, in an isolated build only for now (the direction
/// task, 2026-12-01); LEVELS has them at Never, so no other build gives them.
pub const FILES: [&str; 8] = ["taskChanges", "fileDiff", "folder", "file", "watchFiles", "unwatchFiles", "commands", "files"];

/// What Zero for Chrome's link build makes (build-dev/web/remote-browser.md), and nothing else: attaching as the
/// browser tasks call and answering their calls, `hello` (its keepalive), the open tasks a tab can be given to (their
/// session and name alone), a tab given to one, and Stop on a task it drives. The last three are typed: zerod writes
/// the words a task is told. A copied Chrome profile is this device: it reads what tasks do in this browser and can
/// answer them falsely, but reads no conversation, answers no ask and changes nothing of the user's. `removeDevice` is
/// its Unpair: its own device alone (connection.rs). `browserOpenTabs`: how many tabs each task has open in it.
/// `browserLookOnlyOn`: its own Read only switch on, never off. `browserLinks`: its links into Zero's page.
pub const EXTENSION: [&str; 13] = [
    "browserAttach",
    "browserAnswer",
    "hello",
    "browserTasks",
    "browserGiveTab",
    "browserStop",
    "browserHeld",
    "browserHandBack",
    "extensionVersion",
    "removeDevice",
    "browserOpenTabs",
    "browserLookOnlyOn",
    "browserLinks",
];

/// `allows`, for a device of `kind`: a phone or a browser at Work or above has PHONE's ops too, a browser in an
/// isolated build SIGN_INS, OWN_OPS and FILES, and a linked standalone the FILES another Mac's are asked by (FORWARD:
/// its page reads this Mac's tasks' folders; it watches none).
pub fn grants(kind: Kind, level: Level, op: &str) -> bool {
    if kind == Kind::Extension {
        return level != Never && EXTENSION.contains(&op);
    }
    let beyond_work = level >= Work && level != Never;
    allows(level, op)
        // A linked Mac too: level with the others (`reads_as`), it has what a phone and a page have beyond Work.
        || (matches!(kind, Kind::Phone | Kind::Browser | Kind::Mac) && beyond_work && PHONE.contains(&op))
        || (kind == Kind::Browser
            && beyond_work
            && crate::own::isolated()
            && (SIGN_INS.contains(&op) || OWN_OPS.contains(&op) || FILES.contains(&op)))
        || (kind == Kind::Mac && beyond_work && crate::own::isolated() && FILES.contains(&op) && crate::federation::FORWARD.contains(&op))
        // Move on a task of its, from that Mac's page as a browser at Work makes it here (OWN_OPS): never an agent's
        // (sessions.rs), as it carries the task's folders and MCP values.
        || (kind == Kind::Mac && beyond_work && crate::own::isolated() && op == "move")
        // Continue in Terminal on a task here from a linked Mac, its terminal there over SSH: a Mac's alone, as it takes
        // the task off Zero for a script only an SSH login here runs.
        || (kind == Kind::Mac && beyond_work && op == "openTerminalThere")
}

/// The ops that carry a value typed in a browser's page: an API key (`saveSignIn`), a Slack token (`connectSlack`),
/// and Claude's /login (`claudeSignIn`, whose code is typed in too; Claude Code keeps the login on this machine).
/// A browser at Work makes them, on the standalone's own page or through the relay (the user, 2026-12-04: the
/// hosted console is no different): the value is sealed in Noise end to end, and the relay reads none of it. Never
/// from a phone or another Mac (`grants_on`, connection.rs).
pub const TYPED: [&str; 3] = ["saveSignIn", "connectSlack", "claudeSignIn"];

/// Linking another Mac from a browser, in an isolated build (tunnel::macs_pairing): a Mac's pair code, entering
/// another's, saying Pair beside the check code, and the pairings waiting on that. A paired browser's, on the
/// standalone's page on its own machine or through the relay.
pub const MAC_LINK: [&str; 4] = ["pairCode", "pairWith", "pairConfirm", "tunnel"];

/// Zero for Chrome's settings (blocked sites, dialogs), saved from the standalone's page, as Zero.app saves them on
/// the user's Mac: a browser's at Work, on the machine or through the relay (the user, 2026-12-04).
pub const PAGE_SETTINGS: [&str; 1] = ["saveBrowserSettings"];

/// Clearing what Zero keeps on disk and removing a worktree (storage.rs): the user's alone, in the standalone's page, on
/// the machine or through the relay. Never in LEVELS above Never, so no paired Mac or phone makes them at any level.
pub const PAGE_CLEARS: [&str; 2] = ["storageClear", "worktreeRemove"];

/// A terminal on this Mac (terminal.rs): a browser's at Work, in the standalone build alone (STANDALONE, not
/// `isolated`: Zero Dev is isolated too). Opened only from elsewhere (terminal::op). Never in LEVELS above Never, so no
/// phone, Mac or extension, and no other build, makes them at any level.
pub const TERMINAL: [&str; 10] = [
    "terminals",
    "terminalChallenge",
    "terminalAllow",
    "terminalApprove",
    "terminalForbid",
    "terminalOpen",
    "terminalInput",
    "terminalResize",
    "terminalAck",
    "terminalEnd",
];

/// One level (the user, 2026-12-05: "all browsers and devices should have the same permissions level, at least for
/// now"): what a saved level reads as wherever a permission is decided. Never stays none (a device removed or blocked);
/// every other row, of any kind, reads as Work. For a browser in an isolated build that is all the page on the
/// machine does, and no device is above the page: a linked Mac too, whatever it was saved at (Owner held `watch`, a
/// command run here as the user, which no page has). The row itself is never rewritten, and what links two Macs'
/// zerods in trust (`in_effect`, `trusted`) is no permission: it keeps reading the levels as saved.
pub fn reads_as(_kind: Kind, saved: Level) -> Level {
    if saved == Never { Never } else { Work }
}

/// Whether a device makes `op`: `grants`, and TYPED's, MAC_LINK's, PAGE_SETTINGS' and PAGE_CLEARS' for a browser at
/// Work in an isolated build, wherever it connects from: the page on the machine and one through the relay are the
/// same device with the same proof (its key), and do the same (the user, 2026-12-04).
pub fn grants_on(kind: Kind, level: Level, op: &str) -> bool {
    if kind == Kind::Browser && (TYPED.contains(&op) || MAC_LINK.contains(&op) || PAGE_SETTINGS.contains(&op) || PAGE_CLEARS.contains(&op))
    {
        return level >= Work && level != Never && crate::own::isolated();
    }
    // The standalone's alone: Zero Dev is isolated too, and its socket lets any process bind a paired browser's key.
    if TERMINAL.contains(&op) {
        return kind == Kind::Browser && level >= Work && level != Never && crate::own::STANDALONE;
    }
    grants(kind, level, op)
}

/// What a device is answered without what it may never read: the values of MCP servers' env vars and headers kept in
/// the file, in a list or save of them and in an agent's proposed server on its ask. A save given none keeps the
/// value it had (mcp_servers::save), so an owner can still change the rest. At watch, nor a run's output (`zero run`).
pub fn scrub_result(level: Level, op: &str, result: &mut Value) {
    match op {
        "mcpServers" => result.as_array_mut().into_iter().flatten().for_each(|server| hide_values(Some(server))),
        "saveMcpServer" => hide_values(Some(result)),
        "asks" => result.as_array_mut().into_iter().flatten().for_each(|ask| scrub_ask(level, ask)),
        _ => {}
    }
}

/// The same for what's pushed (server.rs's header): an ask and the asks; at watch, a run's output as it streams and
/// the command lines of what tasks left running (left.rs: a simulator's or container's name stays).
pub fn scrub_event(level: Level, message: &mut Value) {
    let event = message["event"].as_str().unwrap_or_default().to_string();
    match event.as_str() {
        "ask" => {
            if let Some(ask) = message.get_mut("ask") {
                scrub_ask(level, ask)
            }
        }
        "asks" => {
            if let Some(asks) = message.get_mut("asks") {
                scrub_result(level, "asks", asks)
            }
        }
        "output" if level == Watch => message["chunk"] = Value::from(""),
        "left" if level == Watch => {
            let tasks = message.get_mut("tasks").and_then(Value::as_object_mut).into_iter().flat_map(|t| t.values_mut());
            let things = tasks.filter_map(|t| t.get_mut("things").and_then(Value::as_array_mut)).flatten();
            things.filter(|thing| thing["kind"] == "process").for_each(|thing| thing["name"] = Value::from(""))
        }
        _ => {}
    }
}

fn scrub_ask(level: Level, ask: &mut Value) {
    hide_values(ask.get_mut("mcp"));
    if level == Watch && ask["kind"] == "run" && ask.get("output").is_some() {
        ask["output"] = Value::from("")
    }
}

fn hide_values(server: Option<&mut Value>) {
    let Some(server) = server else { return };
    for field in ["env", "headers"] {
        if let Some(values) = server.get_mut(field).and_then(Value::as_array_mut) {
            values.iter_mut().filter_map(Value::as_object_mut).for_each(|v| {
                v.insert("value".into(), Value::Null);
            })
        }
    }
}

use Level::{Never, Owner, Watch, Work};

/// What only another Mac's zerod asks, over its link to this one (tunnel::peer_op): no device's, and never the socket's.
pub const PEER_OPS: &[&str] = &[
    "peerHello",
    "peerSignIns",
    // An agent's commit there signed with this machine's agents' key (git.rs `sign_here`).
    "peerSign",
    "peerState",
    // One of the user's agent files, for a machine fetching it (agent_files.rs).
    "peerAgentFile",
    "peerPushToken",
    "peerMoveBegin",
    "peerMovePart",
    "peerMoveFinish",
    // A task's words for a task on the other machine, and its turn's end told back (federation.rs).
    "peerAgent",
    "peerEnded",
    // A lead there moved: its workers here report where it went.
    "peerLeadMoved",
    // What came of a run a task asked for on the other machine (`zero run --on`), back to it.
    "peerAnswer",
    "peerWithdraw",
    "peerAccount",
    // A browser here for a task there (server/browser.rs): the browsers it may use, a call in one, and the words its
    // task is told of it (a browser connected, a tab the user took over).
    "peerBrowsers",
    "peerBrowser",
    "peerBrowserTold",
    // A stream to a dev server here, for zero.test on the other machine (local_names.rs).
    "peerStream",
];

/// Every op zerod answers, and the level a device needs to make it. A test (devices.rs in the integration tests)
/// fails when an op is answered but missing here.
pub const LEVELS: &[(&str, Level)] = &[
    // Watch: reading tasks, their conversations, the board and the inbox, and what the app shows beside them. None of
    // these answers a secret: sign-ins are listed without their values, integrations without their tokens.
    ("hello", Watch),
    ("selfCheck", Watch),
    ("list", Watch),
    ("get", Watch),
    ("workers", Watch),
    ("result", Watch),
    ("wait", Watch),
    ("usage", Watch),
    ("board", Watch),
    ("locate", Watch),
    ("recent", Watch),
    ("items", Watch),
    ("window", Watch),
    ("outline", Watch),
    ("anchor", Watch),
    ("archived", Watch),
    ("restartStatus", Watch),
    ("rewindPreview", Watch),
    ("branchNow", Watch),
    ("subscribe", Watch),
    ("leave", Watch),
    ("unsubscribe", Watch),
    ("inbox", Watch),
    ("asks", Watch),
    ("workspaces", Watch),
    ("settings", Watch),
    ("claudeModels", Watch),
    ("integrations", Watch),
    ("linearTeams", Watch),
    ("following", Watch),
    ("watches", Watch),
    ("servers", Watch),
    // zero.test's CA certificate (public) and its ports, for `zero server setup`.
    ("serverCa", Watch),
    ("schedules", Watch),
    ("loops", Watch),
    ("loop", Watch),
    ("browsers", Watch),
    ("browserState", Watch),
    ("browserSettings", Watch),
    ("projectFolders", Watch),
    // A task's folder read: FILES, in an isolated build at Work (grants); none elsewhere.
    // A terminal on this Mac: TERMINAL, a browser's at Work in the standalone (grants_on); none elsewhere.
    ("terminals", Never),
    ("terminalChallenge", Never),
    ("terminalAllow", Never),
    ("terminalApprove", Never),
    ("terminalForbid", Never),
    ("terminalOpen", Never),
    ("terminalInput", Never),
    ("terminalResize", Never),
    ("terminalAck", Never),
    ("terminalEnd", Never),
    ("taskChanges", Never),
    ("fileDiff", Never),
    ("folder", Never),
    ("commands", Never),
    ("files", Never),
    ("file", Never),
    ("watchFiles", Never),
    ("unwatchFiles", Never),
    ("agentModels", Watch),
    // Seeing a task's reply on the device is the user seeing it.
    ("seen", Watch),
    // Work: answering asks, approvals and questions; speaking to and steering tasks; starting, stopping, pausing,
    // archiving them; and what the user keeps beside them (notes, Later, loops, follows, wake-ups). A start below owner
    // takes no permissions of its own, and an ask proposing an MCP server is left to an owner (connection.rs): both are
    // the owner's to set.
    // The names of the user's other running apps: not for a watch.
    ("memory", Work),
    ("choose", Work),
    ("answerAsk", Work),
    ("reply", Work),
    ("takeBack", Work),
    ("withdraw", Work),
    ("dismiss", Work),
    ("cancelRun", Work),
    // A run's sudo password, typed on its card.
    ("runPassword", Work),
    // A run's own helper asks it, by its token, on this machine's socket: never a device.
    ("askpass", Never),
    ("deliver", Work),
    ("message", Work),
    ("close", Work),
    ("switchModel", Work),
    ("decide", Work),
    ("answer", Work),
    ("send", Work),
    ("queue", Work),
    ("unqueue", Work),
    ("notify", Work),
    ("introduce", Work),
    ("start", Work),
    ("spawn", Work),
    ("adopt", Work),
    ("migrate", Work),
    ("detach", Work),
    ("setParent", Work),
    ("setCwd", Work),
    ("archive", Work),
    ("archiveTasks", Work),
    ("unarchive", Work),
    ("saveForLater", Work),
    ("resumeLater", Work),
    ("stopLeft", Work),
    ("release", Work),
    ("resume", Work),
    ("openTerminal", Work),
    ("openTargets", Work),
    ("openIn", Work),
    ("closeTerminal", Work),
    ("rewind", Work),
    ("unrewind", Work),
    ("branch", Work),
    ("switch", Work),
    ("interrupt", Work),
    ("stop", Work),
    ("restartAgent", Work),
    ("pause", Work),
    ("unpause", Work),
    ("label", Work),
    ("setAdvisor", Work),
    ("placeInWorkspace", Work),
    ("setStatus", Work),
    ("attr", Work),
    ("issue", Work),
    ("table", Work),
    ("place", Work),
    ("expect", Work),
    ("stopCommand", Work),
    ("unwatch", Work),
    ("remind", Work),
    ("schedule", Work),
    ("unschedule", Work),
    ("follow", Work),
    ("unfollow", Work),
    ("pad", Work),
    ("padPurge", Work),
    ("later", Work),
    // A dev server's log, and restarting or stopping one Zero runs for a task.
    ("serverLogs", Work),
    ("serverRestart", Work),
    ("serverStop", Work),
    ("saveLoop", Work),
    ("deleteLoop", Work),
    ("addProjectFolder", Work),
    // Folders' names under the user's home, for adding a project: Work, as it shows what's on the disk.
    ("browseFolders", Work),
    ("moveFolders", Work),
    // Another of its CLI's accounts for a task, between turns, as at a usage limit.
    ("switchAccount", Work),
    ("removeProjectFolder", Work),
    // Stopping an agent at the Mac's desktop is a safety stop, not driving it.
    ("desktopStop", Work),
    // Owner: Zero's setup. Settings, workspaces, task permissions, MCP servers (listed without their values),
    // connections, sign-ins (added, replaced, removed, the default chosen: never read), Chrome's setup, restarting zerod,
    // and running a command or reading a file of the device's choosing on the Mac (as MCP servers can).
    ("configure", Owner),
    // A machine's memory budget and where its heavy work goes (budget.rs): the user's, as settings are.
    ("setMachineLimits", Owner),
    ("machineLimits", Watch),
    // The line of heavy runs on this machine (heavy.rs).
    ("heavyQueue", Watch),
    ("setPermissions", Owner),
    // A task to another machine, with its folders and its MCP servers' values (moving.rs).
    ("move", Owner),
    ("mcpServers", Owner),
    ("saveMcpServer", Owner),
    ("deleteMcpServer", Owner),
    ("reloadMcpServer", Owner),
    ("mcpSignIn", Owner),
    ("saveWorkspace", Owner),
    ("deleteWorkspace", Owner),
    ("reorderWorkspaces", Owner),
    ("arrangeTasks", Owner),
    ("gitAccount", Owner),
    ("gitCheck", Owner),
    ("gitTokenStatus", Owner),
    ("signIns", Owner),
    ("accountActivity", Owner),
    ("readUsage", Owner),
    ("readClaudeLogins", Owner),
    ("saveSignIn", Owner),
    ("renameSignIn", Owner),
    ("signInAtLimit", Owner),
    ("codexSignIn", Owner),
    ("codexSignInCallback", Owner),
    ("claudeSignIn", Owner),
    ("claudeToken", Owner),
    ("signInCode", Owner),
    ("deleteSignIn", Owner),
    ("defaultSignIn", Owner),
    ("connectLinear", Owner),
    ("disconnectLinear", Owner),
    ("connectSlack", Owner),
    ("disconnectSlack", Owner),
    ("refreshSlack", Owner),
    ("saveBrowserSettings", Owner),
    ("browserSetup", Owner),
    ("checkSafari", Owner),
    ("openFirefox", Owner),
    ("firefox", Owner),
    ("restart", Owner),
    ("watch", Owner),
    // A dev server: a command of the device's choosing run on the Mac, or any port of the Mac's given a name.
    ("serverStart", Owner),
    // A place in the line of heavy runs (heavy.rs): a command of this machine's own `zero heavy`, as serverStart is.
    ("heavy", Owner),
    ("serverExpose", Owner),
    // A file of the device's choosing on the Mac, its lines told to a task the device reads.
    ("watchFile", Owner),
    // Never: devices are this Mac's to manage, and a connection is one device, said once. The rest are agents' and
    // Zero's own processes: a task's calls that drive the user's Chrome or desktop, or act with the user's Slack and
    // Linear tokens; an agent's own asks; Zero.app's and Chrome's ends of their links; and the agents' signing key,
    // read from a file on the Mac.
    ("asDevice", Never),
    ("devices", Never),
    ("saveDevice", Never),
    ("removeDevice", Never),
    ("renameDevice", Never),
    ("openTerminalThere", Never),
    ("deviceSsh", Never),
    ("adoptDevices", Never),
    ("adoptTunnel", Never),
    ("tunnel", Never),
    ("relayStatus", Watch),
    // The mesh's own (mesh/home.rs): a phone reaches it as a member, not through a Mac (wiring phase 8).
    ("mesh", Never),
    ("machines", Never),
    ("machineInvite", Never),
    ("machineTake", Never),
    ("machineConfirm", Never),
    ("machineRemove", Never),
    ("setRelay", Never),
    ("pairCode", Never),
    // A code for Zero for Mac's page (web::BrowserCodes): its own, on this Mac's socket; no device's.
    ("browserCode", Never),
    // `zero login`'s link (connection.rs): on this machine's sockets alone; a device pairs a browser with pairBrowser.
    ("login", Never),
    ("loginCode", Never),
    ("loginWait", Never),
    // A browser's link for another browser (tunnel::browsers_pairing): OWN_OPS's, in an isolated build only.
    ("pairBrowser", Never),
    // An extension's link (tunnel::browsers_pairing), and the extension's own ops (EXTENSION): no level's.
    ("pairExtension", Never),
    ("browserTasks", Never),
    ("browserGiveTab", Never),
    ("browserStop", Never),
    ("browserHeld", Never),
    ("browserHandBack", Never),
    ("browserOpenTabs", Never),
    ("browserLookOnlyOn", Never),
    ("browserLinks", Never),
    // The task page's strip: Stop, Take over and Hand back for the browser driving the task.
    ("browserControl", Work),
    // A task's browser picked from the page (browser_select's, for the user).
    ("browserPick", Work),
    // The link extension, as a file for a paired page to save (job 4), and its version for the extension.
    ("extensionZip", Watch),
    ("extensionVersion", Never),
    // The Zero account's signatures (account.rs): OWN_OPS's, in an isolated build only; no socket's.
    ("accountStatement", Never),
    ("accountSecretKey", Never),
    ("accountKept", Never),
    ("accountKey", Never),
    // Settings › Storage and Worktrees (storage.rs): read by a browser at Work (OWN_OPS), changed on the sealed page.
    ("storage", Never),
    ("worktrees", Never),
    ("storageClear", Never),
    // Zero's page over Tailscale (tailscale.rs): a browser at Work's (OWN_OPS), in an isolated build only; no socket's.
    ("tailscale", Never),
    ("tailscaleServe", Never),
    ("tailscaleStop", Never),
    ("tailscaleCode", Never),
    ("worktreeRemove", Never),
    ("pairWith", Never),
    ("pairConfirm", Never),
    ("push", Never),
    ("tellDevices", Never),
    ("appState", Never),
    ("presence", Never),
    ("trustDevice", Never),
    ("serveDevices", Never),
    ("deviceAnswer", Never),
    ("agentAsk", Never),
    ("create", Never),
    ("slack", Never),
    ("linear", Never),
    ("browserCall", Never),
    ("desktopCall", Never),
    ("browserAttach", Never),
    ("browserAnswer", Never),
    ("desktopAttach", Never),
    ("desktopAnswer", Never),
    ("zeroBrowser", Never),
    ("gitKey", Never),
    // An agent's commit signed (git.rs `sign_command`): its own machine's agents alone, never a device.
    ("gitSign", Never),
];

/// A device's name as zerod keeps it: plain text, its words one space apart, at most 64 characters. Control and
/// invisible format characters (a direction override, a zero width space) are dropped; nothing left is no name.
pub fn plain_name(text: &str) -> Option<String> {
    let hidden =
        |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let words = text.split(|c: char| c.is_whitespace() || hidden(c)).filter(|w| !w.is_empty());
    let name: String = words.collect::<Vec<_>>().join(" ").chars().take(64).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.to_string())
}
