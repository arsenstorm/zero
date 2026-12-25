//! Integrations: who gh is signed in as, and the Linear and Slack connections zerod makes in the browser (Linear) or
//! with a pasted token (Slack): what they are in linear.json and slack.json, their tokens in zerod's vault (vault.rs),
//! with the switches that let agents write through them. Following reads through them; Linear's team keys and Slack's
//! channels make issue keys and channels in messages links.

use crate::now;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::inbox::Fut;

mod mcp_oauth;
pub use mcp_oauth::McpToken;

/// Runs a command (argv, through the login shell where it needs one) with what to write to its stdin, and returns
/// what it printed. A seam so tests can answer for gh and curl.
pub trait Fetcher: Send + Sync {
    fn run(&self, argv: Vec<String>, stdin: Option<String>) -> Fut<'_, Result<String, String>>;
}

/// The real one: the command in the user's login environment, as agents run, given up on (and killed) after `timeout`
/// so a hung gh or curl can't hold anything up.
pub struct Commands {
    pub timeout: std::time::Duration,
}

impl Default for Commands {
    fn default() -> Self {
        Commands { timeout: std::time::Duration::from_secs(30) }
    }
}

impl Fetcher for Commands {
    fn run(&self, argv: Vec<String>, stdin: Option<String>) -> Fut<'_, Result<String, String>> {
        Box::pin(async move {
            let (program, arguments) = argv.split_first().ok_or("Nothing to run")?;
            let mut command = tokio::process::Command::new(program);
            command
                .args(arguments)
                .env_clear()
                .envs(crate::process::environment(std::env::vars(), "integrations"))
                .kill_on_drop(true)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            let mut child = command.spawn().map_err(|e| format!("{program} didn't start: {e}"))?;
            if let (Some(mut input), Some(text)) = (child.stdin.take(), stdin) {
                input.write_all(text.as_bytes()).await.map_err(|e| e.to_string())?
            }
            let output = tokio::time::timeout(self.timeout, child.wait_with_output())
                .await
                .map_err(|_| format!("{program} took too long"))?
                .map_err(|e| e.to_string())?;
            let printed = String::from_utf8_lossy(&output.stdout).to_string();
            if output.status.success() {
                Ok(printed)
            } else {
                let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
                Err(if why.is_empty() { printed } else { why })
            }
        })
    }
}

/// The inbox notice's title when the secrets couldn't be read.
pub const DAMAGED: &str = "Zero couldn't read its secrets";

/// The approvals agents' writes have used, in zerod's home.
const SPENT: &str = "spent-approvals.json";

/// Zero's Linear OAuth app (authorization code with PKCE: a public client id and no secret).
const LINEAR_CLIENT: &str = "6a5057347cad54818f0b528ee7763622";
const LINEAR_GRAPHQL: &str = "https://api.linear.app/graphql";
/// Where the repositories gh can see are kept (Integrations::github_repos): names only, no token.
const REPOS: &str = "github-repos.json";

/// The repositories gh can see, and when it said them (seconds).
#[derive(Serialize, Deserialize, Default, Clone)]
struct Repos {
    at: u64,
    names: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Account {
    name: String,
    url_key: String,
    /// The tokens: in the vault, never in linear.json.
    #[serde(default, skip_serializing)]
    access: String,
    #[serde(default, skip_serializing)]
    refresh: Option<String>,
    expires: i64,
    /// Its teams' keys ("ENG"), whose issue ids link to it.
    #[serde(default)]
    teams: Vec<String>,
}

/// A Slack workspace connected: a user token of Zero's own Slack app (made from the app's manifest, read-only scopes),
/// the team it is for, and the channels' ids by name (what Slack's app opens by). In slack.json, but for its token.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SlackTeam {
    pub id: String,
    pub name: String,
    pub domain: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SlackAccount {
    /// In the vault, never in slack.json.
    #[serde(default, skip_serializing)]
    token: String,
    team: SlackTeam,
    user_id: String,
    channels: BTreeMap<String, String>,
}

/// Whether the user lets agents write through the connections (`zero slack`, `zero linear`), each write still theirs
/// to approve. Set by the app alone (server.rs, APP_ONLY), kept in the vault.
#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Writes {
    #[serde(default)]
    pub slack_posts: bool,
    #[serde(default)]
    pub linear_changes: bool,
}

/// What the vault holds: Slack's tokens by team id, Linear's tokens, and the write switches.
#[derive(Serialize, Deserialize, Default)]
struct Secrets {
    #[serde(default)]
    slack: BTreeMap<String, String>,
    #[serde(default)]
    linear: Option<(String, Option<String>)>,
    /// Zero's sign-ins to MCP servers, by server id.
    #[serde(default)]
    mcp: BTreeMap<String, McpToken>,
    #[serde(default, flatten)]
    writes: Writes,
    /// When each value the linked Macs share changed (`carried`'s keys), in ms: the latest wins over a link.
    #[serde(default, rename = "tokenStamps")]
    stamps: BTreeMap<String, i64>,
    /// The devices paired with this Mac, and their levels (devices.rs).
    #[serde(default)]
    devices: Vec<crate::devices::Device>,
    /// The app's paired phones were taken in as devices (adopt_devices): done once, decided here.
    #[serde(default, rename = "devicesAdopted")]
    devices_adopted: bool,
    /// The browsers and phones removed here or on a linked machine, by key, and when (ms): none comes back from a
    /// machine that hasn't heard yet (`take_devices`).
    #[serde(default, rename = "devicesRemoved")]
    devices_removed: BTreeMap<String, i64>,
    /// The devices' tunnel's keys (tunnel.rs), handed over by the app once.
    #[serde(default)]
    tunnel: Option<crate::tunnel::Keys>,
    /// The user's rules for agents' runs (run_rules.rs): what runs without a card, and what is always asked.
    #[serde(default, rename = "runRules")]
    run_rules: crate::run_rules::RunRules,
}

pub struct Integrations {
    home: PathBuf,
    vault: crate::vault::Vault,
    writes: Mutex<Writes>,
    run_rules: Mutex<crate::run_rules::RunRules>,
    /// Held while the connections are written, so two changes can't each write the other's old tokens.
    saving: Mutex<()>,
    fetcher: Arc<dyn Fetcher>,
    linear: Mutex<Option<Account>>,
    /// Every Slack workspace connected, in the order connected.
    slack: Mutex<Vec<SlackAccount>>,
    /// Which workspace a channel or person (an id the connections don't list) turned out to be in.
    slack_homes: Mutex<std::collections::HashMap<String, String>>,
    port: Mutex<u16>,
    /// Approvals agents' writes were made with: each is for one call, kept in spent-approvals.json so a restart can't
    /// let one run twice.
    spent: Mutex<std::collections::HashSet<String>>,
    /// The Linear sign-in the listener waits for (its state and verifier), and whether one is listening.
    signing_in: Mutex<(Option<(String, String)>, bool)>,
    /// Who gh is signed in as, once it has said.
    github: Mutex<Option<String>>,
    /// The repositories gh can see, by name (REPOS), and when it was last asked for them and failed.
    github_repos: Mutex<(Repos, u64)>,
    mcp: Mutex<BTreeMap<String, McpToken>>,
    /// The servers whose last refresh failed without a refusal (mcp_oauth.rs): said once per outage.
    mcp_failing: Mutex<std::collections::HashSet<String>>,
    /// Kept in the vault with the tokens: changed through save_device and remove_device.
    pub devices: crate::devices::Devices,
    devices_adopted: std::sync::atomic::AtomicBool,
    /// Secrets' `devices_removed`.
    devices_removed: Mutex<BTreeMap<String, i64>>,
    /// Its keys kept in the vault with the rest: changed through adopt_tunnel and set_relay.
    pub tunnel: crate::tunnel::Tunnel,
    /// Zero's page over Tailscale (tailscale.rs), on the user's click.
    pub tailscale: crate::tailscale::Tailscale,
    /// Why the vault couldn't be read, if it couldn't: nothing is saved over it then.
    damaged: Option<String>,
    told_damaged: std::sync::atomic::AtomicBool,
    /// The state every machine shares (shared.rs): the connections' setup goes there as it changes, their tokens never.
    shared: std::sync::OnceLock<Arc<crate::shared::Shared>>,
    /// Bumped as a token or switch changes here: the links give them again (tunnel.rs `share_signins`).
    pub tokens_changed: tokio::sync::watch::Sender<u64>,
    /// The values the linked Macs share (`carried`) as last saved, and when each changed (Secrets' `stamps`).
    carried: Mutex<BTreeMap<String, Value>>,
    stamps: Mutex<BTreeMap<String, i64>>,
    /// Held while Linear's token is refreshed: two refreshes at once would spend one refresh token twice.
    refreshing: tokio::sync::Mutex<()>,
}

/// The connections' setup in the shared state: `slack/<team id>` a workspace, `linear` the Linear workspace. Their
/// tokens and the write switches stay in the vault and go over the links alone, beside the sign-ins (`shared_tokens`,
/// `take_tokens`), the latest change winning.
const SLACK: &str = "slack/";
const LINEAR: &str = "linear";
const WRITES: &str = "writes";
/// Zero's own MCP sign-ins' copies, by server id (mcp_oauth.rs `mcp_carried`).
pub(crate) const MCP: &str = "mcp/";

impl Integrations {
    /// With its tokens in a file of `home`'s own (secrets.json): a zerod on a home other than the user's.
    pub fn open(home: &Path, fetcher: Arc<dyn Fetcher>) -> Arc<Integrations> {
        Self::open_in(home, fetcher, crate::vault::Vault::File(home.join("secrets.json")))
    }

    /// Tokens left in linear.json or slack.json (by a zerod from before the vault) move into it.
    pub fn open_in(home: &Path, fetcher: Arc<dyn Fetcher>, vault: crate::vault::Vault) -> Arc<Integrations> {
        // Secrets there but unread are the user's devices, tunnel and tokens, not none: kept as they are, never saved
        // over (save_with), until fixed and zerod restarts. Only a missing vault is a first start. serde's message is
        // never kept, as it can quote a value, and a value here is a token.
        let (secrets, damaged): (Secrets, _) = match vault.read() {
            Ok(None) => Default::default(),
            Ok(Some(data)) => match serde_json::from_slice(&data) {
                Ok(secrets) => (secrets, None),
                Err(e) => (Secrets::default(), Some(format!("don't parse (line {}, column {})", e.line(), e.column()))),
            },
            Err(error) => (Secrets::default(), Some(format!("couldn't be read: {error}"))),
        };
        let damaged = damaged.map(|why| format!("Zero's secrets ({}) {why}", vault.place()));
        if let Some(why) = &damaged {
            eprintln!("zerod: {why}. Running without them, and saving nothing over them, until they're fixed and zerod restarts.")
        }
        let mut linear: Option<Account> = std::fs::read(home.join("linear.json")).ok().and_then(|data| serde_json::from_slice(&data).ok());
        // One workspace, as slack.json kept it before there could be several, or a list.
        let mut slack: Vec<SlackAccount> = std::fs::read(home.join("slack.json"))
            .ok()
            .and_then(|data| {
                serde_json::from_slice::<Vec<SlackAccount>>(&data)
                    .ok()
                    .or_else(|| serde_json::from_slice::<SlackAccount>(&data).ok().map(|one| vec![one]))
            })
            .unwrap_or_default();
        let left_in_files = slack.iter().any(|a| !a.token.is_empty()) || linear.as_ref().is_some_and(|a| !a.access.is_empty());
        for account in slack.iter_mut().filter(|a| a.token.is_empty()) {
            account.token = secrets.slack.get(&account.team.id).cloned().unwrap_or_default()
        }
        if let (Some(account), Some((access, refresh))) = (linear.as_mut().filter(|a| a.access.is_empty()), secrets.linear) {
            (account.access, account.refresh) = (access, refresh)
        }
        let integrations = Arc::new(Integrations {
            home: home.into(),
            vault,
            writes: Mutex::new(secrets.writes),
            run_rules: Mutex::new(secrets.run_rules),
            saving: Mutex::new(()),
            fetcher,
            linear: Mutex::new(linear),
            slack: Mutex::new(slack),
            slack_homes: Mutex::default(),
            spent: Mutex::new(std::fs::read(home.join(SPENT)).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()),
            port: Mutex::new(47615),
            signing_in: Mutex::new((None, false)),
            github: Mutex::new(None),
            github_repos: Mutex::new((
                std::fs::read(home.join(REPOS)).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default(),
                0,
            )),
            mcp: Mutex::new(secrets.mcp),
            mcp_failing: Mutex::default(),
            // A vault with devices already is past the app's phones being taken in.
            devices_adopted: (secrets.devices_adopted || !secrets.devices.is_empty()).into(),
            devices: crate::devices::Devices::new(secrets.devices),
            devices_removed: Mutex::new(secrets.devices_removed),
            tunnel: crate::tunnel::Tunnel::new(secrets.tunnel),
            tailscale: Default::default(),
            damaged,
            told_damaged: false.into(),
            shared: Default::default(),
            tokens_changed: tokio::sync::watch::channel(0).0,
            carried: Mutex::default(),
            stamps: Mutex::new(secrets.stamps),
            refreshing: Default::default(),
        });
        *integrations.carried.lock().unwrap() = integrations.carried();
        // Switches set before zerod shared them have no stamp: stamped older than any change made since, they still win
        // over a machine left at the default (stamp 0, never taken over its own).
        if integrations.writes() != Writes::default() {
            integrations.stamps.lock().unwrap().entry(WRITES.into()).or_insert(1);
        }
        if left_in_files && let Err(error) = integrations.save() {
            eprintln!("zerod: couldn't move the integrations' tokens out of their files: {error}")
        }
        integrations
    }

    /// Why the secrets couldn't be read, if they couldn't (open_in): zerod runs without them and saves none.
    pub fn damaged(&self) -> Option<&str> {
        self.damaged.as_deref()
    }

    /// The inbox told the secrets couldn't be read: once a start, however often it serves.
    pub fn tell_damaged(&self, inbox: &crate::inbox::Inbox) {
        let Some(why) = self.damaged() else { return };
        if self.told_damaged.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let agent = crate::ask::AgentIdentity { name: "Zero".into(), ..Default::default() };
        let mut notice = crate::ask::Ask::new(crate::ask::AskKind::Note, DAMAGED, agent, 0);
        notice.body = format!(
            "{why}. Zero runs without its devices, tunnel, connections and sign-ins, and saves nothing over them so they \
             aren't lost. Fix or restore them, then restart zerod."
        );
        inbox.create(notice, false);
    }

    /// Whether agents may write through the connections.
    pub fn writes(&self) -> Writes {
        *self.writes.lock().unwrap()
    }

    /// The write switches the app set (each, if given), kept in the vault.
    pub fn set_writes(&self, slack_posts: Option<bool>, linear_changes: Option<bool>) -> Result<(), String> {
        if slack_posts.is_none() && linear_changes.is_none() {
            return Ok(());
        }
        let _saving = self.saving.lock().unwrap();
        let mut writes = self.writes.lock().unwrap();
        writes.slack_posts = slack_posts.unwrap_or(writes.slack_posts);
        writes.linear_changes = linear_changes.unwrap_or(writes.linear_changes);
        drop(writes);
        self.save()
    }

    /// The user's rules for runs; none while the vault couldn't be read, as then the "always ask" floor is unknown.
    pub fn run_rules(&self) -> Option<crate::run_rules::RunRules> {
        self.damaged.is_none().then(|| self.run_rules.lock().unwrap().clone())
    }

    /// The user's rules for runs, as Zero's Settings sent them (APP_ONLY), kept in the vault.
    pub fn set_run_rules(&self, rules: crate::run_rules::RunRules) -> Result<(), String> {
        let rules = rules.checked()?;
        let _saving = self.saving.lock().unwrap();
        let was = std::mem::replace(&mut *self.run_rules.lock().unwrap(), rules);
        self.save().inspect_err(|_| *self.run_rules.lock().unwrap() = was)
    }

    /// A device added or changed, kept in the vault first.
    pub fn save_device(&self, device: crate::devices::Device) -> Result<crate::devices::Device, String> {
        let _saving = self.saving.lock().unwrap();
        self.devices.save(device, |devices| self.save_with(devices))
    }

    /// The app's paired phones, from before devices were zerod's, saved as given: once only, as the app's own record
    /// of them is anyone's to edit. Whether they were (false: adopted before, nothing saved).
    pub fn adopt_devices(&self, devices: Vec<crate::devices::Device>) -> Result<bool, String> {
        use std::sync::atomic::Ordering;
        let _saving = self.saving.lock().unwrap();
        if self.devices_adopted.swap(true, Ordering::SeqCst) {
            return Ok(false);
        }
        let saved = self.devices.save_all(devices, |devices| self.save_with(devices));
        if let Err(error) = saved {
            self.devices_adopted.store(false, Ordering::SeqCst);
            return Err(error);
        }
        Ok(true)
    }

    /// The app's tunnel, once: its keys, and its phones' push tokens (by device key) onto zerod's devices. Whether it
    /// was taken (false: zerod has its own already, kept).
    pub fn adopt_tunnel(&self, keys: crate::tunnel::Keys, pushes: Vec<(String, String)>) -> Result<bool, String> {
        let _saving = self.saving.lock().unwrap();
        if self.tunnel.keys().is_some() {
            return Ok(false);
        }
        let mut devices = self.devices.list();
        for device in devices.iter_mut() {
            if let Some((_, push)) = pushes.iter().find(|(key, _)| *key == device.key) {
                device.push = Some(push.clone())
            }
        }
        self.tunnel.set_keys(Some(keys));
        if let Err(error) = self.devices.save_all(devices, |devices| self.save_with(devices)) {
            self.tunnel.set_keys(None);
            return Err(error);
        }
        Ok(true)
    }

    /// The relay the tunnel uses (empty: none, devices reach this Mac only straight).
    pub fn set_relay(&self, relay: &str) -> Result<(), String> {
        let _saving = self.saving.lock().unwrap();
        let mut keys = self.tunnel.keys().ok_or("Zero's tunnel isn't set up on this Mac yet")?;
        let before = keys.clone();
        keys.relay = relay.into();
        self.tunnel.set_keys(Some(keys));
        self.save().inspect_err(|_| self.tunnel.set_keys(Some(before)))
    }

    /// A command run as the integrations run theirs (curl, with its config on stdin).
    pub async fn fetch(&self, argv: Vec<String>, stdin: Option<String>) -> Result<String, String> {
        self.fetcher.run(argv, stdin).await
    }

    pub fn change_device(
        &self, key: &str, change: impl FnOnce(&mut crate::devices::Device) -> Result<(), String>,
    ) -> Result<crate::devices::Device, String> {
        let _saving = self.saving.lock().unwrap();
        self.devices.change(key, change, |devices| self.save_with(devices))
    }

    /// A new Secret Key kept, set by `setter` (Devices::renewed_key).
    pub fn renewed_key(&self, setter: &str) -> Result<(), String> {
        let _saving = self.saving.lock().unwrap();
        self.devices.renewed_key(setter, |devices| self.save_with(devices))
    }

    pub fn remove_device(&self, key: &str) -> Result<(), String> {
        let _saving = self.saving.lock().unwrap();
        // A browser or phone: its removal goes to the linked machines too (`shared_devices`).
        let carried = self.devices.kind(key).is_some_and(carried_kind);
        let before = self.devices_removed.lock().unwrap().clone();
        if carried {
            self.devices_removed.lock().unwrap().insert(key.into(), crate::now_ms());
        }
        let removed = self.devices.remove(key, |devices| self.save_with(devices));
        if removed.is_err() {
            *self.devices_removed.lock().unwrap() = before;
        }
        // Its key's first 6 characters only: enough to match devices-seen.json, nothing to pair with.
        eprintln!("zerod: device {}… removed: {removed:?}", key.chars().take(6).collect::<String>());
        removed
    }

    fn save(&self) -> Result<(), String> {
        self.save_with(&self.devices.list())
    }

    /// The browsers and phones paired here, and those removed, for a linked machine (tunnel.rs `peerSignIns`, sealed
    /// end to end): one pairing then reaches every machine. Never logged.
    pub fn shared_devices(&self) -> Value {
        let have: Vec<Value> = self
            .devices
            .list()
            .into_iter()
            .filter(|d| carried_kind(d.kind))
            .map(|d| json!({"key": d.key, "name": d.name, "kind": d.kind, "addedAt": d.added_at, "push": d.push, "note": d.note}))
            .collect();
        json!({"have": have, "removed": *self.devices_removed.lock().unwrap()})
    }

    /// What a linked machine gave (`shared_devices`), taken: its removals (each one kept, and a device paired here before
    /// it removed), then its browsers and phones this one lacks, at Work, unless removed since they were paired; a
    /// device's push token, and its note key, where this one has none. Whether anything changed.
    // ponytail: removals are kept for good, a key each; prune them if a network ever pairs thousands.
    pub fn take_devices(&self, given: &Value) -> Result<bool, String> {
        let _saving = self.saving.lock().unwrap();
        let mut removed = self.devices_removed.lock().unwrap().clone();
        let mut changed = false;
        for (key, at) in given["removed"].as_object().into_iter().flatten() {
            let Some(at) = at.as_i64() else { continue };
            if removed.get(key).is_none_or(|kept| *kept < at) {
                removed.insert(key.clone(), at);
                changed = true;
            }
        }
        *self.devices_removed.lock().unwrap() = removed.clone();
        let gone = |key: &str, added: i64| removed.get(key).is_some_and(|at| *at >= added * 1000);
        let own = self.tunnel.key().map(|key| crate::images::base64(&key.public()));
        let list = self.devices.list();
        for device in list.iter().filter(|d| carried_kind(d.kind) && gone(&d.key, d.added_at)) {
            self.devices.remove(&device.key, |devices| self.save_with(devices))?;
            changed = true;
        }
        let mut new = vec![];
        for row in given["have"].as_array().into_iter().flatten() {
            let Ok(mut device) = serde_json::from_value::<GivenDevice>(row.clone()) else { continue };
            if !carried_kind(device.kind) || gone(&device.key, device.added_at) || Some(&device.key) == own.as_ref() {
                continue;
            }
            match list.iter().find(|d| d.key == device.key) {
                Some(kept) if kept.kind != device.kind => {}
                Some(kept) if kept.push.is_none() && device.push.is_some() => {
                    // The note key with it: a page's pushes are sealed for that key alone.
                    let (push, note) = (device.push.take(), device.note.take());
                    let give = |d: &mut crate::devices::Device| {
                        (d.push, d.note) = (push, note);
                        Ok(())
                    };
                    self.devices.change(&device.key, give, |devices| self.save_with(devices))?;
                    changed = true;
                }
                Some(_) => {}
                None => new.push(crate::devices::Device {
                    key: device.key,
                    name: crate::devices::plain_name(&device.name).unwrap_or_else(|| "A device".into()),
                    kind: device.kind,
                    level: crate::devices::Level::Work,
                    added_at: device.added_at,
                    relay: None,
                    mac: None,
                    push: device.push,
                    note: device.note,
                    addresses: vec![],
                    trusted: false,
                    theirs: None,
                    by_key: false,
                    read_key: false,
                    terminal: None,
                    ssh: None,
                }),
            }
        }
        if !new.is_empty() {
            self.devices.save_all(new, |devices| self.save_with(devices))?;
            changed = true;
        } else if changed {
            self.save()?;
        }
        Ok(changed)
    }

    /// Everything kept as it is now (the devices as given): the tokens, switches and devices in the vault first, then
    /// the connections in their files without their tokens (none left, the file goes). The vault refusing, the files
    /// stay as they were.
    fn save_with(&self, devices: &[crate::devices::Device]) -> Result<(), String> {
        if let Some(why) = &self.damaged {
            return Err(format!("{why}, so nothing is saved over them until they're fixed and zerod restarts"));
        }
        let slack = self.slack.lock().unwrap().clone();
        let linear = self.linear.lock().unwrap().clone();
        // What the linked Macs share, stamped where it changed here.
        let carried = self.carried();
        let mut last = self.carried.lock().unwrap();
        let mut stamps = self.stamps.lock().unwrap();
        let moved = *last != carried;
        for (key, value) in &carried {
            if last.get(key) != Some(value) {
                stamps.insert(key.clone(), crate::now_ms());
            }
        }
        *last = carried;
        drop(last);
        let secrets = Secrets {
            stamps: stamps.clone(),
            slack: slack.iter().map(|a| (a.team.id.clone(), a.token.clone())).collect(),
            linear: linear.as_ref().map(|a| (a.access.clone(), a.refresh.clone())),
            mcp: self.mcp.lock().unwrap().clone(),
            writes: self.writes(),
            devices: devices.to_vec(),
            devices_adopted: self.devices_adopted.load(std::sync::atomic::Ordering::SeqCst),
            devices_removed: self.devices_removed.lock().unwrap().clone(),
            tunnel: self.tunnel.keys(),
            run_rules: self.run_rules.lock().unwrap().clone(),
        };
        drop(stamps);
        self.vault.write(&serde_json::to_vec(&secrets).map_err(|e| e.to_string())?)?;
        if moved {
            self.tokens_changed.send_modify(|n| *n += 1);
        }
        let (slack_file, linear_file) = (self.home.join("slack.json"), self.home.join("linear.json"));
        match slack.is_empty() {
            true => drop(std::fs::remove_file(slack_file)),
            false => write_private(&slack_file, &serde_json::to_vec(&slack).map_err(|e| e.to_string())?)?,
        }
        match &linear {
            Some(account) => write_private(&linear_file, &serde_json::to_vec(account).map_err(|e| e.to_string())?)?,
            None => drop(std::fs::remove_file(linear_file)),
        }
        Ok(())
    }

    /// Where Linear's sign-in comes back to (Zero's registered redirect is on 47615); a test's own port.
    pub fn listen_on(&self, port: u16) {
        *self.port.lock().unwrap() = port
    }

    /// Who gh is signed in as: asked until it answers, then remembered.
    pub async fn github_account(&self) -> Option<String> {
        if let Some(known) = self.github_known() {
            return Some(known);
        }
        let argv = crate::adapter::on_login_path(&["gh", "api", "user", "--jq", ".login"]);
        let login = self.fetcher.run(argv, None).await.ok().map(|out| out.trim().to_string()).filter(|login| !login.is_empty())?;
        *self.github.lock().unwrap() = Some(login.clone());
        Some(login)
    }

    /// The repositories gh can see, "owner/repo", as last asked (`refresh_github_repos`): what links a task's
    /// "repo#20" with no address in its words. Names alone, sorted.
    pub fn github_repos(&self) -> Vec<String> {
        self.github_repos.lock().unwrap().0.names.clone()
    }

    /// Asks gh again for the repositories it can see, at `now` (seconds): a day after its last answer, an hour after a
    /// failure, else not at all. A failure keeps the last answer.
    /// ponytail: one account's own and its organizations' repositories, the first 2000 by name; a team past that
    /// links its ids by address only.
    pub async fn refresh_github_repos(&self, now: u64) {
        {
            let mut kept = self.github_repos.lock().unwrap();
            // 0: never asked.
            let recent = |at: u64, every: u64| at != 0 && now < at + every;
            if recent(kept.0.at, 86_400) || recent(kept.1, 3_600) {
                return;
            }
            kept.1 = now;
        }
        let argv = crate::adapter::on_login_path(&["gh", "api", "--paginate", "user/repos?per_page=100", "--jq", ".[].full_name"]);
        let Ok(printed) = self.fetcher.run(argv, None).await else { return };
        let name = |line: &&str| {
            let mut parts = line.split('/');
            let part = |p: Option<&str>| {
                p.is_some_and(|p| {
                    !p.is_empty() && p != "." && p != ".." && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                })
            };
            part(parts.next()) && part(parts.next()) && parts.next().is_none()
        };
        let mut names: Vec<String> = printed.lines().map(str::trim).filter(name).map(String::from).collect();
        names.sort();
        names.dedup();
        names.truncate(2000);
        let repos = Repos { at: now, names };
        let _ = write_private(&self.home.join(REPOS), &serde_json::to_vec(&repos).unwrap_or_default());
        self.github_repos.lock().unwrap().0 = repos;
    }

    /// The account gh was last found signed in as, without asking.
    pub fn github_known(&self) -> Option<String> {
        self.github.lock().unwrap().clone()
    }

    /// The connected Linear workspace's name.
    pub fn linear_workspace(&self) -> Option<String> {
        self.linear.lock().unwrap().as_ref().map(|a| a.name.clone())
    }

    /// Each of the connected workspace's team keys, to its URL key ("ENG" → "acme"): where an issue id links.
    pub fn linear_teams(&self) -> BTreeMap<String, String> {
        let account = self.linear.lock().unwrap();
        account.iter().flat_map(|a| a.teams.iter().map(|team| (team.clone(), a.url_key.clone()))).collect()
    }

    /// Asks Linear for the workspace's teams again (one made since the connection links too).
    pub async fn refresh_linear_teams(&self) -> Result<(), String> {
        let reply = self.linear(json!({"query": "{teams(first:250){nodes{key}}}"})).await?;
        let mut account = self.linear.lock().unwrap().clone().ok_or("Linear disconnected")?;
        account.teams = team_keys(&reply);
        self.keep(Some(account))
    }

    /// One GraphQL request to Linear on the connection, refreshed first if it has run out.
    pub(crate) async fn linear(&self, body: Value) -> Result<Value, String> {
        let access = self.linear_access().await?;
        let config = curl_config(LINEAR_GRAPHQL, Some(&access), &body.to_string(), "application/json");
        let reply: Value =
            serde_json::from_str(&self.fetcher.run(curl(), Some(config)).await?).map_err(|e| format!("Linear answered oddly: {e}"))?;
        if let Some(error) = reply["errors"][0]["message"].as_str() {
            return Err(format!("Linear: {error}"));
        }
        Ok(reply)
    }

    /// The connection's access token, refreshed first if it has run out.
    async fn linear_access(&self) -> Result<String, String> {
        self.linear_access_within(60).await
    }

    /// The same, refreshed first if it runs out within `margin` seconds.
    async fn linear_access_within(&self, margin: i64) -> Result<String, String> {
        let due = |account: &Account| account.expires <= now() + margin && account.refresh.is_some();
        let account = self.linear.lock().unwrap().clone().ok_or("Linear isn't connected")?;
        if !due(&account) {
            return Ok(account.access);
        }
        // One refresh at a time: the one that waited reads what the other got.
        let _refreshing = self.refreshing.lock().await;
        let mut account = self.linear.lock().unwrap().clone().ok_or("Linear isn't connected")?;
        if due(&account)
            && let Some(refresh) = account.refresh.clone()
        {
            let form = encode_form(&[("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", LINEAR_CLIENT)]);
            let tokens = self.exchange(&form).await?;
            account = Account { access: tokens.0, refresh: tokens.1.or(Some(refresh)), expires: tokens.2, ..account };
            self.keep(Some(account.clone()))?;
        }
        Ok(account.access)
    }

    /// An agent's GraphQL request to Linear (`zero linear`), Linear's whole answer back; its first error as the error.
    /// Over Linear's rate or complexity limits, says when they reset rather than waiting that long.
    pub async fn linear_for_agent(&self, query: &str, variables: Option<&Value>) -> Result<Value, String> {
        let mut body = json!({"query": query});
        if let Some(variables) = variables.filter(|v| !v.is_null()) {
            body["variables"] = variables.clone()
        }
        let access = self.linear_access().await?;
        let config = curl_config(LINEAR_GRAPHQL, Some(&access), &body.to_string(), "application/json");
        let reply = api(&*self.fetcher, config).await?;
        let error = &reply.body["errors"][0];
        if let Some(message) = error["message"].as_str() {
            let limited = reply.status == 429 || error["extensions"]["code"] == "RATELIMITED";
            let reset = reply
                .resets
                .filter(|_| limited)
                .map(|at| format!(" (rate limited: it resets in {}s)", (at - now()).max(1)))
                .unwrap_or_default();
            return Err(format!("Linear: {message}{reset}"));
        }
        if reply.status >= 400 {
            return Err(format!("Linear answered {}: {}", reply.status, reply.body));
        }
        Ok(reply.body)
    }

    /// Spends an approval on the write it was for: true the first time only.
    pub fn spend(&self, approval: &str) -> bool {
        let mut spent = self.spent.lock().unwrap();
        if !spent.insert(approval.into()) {
            return false;
        }
        // ponytail: kept forever (6-letter ids, a few a day); trim when it's ever large.
        if let Err(error) = write_private(&self.home.join(SPENT), &serde_json::to_vec(&*spent).unwrap_or_default()) {
            eprintln!("zerod: couldn't keep a spent approval: {error}")
        }
        true
    }

    /// Starts connecting Linear: the page to open in the browser. zerod listens for it to come back, then keeps the
    /// connection.
    pub async fn connect_linear(self: &Arc<Self>) -> Result<String, String> {
        let port = *self.port.lock().unwrap();
        let (verifier, state) = (random(), random());
        let redirect = format!("http://localhost:{port}/oauth/linear");
        let url = format!(
            "https://linear.app/oauth/authorize?{}",
            encode_form(&[
                ("client_id", LINEAR_CLIENT),
                ("redirect_uri", &redirect),
                ("response_type", "code"),
                // Changes need Linear's write scope, asked for only once the user lets agents make them.
                ("scope", if self.writes().linear_changes { "read,write" } else { "read" }),
                ("state", &state),
                ("prompt", "consent"),
                ("code_challenge", &base64url(&sha256(verifier.as_bytes()))),
                ("code_challenge_method", "S256"),
            ])
        );
        // A sign-in started again (its tab closed unfinished) replaces the one the listener waits for.
        let listening = {
            let mut signing_in = self.signing_in.lock().unwrap();
            signing_in.0 = Some((state, verifier));
            std::mem::replace(&mut signing_in.1, true)
        };
        if listening {
            return Ok(url);
        }
        let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => listener,
            Err(e) => {
                *self.signing_in.lock().unwrap() = (None, false);
                return Err(format!("Can't listen for Linear on port {port}: {e}"));
            }
        };
        let me = self.clone();
        tokio::spawn(async move {
            // Until a sign-in comes back, or none has for 10 minutes; anything else (an old tab) is answered and waited past.
            while let Ok(Ok((mut stream, _))) = tokio::time::timeout(std::time::Duration::from_secs(600), listener.accept()).await {
                let mut line = String::new();
                let (read, mut write) = stream.split();
                let _ = BufReader::new(read).read_line(&mut line).await;
                let query: std::collections::HashMap<String, String> =
                    line.split_whitespace().nth(1).and_then(|path| path.split_once('?')).map(|(_, q)| decode_form(q)).unwrap_or_default();
                let waiting = me.signing_in.lock().unwrap().0.clone();
                let outcome = match (query.get("state"), query.get("code"), waiting) {
                    (Some(back), Some(code), Some((state, verifier))) if *back == state => {
                        Some(me.finish_linear(code, &redirect, &verifier).await)
                    }
                    _ => None,
                };
                let text = match &outcome {
                    Some(Ok(name)) => format!("Linear is connected to Zero ({name}). You can close this tab."),
                    Some(Err(why)) => format!("Linear didn't connect: {why}"),
                    None => format!(
                        "Linear didn't connect: {}",
                        query.get("error_description").or(query.get("error")).map_or("this sign-in was replaced by a newer one", |s| s)
                    ),
                };
                let page = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
                let _ = write.write_all(page.as_bytes()).await;
                let _ = write.shutdown().await;
                if outcome.is_some() {
                    break;
                }
            }
            drop(listener); // the port is free before the next connect may bind it
            *me.signing_in.lock().unwrap() = (None, false);
        });
        Ok(url)
    }

    async fn finish_linear(&self, code: &str, redirect: &str, verifier: &str) -> Result<String, String> {
        let form = encode_form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect),
            ("client_id", LINEAR_CLIENT),
            ("code_verifier", verifier),
        ]);
        let (access, refresh, expires) = self.exchange(&form).await?;
        *self.linear.lock().unwrap() =
            Some(Account { name: String::new(), url_key: String::new(), access, refresh, expires, teams: vec![] });
        let viewer = self.linear(json!({"query": "{viewer{organization{name urlKey}} teams(first:250){nodes{key}}}"})).await?;
        let organization = &viewer["data"]["viewer"]["organization"];
        let mut account = self.linear.lock().unwrap().clone().ok_or("Linear disconnected")?;
        account.name = organization["name"].as_str().unwrap_or("Linear").into();
        account.url_key = organization["urlKey"].as_str().unwrap_or_default().into();
        account.teams = team_keys(&viewer);
        self.keep(Some(account.clone()))?;
        Ok(account.name)
    }

    pub fn disconnect_linear(&self) -> Result<(), String> {
        self.keep(None)?;
        self.share(LINEAR, None);
        Ok(())
    }

    /// Each connected Slack workspace and its channels' ids by name, for the app: `[{"team", "channels"}]`.
    pub fn slack_state(&self) -> Value {
        json!(self.slack.lock().unwrap().iter().map(|a| json!({"team": a.team, "channels": a.channels})).collect::<Vec<_>>())
    }

    /// Each connected Slack workspace's id and domain: what a slack:// link opens by.
    pub fn slack_teams(&self) -> Vec<Value> {
        self.slack.lock().unwrap().iter().map(|a| json!({"id": a.team.id, "domain": a.team.domain})).collect()
    }

    /// The team a channel is in, and the user its token is for: the workspace listing it, or that it was found in.
    pub(crate) fn slack_team(&self, channel: &str) -> Option<(SlackTeam, String)> {
        let accounts = self.slack.lock().unwrap();
        self.slack_home(&accounts, channel).map(|a| (a.team.clone(), a.user_id.clone()))
    }

    fn slack_home<'a>(&self, accounts: &'a [SlackAccount], id: &str) -> Option<&'a SlackAccount> {
        let found = self.slack_homes.lock().unwrap().get(id).cloned();
        accounts.iter().find(|a| a.channels.values().any(|c| c == id) || found.as_deref() == Some(a.team.id.as_str()))
    }

    /// A channel's name by its id, when it is one a connection listed.
    pub(crate) fn slack_channel_name(&self, id: &str) -> Option<String> {
        self.slack.lock().unwrap().iter().find_map(|a| a.channels.iter().find(|(_, i)| *i == id).map(|(name, _)| name.clone()))
    }

    /// Checks `token` with Slack, reads the workspace's channels, and keeps the connection beside the others (in place
    /// of the one it is for, connected again). The state, as the app shows it.
    pub async fn connect_slack(&self, token: &str) -> Result<Value, String> {
        let token = token.trim();
        if !token.starts_with("xoxp-") {
            return Err("That isn't a user token: Slack's start with xoxp-.".into());
        }
        let identity = slack_call(&*self.fetcher, token, "auth.test", &[]).await?;
        let (Some(id), Some(name)) = (identity["team_id"].as_str(), identity["team"].as_str()) else {
            return Err("Slack didn't say which workspace the token is for.".into());
        };
        let domain =
            identity["url"].as_str().and_then(|u| u.strip_prefix("https://")).and_then(|u| u.split('.').next()).unwrap_or("").to_string();
        let channels = slack_channels(&*self.fetcher, token).await?;
        let account = SlackAccount {
            token: token.into(),
            team: SlackTeam { id: id.into(), name: name.into(), domain },
            user_id: identity["user_id"].as_str().unwrap_or("").into(),
            channels,
        };
        let mut accounts = self.slack.lock().unwrap().clone();
        match accounts.iter_mut().find(|a| a.team.id == account.team.id) {
            Some(kept) => *kept = account,
            None => accounts.push(account),
        }
        self.keep_slack(accounts)?;
        Ok(self.slack_state())
    }

    /// The workspace `team` let go of; the others stay.
    pub fn disconnect_slack(&self, team: &str) -> Result<(), String> {
        let accounts = self.slack.lock().unwrap().iter().filter(|a| a.team.id != team).cloned().collect();
        self.keep_slack(accounts)?;
        self.share(&format!("{SLACK}{team}"), None);
        Ok(())
    }

    /// Every workspace's channels again: new ones get ids too.
    pub async fn refresh_slack(&self) -> Result<(), String> {
        let mut accounts = self.slack.lock().unwrap().clone();
        for account in &mut accounts {
            account.channels = slack_channels(&*self.fetcher, &account.token).await?;
        }
        self.keep_slack(accounts)
    }

    /// One call to Slack's Web API; the answer when Slack says ok. It goes to the workspace of the channel or person it
    /// names, when that's known; else to each in turn, the first to answer being theirs from then on.
    pub(crate) async fn slack(&self, method: &str, params: &[(&str, &str)]) -> Result<Value, String> {
        let about = params.iter().find(|(k, _)| matches!(*k, "channel" | "user")).map(|(_, v)| v.to_string());
        let mut accounts = self.slack.lock().unwrap().clone();
        if accounts.is_empty() {
            return Err("Slack isn't connected".into());
        }
        if let Some(home) = about.as_deref().and_then(|id| self.slack_home(&accounts, id)).map(|a| a.team.id.clone()) {
            accounts.sort_by_key(|a| a.team.id != home);
        }
        let mut failed = String::new();
        for account in &accounts {
            match slack_call(&*self.fetcher, &account.token, method, params).await {
                Ok(reply) => {
                    if let Some(id) = &about {
                        self.slack_homes.lock().unwrap().insert(id.clone(), account.team.id.clone());
                    }
                    return Ok(reply);
                }
                Err(error) => failed = error,
            }
        }
        Err(failed)
    }

    /// An agent's call to Slack's Web API (`zero slack`): to `workspace` (its name, id or domain), else the first
    /// connected; Slack's whole answer back, or its error. Rate limited, it waits as Slack's Retry-After says (up to
    /// half a minute) and asks again; longer, it says how long.
    pub async fn slack_for_agent(&self, workspace: Option<&str>, method: &str, params: &[(String, String)]) -> Result<Value, String> {
        let token = {
            let accounts = self.slack.lock().unwrap();
            let named = |a: &&SlackAccount| {
                workspace.is_none_or(|w| [&a.team.name, &a.team.id, &a.team.domain].iter().any(|n| n.eq_ignore_ascii_case(w.trim())))
            };
            match accounts.iter().find(named) {
                Some(account) => account.token.clone(),
                None if accounts.is_empty() => {
                    return Err("Slack isn't connected to Zero: the user connects it in Settings › Apps › Slack".into());
                }
                None => {
                    let names: Vec<&str> = accounts.iter().map(|a| a.team.name.as_str()).collect();
                    return Err(format!("No Slack workspace {}: Zero is connected to {}", workspace.unwrap_or_default(), names.join(", ")));
                }
            }
        };
        let pairs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let config = curl_config(
            &format!("https://slack.com/api/{method}"),
            Some(&token),
            &encode_form(&pairs),
            "application/x-www-form-urlencoded",
        );
        let mut waited = 0;
        loop {
            let reply = api(&*self.fetcher, config.clone()).await?;
            if reply.status == 429 || reply.body["error"] == "ratelimited" {
                let wait = reply.retry_after.unwrap_or(1);
                if waited + wait > 30 {
                    return Err(format!("Slack {method}: ratelimited (Slack says to wait {wait}s)"));
                }
                waited += wait.max(1);
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                continue;
            }
            if reply.body["ok"] != true {
                let error = reply.body["error"].as_str().unwrap_or("no answer");
                if let Some(needed) = reply.body["needed"].as_str().filter(|_| error == "missing_scope") {
                    return Err(format!(
                        "Slack {method}: missing_scope: Zero's Slack app hasn't {needed}. The user adds it to the app's User Token Scopes in Slack, reinstalls the app and connects Slack again in Settings › Apps › Slack"
                    ));
                }
                return Err(format!("Slack {method}: {error}"));
            }
            return Ok(reply.body);
        }
    }

    fn keep_slack(&self, accounts: Vec<SlackAccount>) -> Result<(), String> {
        let _saving = self.saving.lock().unwrap();
        *self.slack.lock().unwrap() = accounts.clone();
        self.save()?;
        for account in &accounts {
            self.share(&format!("{SLACK}{}", account.team.id), Some(slack_setup(account)));
        }
        Ok(())
    }

    /// Tokens for a form sent to Linear's token endpoint: access, refresh, when the access runs out.
    async fn exchange(&self, form: &str) -> Result<(String, Option<String>, i64), String> {
        let config = curl_config("https://api.linear.app/oauth/token", None, form, "application/x-www-form-urlencoded");
        let reply: Value =
            serde_json::from_str(&self.fetcher.run(curl(), Some(config)).await?).map_err(|e| format!("Linear answered oddly: {e}"))?;
        let access = reply["access_token"]
            .as_str()
            .ok_or_else(|| reply["error_description"].as_str().unwrap_or("Linear gave no token").to_string())?;
        Ok((
            access.into(),
            reply["refresh_token"].as_str().map(Into::into),
            now() + reply["expires_in"].as_i64().unwrap_or(10 * 365 * 86400),
        ))
    }

    /// The Linear connection kept; none removes it.
    fn keep(&self, account: Option<Account>) -> Result<(), String> {
        let _saving = self.saving.lock().unwrap();
        *self.linear.lock().unwrap() = account.clone();
        self.save()?;
        if let Some(account) = account.filter(|a| !a.name.is_empty()) {
            self.share(LINEAR, Some(linear_setup(&account)));
        }
        Ok(())
    }

    /// The shared state the setup goes into (shared::ready), and this machine's setup it never had written into it.
    pub fn share_into(&self, shared: Arc<crate::shared::Shared>) {
        let shared = self.shared.get_or_init(|| shared);
        let mut setup: Vec<(String, Value)> =
            self.slack.lock().unwrap().iter().map(|a| (format!("{SLACK}{}", a.team.id), slack_setup(a))).collect();
        setup.extend(self.linear.lock().unwrap().as_ref().filter(|a| !a.name.is_empty()).map(|a| (LINEAR.into(), linear_setup(a))));
        for (key, value) in setup.into_iter().filter(|(key, _)| !shared.knows(key)) {
            let _ = shared.write(&key, Some(value));
        }
    }

    fn share(&self, key: &str, value: Option<Value>) {
        if let Some(shared) = self.shared.get() {
            let _ = shared.write(key, value);
        }
    }

    /// The setup another machine changed (`keys`) made so here: a workspace added with no token until its token comes
    /// (`take_tokens`), one disconnected gone with its token. Whether anything changed.
    pub fn adopt_setup(&self, keys: &[String]) -> bool {
        let Some(shared) = self.shared.get() else { return false };
        if !keys.iter().any(|k| k.starts_with(SLACK) || k == LINEAR) {
            return false;
        }
        let _saving = self.saving.lock().unwrap();
        let mut slack = self.slack.lock().unwrap().clone();
        for team in keys.iter().filter_map(|k| k.strip_prefix(SLACK)) {
            let setup = shared.get(&format!("{SLACK}{team}")).and_then(|v| serde_json::from_value::<SlackAccount>(v).ok());
            match (setup, slack.iter().position(|a| a.team.id == team)) {
                (Some(setup), Some(at)) => slack[at] = SlackAccount { token: std::mem::take(&mut slack[at].token), ..setup },
                (Some(setup), None) => slack.push(setup),
                (None, Some(at)) => drop(slack.remove(at)),
                (None, None) => {}
            }
        }
        let mut linear = self.linear.lock().unwrap().clone();
        if keys.iter().any(|k| k == LINEAR) {
            let none =
                || Account { name: String::new(), url_key: String::new(), access: String::new(), refresh: None, expires: 0, teams: vec![] };
            linear = shared.get(LINEAR).map(|setup| Account {
                name: setup["name"].as_str().unwrap_or_default().into(),
                url_key: setup["urlKey"].as_str().unwrap_or_default().into(),
                teams: serde_json::from_value(setup["teams"].clone()).unwrap_or_default(),
                ..linear.unwrap_or_else(none)
            });
        }
        *self.slack.lock().unwrap() = slack;
        *self.linear.lock().unwrap() = linear;
        self.save().is_ok()
    }

    /// What the linked Macs share of the vault, by key: each Slack workspace's token (`slack/<team id>`), Linear's
    /// access token (`linear`) and the write switches (`writes`). Linear's refresh token never leaves its machine.
    fn carried(&self) -> BTreeMap<String, Value> {
        let mut carried: BTreeMap<String, Value> = self
            .slack
            .lock()
            .unwrap()
            .iter()
            .filter(|a| !a.token.is_empty())
            .map(|a| (format!("{SLACK}{}", a.team.id), json!(a.token)))
            .collect();
        if let Some(account) = self.linear.lock().unwrap().as_ref().filter(|a| !a.access.is_empty()) {
            carried.insert(LINEAR.into(), json!({"access": account.access, "expires": account.expires}));
        }
        carried.insert(WRITES.into(), json!(self.writes()));
        carried.extend(self.mcp_carried().into_iter().map(|(id, copy)| (format!("{MCP}{id}"), copy)));
        carried
    }

    /// The vault's shared values this machine gives a linked Mac, beside its sign-ins (tunnel.rs `peerSignIns`, sealed
    /// end to end), each with when it changed. Never logged.
    pub fn shared_tokens(&self) -> Value {
        let stamps = self.stamps.lock().unwrap().clone();
        let carried = self.carried();
        json!(
            carried
                .into_iter()
                .map(|(k, v)| (k.clone(), json!({"value": v, "at": stamps.get(&k).copied().unwrap_or(0)})))
                .collect::<BTreeMap<_, _>>()
        )
    }

    /// The values a linked Mac gave, each kept where it changed later than this one's (or this one has none): Slack's
    /// for the workspaces connected here, Linear's only where this machine holds no refresh token of its own. The keys
    /// of those taken (`carried`'s), none when nothing changed.
    pub fn take_tokens(&self, given: &Value) -> Vec<String> {
        let _saving = self.saving.lock().unwrap();
        let mut taken = vec![];
        {
            let stamps = self.stamps.lock().unwrap();
            let carried = self.carried.lock().unwrap();
            for (key, entry) in given.as_object().into_iter().flatten() {
                let at = entry["at"].as_i64().unwrap_or(0);
                let ours = carried.get(key);
                let newer = ours.is_none() || at > stamps.get(key).copied().unwrap_or(0);
                if newer && ours != Some(&entry["value"]) && !entry["value"].is_null() {
                    taken.push((key.clone(), entry["value"].clone(), at));
                }
            }
        }
        let mut changed = vec![];
        for (key, value, at) in taken {
            let kept = if let Some(team) = key.strip_prefix(SLACK) {
                let mut slack = self.slack.lock().unwrap();
                let account = slack.iter_mut().find(|a| a.team.id == team);
                match (account, value.as_str()) {
                    (Some(account), Some(token)) => {
                        account.token = token.into();
                        true
                    }
                    _ => false,
                }
            } else if key == LINEAR {
                let mut linear = self.linear.lock().unwrap();
                match (linear.as_mut().filter(|a| a.refresh.is_none()), value["access"].as_str()) {
                    (Some(account), Some(access)) => {
                        (account.access, account.expires) = (access.into(), value["expires"].as_i64().unwrap_or_default());
                        true
                    }
                    _ => false,
                }
            } else if key == WRITES {
                serde_json::from_value::<Writes>(value.clone()).map(|w| *self.writes.lock().unwrap() = w).is_ok()
            } else if let Some(id) = key.strip_prefix(MCP) {
                self.take_mcp_copy(id, &value)
            } else {
                false
            };
            if kept {
                changed.push((key, at));
            }
        }
        if changed.is_empty() {
            return vec![];
        }
        let taken = changed.iter().map(|(key, _)| key.clone()).collect();
        // Kept with the stamps they came with, not stamped anew (save_with): the next link gets them as they were.
        let now = self.carried();
        *self.carried.lock().unwrap() = now;
        self.stamps.lock().unwrap().extend(changed);
        if let Err(error) = self.save() {
            eprintln!("zerod: couldn't keep the tokens a linked Mac gave: {error}")
        }
        self.tokens_changed.send_modify(|n| *n += 1);
        taken
    }

    /// Linear's token refreshed ahead, an hour before it runs out, where its refresh token is: the machines given it
    /// (`shared_tokens`) have one that lasts.
    pub async fn refresh_linear_ahead(&self) {
        if self.linear.lock().unwrap().as_ref().is_some_and(|a| a.refresh.is_some()) {
            let _ = self.linear_access_within(3600).await;
        }
    }
}

/// A Slack workspace's setup as every machine has it: not its token.
fn slack_setup(account: &SlackAccount) -> Value {
    json!({"team": account.team, "userId": account.user_id, "channels": account.channels})
}

/// The Linear workspace's setup as every machine has it: not its tokens.
fn linear_setup(account: &Account) -> Value {
    json!({"name": account.name, "urlKey": account.url_key, "teams": account.teams})
}

/// Writes `file` readable by the user alone.
pub fn write_private(file: &Path, data: &[u8]) -> Result<(), String> {
    // Written beside it, then renamed over it: a reader, or a zerod stopped mid-write, sees the old file or the new,
    // never a torn one (a torn secrets.json reads as damaged, open_in). ponytail: no fsync (macOS's is a full flush,
    // tens of ms a save): safe from a stopped zerod, not from power lost in the moment after; add sync_all if that matters.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut beside = file.as_os_str().to_owned();
    beside.push(format!(".{}-{n}.writing", std::process::id()));
    let beside = PathBuf::from(beside);
    let written = crate::sys::with_mode(std::fs::OpenOptions::new().create(true).write(true).truncate(true), 0o600)
        .open(&beside)
        .and_then(|mut out| std::io::Write::write_all(&mut out, data))
        .and_then(|()| std::fs::rename(&beside, file));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&beside);
        e.to_string()
    })
}

/// The team keys in a reply's `teams`, upper-cased as issue ids write them.
fn team_keys(reply: &Value) -> Vec<String> {
    reply["data"]["teams"]["nodes"].as_array().into_iter().flatten().filter_map(|t| t["key"].as_str()).map(str::to_uppercase).collect()
}

async fn slack_call(fetcher: &dyn Fetcher, token: &str, method: &str, params: &[(&str, &str)]) -> Result<Value, String> {
    let url = format!("https://slack.com/api/{method}{}{}", if params.is_empty() { "" } else { "?" }, encode_form(params));
    let config = format!("url = \"{url}\"\nheader = \"Authorization: Bearer {token}\"\n");
    let reply: Value = serde_json::from_str(&fetcher.run(curl(), Some(config)).await?).map_err(|e| format!("Slack answered oddly: {e}"))?;
    if reply["ok"] != true {
        return Err(format!("Slack {method}: {}", reply["error"].as_str().unwrap_or("no")));
    }
    Ok(reply)
}

/// Slack's Web API methods agents may call without the user's leave: they read. Anything else writes.
const SLACK_READS: &[&str] = &[
    "auth.test",
    "bookmarks.list",
    "bots.info",
    "chat.getPermalink",
    "conversations.history",
    "conversations.info",
    "conversations.list",
    "conversations.members",
    "conversations.replies",
    "dnd.info",
    "emoji.list",
    "files.info",
    "files.list",
    "pins.list",
    "reactions.get",
    "reactions.list",
    "search.all",
    "search.files",
    "search.messages",
    "stars.list",
    "team.info",
    "team.profile.get",
    "usergroups.list",
    "usergroups.users.list",
    "users.conversations",
    "users.getPresence",
    "users.info",
    "users.list",
    "users.lookupByEmail",
    "users.profile.get",
];

pub fn slack_reads(method: &str) -> bool {
    SLACK_READS.contains(&method)
}

/// Whether a GraphQL document would change Linear: any of its operations isn't a query. Read off the words outside
/// every brace, parenthesis, string and comment, where an operation says what it is.
pub fn changes_linear(document: &str) -> bool {
    let (mut depth, mut word, mut words) = (0i32, String::new(), vec![]);
    let mut chars = document.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '#' => while chars.next_if(|c| *c != '\n').is_some() {},
            '"' => {
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '{' | '(' => depth += 1,
            '}' | ')' => depth -= 1,
            c if depth == 0 && (c.is_alphanumeric() || c == '_') => {
                word.push(c);
                continue;
            }
            _ => {}
        }
        words.push(std::mem::take(&mut word));
    }
    words.push(word);
    words.iter().any(|w| w == "mutation" || w == "subscription")
}

/// The top-level fields of a document that is one `mutation` (named or not, with variables or not), each with its
/// arguments: `field(...) { ... }` in turn, an alias before it dropped (`move: issueUpdate(...)`), each selection plain
/// braces (no string, no comment), nothing after.
fn mutation_fields(document: &str) -> Option<Vec<(&str, &str)>> {
    static HEAD: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^\s*mutation\b\s*(?:\w+\s*)?(?:\([^)]*\)\s*)?\{").unwrap());
    static FIELD: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^\s*(?:\w+\s*:\s*)?(\w+)\s*\(").unwrap());
    let mut at = HEAD.find(document)?.end();
    let mut fields = vec![];
    loop {
        let rest = &document[at..];
        if rest.trim() == "}" && !fields.is_empty() {
            return Some(fields);
        }
        let head = FIELD.captures(rest)?;
        let from = at + head.get(0)?.end();
        // Its arguments: to their closing parenthesis, past what's in strings.
        let (mut depth, mut quoted, mut escaped, mut close) = (1, false, false, None);
        for (i, c) in document[from..].char_indices() {
            match (quoted, escaped, c) {
                (true, true, _) => escaped = false,
                (true, false, '\\') => escaped = true,
                (true, false, '"') => quoted = false,
                (true, false, _) => {}
                (false, _, '"') => quoted = true,
                (false, _, '(') => depth += 1,
                (false, _, ')') => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(from + i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close = close?;
        // The fields it returns: one braced selection.
        let selection = document[close + 1..].trim_start();
        let start = document.len() - selection.len();
        if !selection.starts_with('{') {
            return None;
        }
        let mut depth = 0;
        let end = selection.char_indices().find(|&(_, c)| {
            depth += match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            depth == 0
        })?;
        if selection[..end.0].contains(['"', '#']) {
            return None;
        }
        fields.push((head.get(1)?.as_str(), &document[from..close]));
        at = start + end.0 + 1;
    }
}

/// A Linear change Zero can say in words: one top-level field of a mutation, its arguments read.
#[derive(Debug, PartialEq)]
pub enum LinearChange {
    /// `issueUpdate`: its issue and its input as given.
    Update { issue: String, input: serde_json::Map<String, Value> },
    /// `issueCreate`: its input as given.
    Create { input: serde_json::Map<String, Value> },
    /// `commentCreate`: on an issue, or a reply to `parent` (its issue the parent's when not given).
    Comment { issue: Option<String>, parent: Option<String>, body: String },
    /// `commentUpdate`: a comment's new words.
    CommentEdit { comment: String, body: String },
    /// `attachmentLinkURL`: a link put on an issue.
    Link { issue: String, url: String, title: Option<String> },
}

/// Each top-level field of a document that is one `mutation`, read as a change Zero can say, its variables filled in.
/// None when any of it is something else, or has an argument Zero doesn't know.
pub fn linear_changes(document: &str, variables: &Value) -> Option<Vec<LinearChange>> {
    let text = |v: Option<Value>| v?.as_str().map(String::from);
    // A text that may be left out, but read when given.
    let optional = |v: Option<Value>| match v {
        None => Some(None),
        given => text(given).map(Some),
    };
    mutation_fields(document)?
        .into_iter()
        .map(|(field, args)| {
            let mut args = graphql_args(args, variables)?;
            let change = match field {
                "issueUpdate" => {
                    let Value::Object(input) = args.remove("input")? else { return None };
                    LinearChange::Update { issue: text(args.remove("id"))?, input }
                }
                "issueCreate" => {
                    let Value::Object(input) = args.remove("input")? else { return None };
                    LinearChange::Create { input }
                }
                "commentCreate" => {
                    let Value::Object(mut input) = args.remove("input")? else { return None };
                    let (issue, parent) = (optional(input.remove("issueId"))?, optional(input.remove("parentId"))?);
                    let body = text(input.remove("body"))?;
                    // A client's own id for it, or the task not subscribing to its issue: nothing the user sees.
                    input.remove("id");
                    input.remove("doNotSubscribeToIssue");
                    if !input.is_empty() || (issue.is_none() && parent.is_none()) {
                        return None;
                    }
                    LinearChange::Comment { issue, parent, body }
                }
                "commentUpdate" => {
                    let Value::Object(mut input) = args.remove("input")? else { return None };
                    let body = text(input.remove("body"))?;
                    if !input.is_empty() {
                        return None;
                    }
                    LinearChange::CommentEdit { comment: text(args.remove("id"))?, body }
                }
                "attachmentLinkURL" => {
                    let title = optional(args.remove("title"))?;
                    args.remove("id");
                    LinearChange::Link { issue: text(args.remove("issueId"))?, url: text(args.remove("url"))?, title }
                }
                _ => return None,
            };
            args.is_empty().then_some(change)
        })
        .collect()
}

/// A field's GraphQL arguments as JSON: strings (JSON's escapes), numbers, booleans, null, lists, objects, an enum as
/// its name, and `$variable`s given in `variables`. None for a block string, a comment, a name given twice, or a
/// variable not given.
fn graphql_args(args: &str, variables: &Value) -> Option<serde_json::Map<String, Value>> {
    let mut reader = GraphqlArgs { rest: args, variables };
    reader.fields(None)
}

struct GraphqlArgs<'a> {
    rest: &'a str,
    variables: &'a Value,
}

impl<'a> GraphqlArgs<'a> {
    fn skip(&mut self) {
        self.rest = self.rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
    }

    fn eat(&mut self, c: char) -> bool {
        self.skip();
        self.rest.strip_prefix(c).map(|rest| self.rest = rest).is_some()
    }

    fn word(&mut self, more: &str) -> Option<&'a str> {
        self.skip();
        let end = self.rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || more.contains(c))).unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        (!word.is_empty()).then_some(word)
    }

    /// `name: value` pairs to `close`, or to the end.
    fn fields(&mut self, close: Option<char>) -> Option<serde_json::Map<String, Value>> {
        let mut map = serde_json::Map::new();
        loop {
            match close {
                Some(c) if self.eat(c) => return Some(map),
                None if self.rest.trim().is_empty() => return Some(map),
                _ => {}
            }
            let name = self.word("")?.to_string();
            if !self.eat(':') {
                return None;
            }
            let value = self.value()?;
            if map.insert(name, value).is_some() {
                return None;
            }
        }
    }

    fn value(&mut self) -> Option<Value> {
        if self.eat('{') {
            return self.fields(Some('}')).map(Value::Object);
        }
        if self.eat('[') {
            let mut list = vec![];
            while !self.eat(']') {
                list.push(self.value()?);
            }
            return Some(Value::Array(list));
        }
        if self.eat('$') {
            let name = self.word("")?;
            return self.variables.get(name).cloned();
        }
        if self.rest.starts_with("\"\"\"") {
            return None;
        }
        if self.rest.starts_with('"') {
            let mut escaped = false;
            let (end, _) = self.rest.char_indices().skip(1).find(|&(_, c)| {
                let close = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                close
            })?;
            let text = serde_json::from_str(&self.rest[..=end]).ok()?;
            self.rest = &self.rest[end + 1..];
            return Some(Value::String(text));
        }
        Some(match self.word("-.+")? {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            "null" => Value::Null,
            number if number.starts_with(|c: char| c.is_ascii_digit() || c == '-') => serde_json::from_str(number).ok()?,
            name => Value::String(name.into()),
        })
    }
}

/// An answer from an API, with what its headers say of its rate limits.
struct Reply {
    status: u16,
    body: Value,
    /// Slack's Retry-After, in seconds.
    retry_after: Option<u64>,
    /// When Linear's request or complexity limit resets, in seconds since 1970.
    resets: Option<i64>,
}

/// One request (curl's config, token and all, on its stdin), its status and rate-limit headers read off a last line
/// curl writes after the body.
async fn api(fetcher: &dyn Fetcher, config: String) -> Result<Reply, String> {
    let config = config
        + "write-out = \"\\n%{http_code}|%header{retry-after}|%header{x-ratelimit-requests-reset}|%header{x-ratelimit-complexity-reset}\"\n";
    let printed = fetcher.run(["curl", "-sS", "-K", "-"].map(String::from).to_vec(), Some(config)).await?;
    let (body, last) = printed.trim_end_matches('\n').rsplit_once('\n').unwrap_or(("", &printed));
    let mut fields = last.split('|');
    let status = fields.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    let retry_after = fields.next().and_then(|s| s.trim().parse().ok());
    // Linear's resets are milliseconds since 1970; the later of the two is when both allow again.
    let resets = fields.filter_map(|s| s.trim().parse::<i64>().ok()).max().map(|ms| ms / 1000);
    let body =
        serde_json::from_str(body).map_err(|_| format!("The API answered {status}: {}", body.chars().take(300).collect::<String>()))?;
    Ok(Reply { status, body, retry_after, resets })
}

/// Every channel's id by name, public and private, page by page.
async fn slack_channels(fetcher: &dyn Fetcher, token: &str) -> Result<BTreeMap<String, String>, String> {
    let (mut all, mut cursor) = (BTreeMap::new(), String::new());
    loop {
        let mut params = vec![("types", "public_channel,private_channel"), ("exclude_archived", "true"), ("limit", "1000")];
        if !cursor.is_empty() {
            params.push(("cursor", &cursor))
        }
        let page = slack_call(fetcher, token, "conversations.list", &params).await?;
        for channel in page["channels"].as_array().into_iter().flatten() {
            if let (Some(name), Some(id)) = (channel["name"].as_str(), channel["id"].as_str()) {
                all.entry(name.to_string()).or_insert(id.to_string());
            }
        }
        cursor = page["response_metadata"]["next_cursor"].as_str().unwrap_or("").to_string();
        if cursor.is_empty() {
            return Ok(all);
        }
    }
}

/// curl's config, read from its stdin (`curl -K -`), so the token and the body stay off the command line.
pub fn curl_config(url: &str, token: Option<&str>, body: &str, content: &str) -> String {
    let quote = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    let mut config = format!("url = {}\n", quote(url));
    if let Some(token) = token {
        config += &format!("header = {}\n", quote(&format!("Authorization: Bearer {token}")))
    }
    config += &format!("header = {}\ndata = {}\n", quote(&format!("Content-Type: {content}")), quote(body));
    config
}

fn curl() -> Vec<String> {
    ["curl", "-sS", "--fail-with-body", "-K", "-"].map(String::from).to_vec()
}

fn random() -> String {
    base64url(&crate::noise::random::<32>())
}

fn encode_form(pairs: &[(&str, &str)]) -> String {
    let encode = |text: &str| {
        text.bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect::<String>()
    };
    pairs.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&")
}

fn decode_form(query: &str) -> std::collections::HashMap<String, String> {
    let decode = |text: &str| {
        let bytes = text.replace('+', " ").into_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let escaped = (bytes[i] == b'%' && i + 2 < bytes.len())
                .then(|| std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()))
                .flatten();
            match escaped {
                Some(b) => {
                    out.push(b);
                    i += 3
                }
                None => {
                    out.push(bytes[i]);
                    i += 1
                }
            }
        }
        String::from_utf8_lossy(&out).to_string()
    };
    query.split('&').filter_map(|pair| pair.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect()
}

pub fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    bytes
        .chunks(3)
        .flat_map(|chunk| {
            let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
            (0..=chunk.len()).map(move |i| ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char)
        })
        .collect()
}

/// SHA-256, for PKCE's code challenge: a few lines rather than a crate for one hash.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be,
        0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
        0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85,
        0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
        0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
        0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0)
    }
    message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]])
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let choose = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(choose).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let majority = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(majority);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i])
        }
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes())
    }
    out
}

/// The kinds a linked machine is given (`shared_devices`): browsers and phones. A Mac pairs zerod to zerod, and Zero for
/// Chrome links to its own machine alone.
fn carried_kind(kind: crate::devices::Kind) -> bool {
    matches!(kind, crate::devices::Kind::Browser | crate::devices::Kind::Phone)
}

/// A row of `shared_devices` as a linked machine gave it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GivenDevice {
    key: String,
    name: String,
    kind: crate::devices::Kind,
    #[serde(default)]
    added_at: i64,
    #[serde(default)]
    push: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_and_base64url_match_the_published_vectors() {
        let hex: String = sha256(b"abc").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        // RFC 7636's own PKCE example.
        assert_eq!(base64url(&sha256(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(decode_form("a=1%202&b=x+y")["a"], "1 2");
    }
}
