//! Rotating logins shared by every linked machine, refreshed by one at a time (lease.rs; saved-work/mesh-offline/
//! g5-protocol.md). Two machines' sign-ins, their links played by hand (`give`), a witness in memory, time paused:
//! only the lease's holder's folder ever has the refresh token.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;
use zerod::inbox::Fut;
use zerod::lease::{Answer, Ask, Row, Witness, step};
use zerod::model::Provider;
use zerod::signins::{Kind, SignIn, SignIns};

/// The account server's witness as the protocol has it, on tokio's clock; a machine cut off from it gets no answer.
#[derive(Default)]
pub(crate) struct Fake {
    rows: Mutex<HashMap<String, (u64, String, u64, Instant)>>,
    down: Mutex<HashSet<String>>,
    /// How long its answer takes to come back, the lease already granted when it's sent.
    slow: Mutex<Duration>,
    /// How many asks reached it.
    asked: Mutex<usize>,
}

impl Fake {
    fn cut(&self, me: &str, cut: bool) {
        let mut down = self.down.lock().unwrap();
        if cut {
            down.insert(me.into())
        } else {
            down.remove(me)
        };
    }
}

impl Witness for Fake {
    fn ask(&self, signing: &str, ask: &Ask) -> Fut<'_, Answer> {
        let (signing, ask) = (signing.to_string(), ask.clone());
        Box::pin(async move {
            if self.down.lock().unwrap().contains(&signing) {
                return Answer::Away;
            }
            *self.asked.lock().unwrap() += 1;
            let answer = self.decide(&signing, &ask);
            let slow = *self.slow.lock().unwrap();
            tokio::time::sleep(slow).await;
            answer
        })
    }
}

impl Fake {
    fn decide(&self, signing: &str, ask: &Ask) -> Answer {
        let signing = signing.to_string();
        let now = Instant::now();
        let mut rows = self.rows.lock().unwrap();
        let row = rows.get(&ask.login).cloned();
        let live = |r: &(u64, String, u64, Instant)| r.3 >= now;
        let held = match ask.want {
            "renew" => row.as_ref().is_some_and(|r| r.1 == signing && r.0 == ask.epoch && live(r)),
            "take" => ask.generation >= row.as_ref().map_or(0, |r| r.2) && row.as_ref().is_none_or(|r| !live(r) || r.1 == signing),
            _ => false,
        };
        let (epoch, holder, generation) = row.clone().map_or((0, None, 0), |r| (r.0, Some(r.1), r.2));
        if !held {
            return Answer::Row(Row { held, epoch, holder, generation });
        }
        // As the witness's take: a new holder is the next epoch, the same holder keeps its own.
        let epoch = if ask.want == "take" && holder.as_deref() != Some(signing.as_str()) { epoch + 1 } else { epoch };
        let generation = generation.max(ask.generation);
        rows.insert(ask.login.clone(), (epoch, signing.clone(), generation, now + zerod::lease::LIFE));
        Answer::Row(Row { held, epoch, holder: Some(signing), generation })
    }
}

struct Machine {
    signins: SignIns,
    /// Its signing key, as the lease names it.
    me: String,
    /// Its device key, as a link names it.
    device: String,
    home: std::path::PathBuf,
    /// Its Keychain, in memory, by service and account.
    values: Arc<Mutex<HashMap<String, String>>>,
}

fn machine(name: &str) -> Machine {
    machine_at(name, crate::common::temp_dir(name), Arc::default())
}

/// `m`'s zerod started again: what it kept on disk and in its Keychain, nothing it had in memory.
fn restarted(m: &Machine, name: &str) -> Machine {
    machine_at(name, m.home.clone(), m.values.clone())
}

fn machine_at(name: &str, home: std::path::PathBuf, values: Arc<Mutex<HashMap<String, String>>>) -> Machine {
    let m = unsigned_at(name, home, values);
    m.signins.set_me(&m.me);
    m
}

/// `machine_at` as zerod starts it: its signing key not read yet (lease.rs's first round reads it).
fn unsigned_at(name: &str, home: std::path::PathBuf, values: Arc<Mutex<HashMap<String, String>>>) -> Machine {
    let signins = SignIns::open(&home);
    in_memory(&signins, &values);
    for (cli, dir) in [("claude", home.join("dot-claude")), ("codex", home.join("dot-codex"))] {
        std::fs::create_dir_all(&dir).unwrap();
        if cli == "claude" { signins.set_claude_dir(dir) } else { signins.set_codex_dir(dir) }
    }
    signins.set_in_use(Arc::new(|_: &std::path::Path| false));
    let me = format!("signing-{name}");
    Machine { signins, me, device: format!("device-{name}"), home, values }
}

/// `signins`' Keychain in `values`, never the Mac's own.
fn in_memory(signins: &SignIns, values: &Arc<Mutex<HashMap<String, String>>>) {
    let (read, write) = (values.clone(), values.clone());
    signins.set_secrets(Arc::new(move |service, account| read.lock().unwrap().get(&format!("{service}|{account}")).cloned()));
    signins.set_store(Arc::new(move |service, account, value| {
        let mut values = write.lock().unwrap();
        match value {
            Some(value) => values.insert(format!("{service}|{account}"), value.into()),
            None => values.remove(&format!("{service}|{account}")),
        };
        Ok(())
    }));
}

/// What `from` gives `to` over their link (tunnel.rs `peerSignIns`), taken.
fn give(from: &Machine, to: &Machine) -> bool {
    to.signins.take_shared(&from.device, &from.signins.shared())
}

/// A Claude login as Claude Code keeps it, ending `minutes` from now.
fn login(access: &str, refresh: &str, minutes: i64) -> Value {
    json!({"accessToken": access, "refreshToken": refresh, "expiresAt": zerod::now_ms() + minutes * 60_000,
           "refreshTokenExpiresAt": zerod::now_ms() + 28 * 86_400_000i64, "scopes": ["user:inference"], "subscriptionType": "max"})
}

/// A Claude account made on `m` (a /login in its folder): its id.
fn made(m: &Machine, first: &Value) -> String {
    made_on(&m.signins, first)
}

fn made_on(signins: &SignIns, first: &Value) -> String {
    let signin = SignIn {
        id: String::new(),
        cli: Provider::Claude,
        kind: Kind::ClaudeHome,
        label: "me@example.com".into(),
        plan: None,
        variable: None,
        pending: false,
        at_limit: None,
    };
    let id = signins.save(signin).unwrap().id;
    signins.set_claude_login(&id, first).unwrap();
    id
}

/// Its CLI refreshed it: the folder has a new login.
fn refreshed(m: &Machine, id: &str, new: &Value) {
    m.signins.set_claude_login(id, new).unwrap();
}

fn folder(m: &Machine, id: &str) -> Value {
    m.signins.claude_login(id).unwrap_or_default()
}

/// The login where `id`'s Claude Code reads it, read there and then: its folder's Keychain item on a Mac (the test's,
/// in memory), its `.credentials.json` elsewhere. In a zerod just opened, `folder` may have nothing yet: on a Mac it
/// reads the item on a thread of its own, never waited on, and a copy's only as this zerod wrote it (signins.rs
/// `claude_item_of`).
fn stored(m: &Machine, id: &str) -> Value {
    let folder = m.home.join("claude-homes").join(id);
    // A copy in a build without the Keychain (the standalone) has its file on a Mac too, until its folder has an item.
    let key = format!("{}|{}", zerod::signins::claude_keychain(Some(&folder)), zerod::signins::claude_user());
    let item = cfg!(target_os = "macos").then(|| m.values.lock().unwrap().get(&key).cloned()).flatten();
    let item = item.or_else(|| std::fs::read_to_string(folder.join(".credentials.json")).ok());
    item.and_then(|text| serde_json::from_str::<Value>(&text).ok()).map_or(Value::Null, |item| item["claudeAiOauth"].clone())
}

fn refreshes(m: &Machine, id: &str) -> bool {
    folder(m, id)["refreshToken"].is_string()
}

async fn round(m: &Machine, witness: &Fake) -> bool {
    step(&m.signins, &m.me, witness, true).await
}

async fn minutes(n: u64) {
    tokio::time::advance(Duration::from_secs(n * 60)).await
}

#[tokio::test(start_paused = true)]
async fn two_machines_racing_for_the_lease_leave_one_holder_and_the_other_never_gets_the_refresh_token() {
    let (a, b, witness) = (machine("lease-race-a"), machine("lease-race-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 5));
    a.signins.harvest(&id);
    assert!(give(&a, &b));
    assert!(!refreshes(&b, &id), "B has its access token alone: {}", folder(&b, &id));
    assert_eq!(folder(&b, &id)["accessToken"], "at-1");

    // A claims the login it made; B, its token ending in five minutes, asks for it at the same moment.
    tokio::join!(round(&a, &witness), round(&b, &witness));
    let holders: Vec<&Machine> = [&a, &b].into_iter().filter(|m| m.signins.holds(&id)).collect();
    assert_eq!(holders.len(), 1, "one holder");
    let other = if holders[0].me == a.me { &b } else { &a };
    assert!(refreshes(holders[0], &id) && !refreshes(other, &id), "only the holder's folder refreshes");
    // Each round after: still one.
    for _ in 0..3 {
        give(&a, &b);
        give(&b, &a);
        tokio::join!(round(&a, &witness), round(&b, &witness));
        minutes(1).await;
        assert!(!refreshes(other, &id) && refreshes(holders[0], &id));
    }
}

#[tokio::test(start_paused = true)]
async fn a_holder_gone_mid_life_hands_the_latest_generation_to_whoever_takes_once_its_lease_lapses() {
    let (a, b, witness) = (machine("lease-gone-a"), machine("lease-gone-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    assert!(a.signins.holds(&id) && refreshes(&a, &id));
    give(&a, &b);
    // A's Claude Code refreshes: the next generation, shared at once.
    refreshed(&a, &id, &login("at-2", "rt-2", 4));
    round(&a, &witness).await;
    assert_eq!(a.signins.lease(&id).unwrap().generation, 2);
    give(&a, &b);
    assert_eq!(folder(&b, &id)["accessToken"], "at-2");
    assert!(!refreshes(&b, &id));

    // A goes away. B's token ends in minutes, but A's lease is the witness's for five more: B waits.
    witness.cut(&a.me, true);
    round(&b, &witness).await;
    assert!(!b.signins.holds(&id) && !refreshes(&b, &id));
    minutes(6).await;
    round(&b, &witness).await;
    assert!(b.signins.holds(&id), "taken once it lapsed");
    let whole = folder(&b, &id);
    assert_eq!((whole["accessToken"].as_str(), whole["refreshToken"].as_str()), (Some("at-2"), Some("rt-2")), "the latest generation");
    let lease = b.signins.lease(&id).unwrap();
    assert_eq!((lease.epoch, lease.holder.as_deref(), lease.generation), (2, Some(b.me.as_str()), 2));
}

#[tokio::test(start_paused = true)]
async fn a_stale_holder_back_from_away_lets_go_and_takes_the_newer_generation() {
    let (a, b, witness) = (machine("lease-stale-a"), machine("lease-stale-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 4));
    round(&a, &witness).await;
    give(&a, &b);
    // A sleeps; B takes once A's lease lapses, and its Claude Code refreshes.
    witness.cut(&a.me, true);
    minutes(6).await;
    round(&b, &witness).await;
    assert!(b.signins.holds(&id));
    refreshed(&b, &id, &login("at-2", "rt-2", 480));
    round(&b, &witness).await;

    // A wakes with the witness still out of reach: the mesh's higher epoch is enough. Its folder loses the refresh
    // token, and it has B's newer generation.
    a.signins.back_from_away();
    assert!(!refreshes(&a, &id), "the access token alone until the lease is read: {}", folder(&a, &id));
    assert_eq!(folder(&a, &id)["accessToken"], "at-1");
    give(&b, &a);
    assert!(!refreshes(&a, &id), "{}", folder(&a, &id));
    assert_eq!(folder(&a, &id)["accessToken"], "at-2");
    let lease = a.signins.lease(&id).unwrap();
    assert_eq!((lease.epoch, lease.holder.as_deref(), lease.generation), (2, Some(b.me.as_str()), 2));
    // Its next round, the witness back: still B's.
    witness.cut(&a.me, false);
    round(&a, &witness).await;
    assert!(!a.signins.holds(&id) && !refreshes(&a, &id));
}

#[tokio::test(start_paused = true)]
async fn a_stale_holder_back_from_away_reads_the_witness_before_its_cli_may_refresh() {
    let (a, b, witness) = (machine("lease-back-a"), machine("lease-back-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 4));
    round(&a, &witness).await;
    give(&a, &b);
    witness.cut(&a.me, true);
    minutes(6).await;
    round(&b, &witness).await;
    assert!(b.signins.holds(&id));
    // A wakes, nothing heard over the mesh yet, the witness reachable: its renewal is refused, so it lets go.
    witness.cut(&a.me, false);
    a.signins.back_from_away();
    round(&a, &witness).await;
    assert!(!a.signins.holds(&id) && !refreshes(&a, &id));
    assert_eq!(a.signins.lease(&id).unwrap().holder.as_deref(), Some(b.me.as_str()));
}

#[tokio::test(start_paused = true)]
async fn a_holder_cut_off_from_the_witness_lets_go_before_its_lease_can_be_given_away() {
    let (a, b, witness) = (machine("lease-cut-a"), machine("lease-cut-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 4));
    round(&a, &witness).await;
    give(&a, &b);
    // A runs on, its renewals failing: it lets go within three minutes, before the witness's five are up.
    witness.cut(&a.me, true);
    for _ in 0..4 {
        minutes(1).await;
        round(&a, &witness).await;
    }
    assert!(!a.signins.holds(&id) && !refreshes(&a, &id), "let go");
    minutes(2).await;
    round(&b, &witness).await;
    assert!(b.signins.holds(&id) && refreshes(&b, &id));
    // A reaches the witness again: its renewal is refused, it stays without the refresh token.
    witness.cut(&a.me, false);
    round(&a, &witness).await;
    assert!(!a.signins.holds(&id) && !refreshes(&a, &id));
    assert_eq!(a.signins.lease(&id).unwrap().epoch, 2);
}

#[tokio::test(start_paused = true)]
async fn a_holder_lets_go_before_its_lease_lapses_however_late_the_witness_answers() {
    let (a, witness) = (machine("lease-slow"), Fake::default());
    *witness.slow.lock().unwrap() = Duration::from_secs(14);
    let id = made(&a, &login("at-1", "rt-1", 480));
    // The rounds run on the minute; each answer comes back 14 seconds after the witness granted.
    let start = Instant::now();
    let tick = |k: u32| start + Duration::from_secs(60) * k;
    round(&a, &witness).await;
    assert!(a.signins.holds(&id));
    // Renewed every two minutes, not three.
    for k in 1..=4 {
        tokio::time::advance(tick(k) - Instant::now()).await;
        round(&a, &witness).await;
    }
    assert_eq!(*witness.asked.lock().unwrap(), 3, "the first take, and renewals at minutes 2 and 4");
    witness.cut(&a.me, true);
    let until = witness.rows.lock().unwrap()[&zerod::lease::login_id(&id)].3;
    for k in 5..=10 {
        tokio::time::advance(tick(k) - Instant::now()).await;
        assert!(Instant::now() < until || !refreshes(&a, &id), "still refreshing at minute {k}, its lease lapsed");
        round(&a, &witness).await;
    }
    assert!(!a.signins.holds(&id) && !refreshes(&a, &id));
}

#[tokio::test(start_paused = true)]
async fn a_machine_whose_folder_refuses_the_whole_login_doesnt_hold_it_nor_ask_again() {
    let (a, b, witness) = (machine("lease-refuse-a"), machine("lease-refuse-b"), Fake::default());
    let signin = SignIn {
        id: String::new(),
        cli: Provider::Codex,
        kind: Kind::CodexHome,
        label: "me@example.com".into(),
        plan: None,
        variable: None,
        pending: false,
        at_limit: None,
    };
    let id = a.signins.save(signin).unwrap().id;
    let auth = json!({"auth_mode": "chatgpt", "last_refresh": "2026-12-06T10:00:00Z",
                      "tokens": {"id_token": "id-1", "access_token": "cat-1", "refresh_token": "crt-1", "account_id": "acct-1"}});
    a.signins.set_codex_login(&id, &auth).unwrap();
    round(&a, &witness).await;
    give(&a, &b);
    witness.cut(&a.me, true);
    minutes(6).await;
    // B's Codex home can't be written: granted, B doesn't hold, and asks no more.
    let home = b.home.join("codex-homes").join(&id);
    let lock = |mode| {
        for dir in [home.clone(), home.join(zerod::signins::CODEX_AUTO)] {
            if dir.is_dir() {
                std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap()
            }
        }
    };
    lock(0o555);
    b.signins.want_take(&id);
    round(&b, &witness).await;
    let asked = *witness.asked.lock().unwrap();
    b.signins.want_take(&id);
    round(&b, &witness).await;
    lock(0o755);
    assert!(!b.signins.holds(&id), "not held");
    assert_eq!(b.signins.codex_login(&id).unwrap()["tokens"]["refresh_token"], "");
    assert_eq!(*witness.asked.lock().unwrap(), asked, "not asked again");
    // Back from away, it may try again.
    b.signins.back_from_away();
    b.signins.want_take(&id);
    round(&b, &witness).await;
    assert!(b.signins.holds(&id));
    assert_eq!(b.signins.codex_login(&id).unwrap()["tokens"]["refresh_token"], "crt-1");
}

#[tokio::test(start_paused = true)]
async fn a_holder_back_after_its_lease_lapsed_with_no_one_else_takes_it_again_at_once() {
    let (a, witness) = (machine("lease-lapsed"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    assert!(a.signins.holds(&id));
    // A sleeps past its lease's life; no other machine wanted it.
    minutes(6).await;
    a.signins.back_from_away();
    assert!(!refreshes(&a, &id));
    round(&a, &witness).await;
    assert!(a.signins.holds(&id) && refreshes(&a, &id), "its renewal refused as lapsed, taken in the same round");
    assert_eq!(a.signins.lease(&id).unwrap().epoch, 1, "the same holder keeps its epoch");
}

#[tokio::test(start_paused = true)]
async fn a_machine_restarted_waits_five_minutes_of_its_holders_silence_before_the_lazy_rule() {
    let (a, b, witness) = (machine("lease-restart-a"), machine("lease-restart-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 4));
    round(&a, &witness).await;
    give(&a, &b);
    // B starts again, its token ending, the witness out of its reach: nothing heard since the restart is no silence.
    witness.cut(&b.me, true);
    let reopened = restarted(&b, "lease-restart-b");
    drop(b);
    let b = reopened;
    b.signins.back_from_away();
    round(&b, &witness).await;
    assert!(!b.signins.holds(&id) && !refreshes(&b, &id), "not at once");
    for _ in 0..4 {
        minutes(1).await;
        round(&b, &witness).await;
        assert!(!b.signins.holds(&id), "not yet");
    }
    minutes(1).await;
    round(&b, &witness).await;
    assert!(b.signins.holds(&id) && refreshes(&b, &id), "after five silent minutes");
}

/// The holder's CLI is asked for its usage when its token nears its end, which renews it before the others need it.
#[tokio::test(start_paused = true)]
async fn the_holders_cli_is_asked_to_renew_a_token_near_its_end() {
    let (a, witness) = (machine("lease-nudge"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    assert!(a.signins.holds(&id));
    a.signins.shared();
    let quiet = tokio::time::timeout(Duration::from_millis(200), a.signins.read_now.notified()).await;
    assert!(quiet.is_err(), "hours left: not asked");
    refreshed(&a, &id, &login("at-2", "rt-2", 5));
    round(&a, &witness).await;
    a.signins.shared();
    tokio::time::timeout(Duration::from_secs(1), a.signins.read_now.notified()).await.expect("five minutes left: asked now");
}

#[tokio::test(start_paused = true)]
async fn a_renewal_the_witness_refuses_strips_the_holder_at_once() {
    let (a, b, witness) = (machine("lease-refused-a"), machine("lease-refused-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    // The witness gave it to B (A was out of reach past its life, as far as the witness knows).
    let login_id = zerod::lease::login_id(&id);
    witness.rows.lock().unwrap().insert(login_id, (2, b.me.clone(), 1, Instant::now() + zerod::lease::LIFE));
    // Renewed over the mesh alone between the witness's renewals (its rate limit); refused at the next.
    round(&a, &witness).await;
    assert!(a.signins.holds(&id));
    tokio::time::advance(zerod::lease::RENEW).await;
    round(&a, &witness).await;
    assert!(!a.signins.holds(&id) && !refreshes(&a, &id));
    assert_eq!(folder(&a, &id)["accessToken"], "at-1", "its access token stays");
}

#[tokio::test(start_paused = true)]
async fn without_the_witness_a_machine_takes_only_after_five_minutes_of_its_holders_silence() {
    let (a, b, witness) = (machine("lease-lazy-a"), machine("lease-lazy-b"), Fake::default());
    witness.cut(&a.me, true);
    witness.cut(&b.me, true);
    let id = made(&a, &login("at-1", "rt-1", 4));
    round(&a, &witness).await;
    assert!(a.signins.holds(&id), "the login made here, claimed without the witness");
    give(&a, &b);
    // A renews over the mesh each minute: B, its token ending, waits.
    for _ in 0..6 {
        minutes(1).await;
        round(&a, &witness).await;
        give(&a, &b);
        round(&b, &witness).await;
        assert!(!b.signins.holds(&id) && !refreshes(&b, &id));
    }
    // A partitioned from B, still running: after five minutes of silence B takes.
    for _ in 0..4 {
        minutes(1).await;
        round(&a, &witness).await;
        round(&b, &witness).await;
        assert!(!b.signins.holds(&id), "not yet");
    }
    minutes(2).await;
    round(&b, &witness).await;
    assert!(b.signins.holds(&id) && refreshes(&b, &id));
    // The partition heals: A sees the higher epoch and lets go.
    give(&b, &a);
    assert!(!a.signins.holds(&id) && !refreshes(&a, &id));
    assert_eq!(a.signins.lease(&id).unwrap().holder.as_deref(), Some(b.me.as_str()));
}

#[tokio::test(start_paused = true)]
async fn a_task_s_401_asks_for_the_lease_at_once() {
    let (a, b, witness) = (machine("lease-401-a"), machine("lease-401-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    give(&a, &b);
    assert!(b.signins.borrowed(&id));
    witness.cut(&a.me, true);
    minutes(6).await;
    // Hours left on its token, but a task got a 401.
    round(&b, &witness).await;
    assert!(!b.signins.holds(&id), "nothing asked for");
    b.signins.want_take(&id);
    round(&b, &witness).await;
    assert!(b.signins.holds(&id) && refreshes(&b, &id));
}

/// Seen 2026-12-25: a Mac woke from four hours asleep and started a task's CLI on a borrowed login at once, before any
/// linked Mac had given it what changed meanwhile. Back from away, a CLI's start on a borrowed login waits up to
/// `lease::AWAY_WAIT` for a linked Mac to give it, once per time away; one held here waits for the lease alone.
#[tokio::test(start_paused = true)]
async fn back_from_away_a_borrowed_logins_start_waits_a_little_for_a_linked_macs_login() {
    let (a, b, witness) = (machine("away-wait-a"), machine("away-wait-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    give(&a, &b);
    let limit = zerod::lease::AWAY_WAIT;
    let at = Instant::now();
    assert!(b.signins.wait_current(&id, limit).await && at.elapsed().is_zero(), "never away: no wait");
    b.signins.back_from_away();
    let at = Instant::now();
    let given = async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        give(&a, &b);
    };
    let (current, ()) = tokio::join!(b.signins.wait_current(&id, limit), given);
    assert!(current && at.elapsed() < Duration::from_secs(3), "until it's given: {:?}", at.elapsed());
    b.signins.back_from_away();
    let at = Instant::now();
    assert!(!b.signins.wait_current(&id, limit).await && at.elapsed() >= limit, "nothing given: the bound");
    let at = Instant::now();
    b.signins.wait_current(&id, limit).await;
    assert!(at.elapsed().is_zero(), "once per time away");
    a.signins.back_from_away();
    let at = Instant::now();
    let (held, _) = tokio::join!(a.signins.wait_current(&id, limit), round(&a, &witness));
    assert!(held && a.signins.holds(&id) && at.elapsed() < Duration::from_secs(1), "held here: the lease read again");
}

/// A Mac linked to none, back from sleep: its own logins are no other machine's, so a CLI's start waits for nothing,
/// and a refusal there is no token to wait for.
#[tokio::test(start_paused = true)]
async fn a_machine_linked_to_none_back_from_sleep_starts_on_its_own_logins_at_once() {
    let a = machine("away-alone");
    let id = made(&a, &login("at-1", "rt-1", 480));
    a.signins.harvest(&id);
    a.signins.before_sleep();
    a.signins.back_from_away();
    assert!(!a.signins.borrowed(&id), "its own, never leased");
    let at = Instant::now();
    assert!(a.signins.wait_current(&id, zerod::lease::AWAY_WAIT).await && at.elapsed().is_zero());
}

#[tokio::test(start_paused = true)]
async fn a_machine_linked_to_none_asks_no_witness_and_keeps_its_login_as_it_is() {
    let (a, witness) = (machine("lease-alone"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 4));
    assert!(!step(&a.signins, &a.me, &witness, false).await);
    assert!(witness.rows.lock().unwrap().is_empty());
    assert!(refreshes(&a, &id));
}

#[tokio::test(start_paused = true)]
async fn a_codex_login_is_leased_the_same_way() {
    let (a, b, witness) = (machine("lease-codex-a"), machine("lease-codex-b"), Fake::default());
    let signin = SignIn {
        id: String::new(),
        cli: Provider::Codex,
        kind: Kind::CodexHome,
        label: "me@example.com".into(),
        plan: None,
        variable: None,
        pending: false,
        at_limit: None,
    };
    let id = a.signins.save(signin).unwrap().id;
    let auth = |access: &str, refresh: &str| {
        json!({"auth_mode": "chatgpt", "last_refresh": "2026-12-06T10:00:00Z",
               "tokens": {"id_token": "id-1", "access_token": access, "refresh_token": refresh, "account_id": "acct-1"}})
    };
    a.signins.set_codex_login(&id, &auth("cat-1", "crt-1")).unwrap();
    round(&a, &witness).await;
    give(&a, &b);
    assert_eq!(b.signins.codex_login(&id).unwrap()["tokens"]["refresh_token"], "", "the refresh token stays out of B's home");
    witness.cut(&a.me, true);
    minutes(6).await;
    b.signins.want_take(&id);
    round(&b, &witness).await;
    assert_eq!(b.signins.codex_login(&id).unwrap()["tokens"]["refresh_token"], "crt-1", "taken: B's Codex refreshes now");
    witness.cut(&a.me, false);
    round(&a, &witness).await;
    assert_eq!(a.signins.codex_login(&id).unwrap()["tokens"]["refresh_token"], "", "A let go");
}

/// A Codex ChatGPT login on `m`: its id.
fn codex_made(m: &Machine) -> String {
    let signin = SignIn {
        id: String::new(),
        cli: Provider::Codex,
        kind: Kind::CodexHome,
        label: "me@example.com".into(),
        plan: None,
        variable: None,
        pending: false,
        at_limit: None,
    };
    m.signins.save(signin).unwrap().id
}

/// Codex's auth.json, its access token a JWT ending `days` from now.
fn codex_auth(refresh: &str, days: i64) -> Value {
    let part = |v: Value| zerod::images::base64(v.to_string().as_bytes()).replace('+', "-").replace('/', "_").replace('=', "");
    let access = format!("{}.{}.sig", part(json!({"alg": "none"})), part(json!({"exp": zerod::now() + days * 86_400})));
    json!({"auth_mode": "chatgpt", "last_refresh": "2026-12-06T22:14:45Z",
           "tokens": {"id_token": "id-1", "access_token": access, "refresh_token": refresh, "account_id": "acct-1"}})
}

/// Seen 2026-12-18: the lease went to a machine that ran no Codex task, whose usage reads never renewed, so the login's
/// access token lapsed on every machine with its refresh token unspent. The holder's read renews near the end; no
/// other machine's ever does.
#[tokio::test(start_paused = true)]
async fn only_the_holder_of_a_codex_login_renews_it_and_only_near_its_end() {
    let (a, b, witness) = (machine("lease-codex-renew-a"), machine("lease-codex-renew-b"), Fake::default());
    let id = codex_made(&a);
    a.signins.set_codex_login(&id, &codex_auth("crt-1", 9)).unwrap();
    round(&a, &witness).await;
    assert!(a.signins.holds(&id));
    assert!(!a.signins.renew_due(&id), "nine days left: Codex renews it itself as tasks run");
    a.signins.set_codex_login(&id, &codex_auth("crt-1", 1)).unwrap();
    assert!(a.signins.renew_due(&id), "a day left: the holder's next read renews it");
    give(&a, &b);
    round(&b, &witness).await;
    assert!(!b.signins.renew_due(&id), "not the holder: it never renews");
    a.signins.set_codex_login(&id, &codex_auth("crt-1", -2)).unwrap();
    assert!(a.signins.renew_due(&id), "lapsed: still the holder's to renew");
}

/// A login on a machine linked to no other has no lease: its own reads renew it.
#[tokio::test(start_paused = true)]
async fn a_codex_login_never_leased_is_renewed_where_it_is() {
    let a = machine("lease-codex-renew-alone");
    let id = codex_made(&a);
    a.signins.set_codex_login(&id, &codex_auth("crt-1", 1)).unwrap();
    assert!(a.signins.renew_due(&id));
}

/// A holder whose Codex refuses to renew the login (its refresh token spent or revoked) says so once, on the account's
/// row here and on every machine it gives the login to, and stops reading its usage every minute for it; a renewal
/// that works again takes the note away everywhere.
#[tokio::test(start_paused = true)]
async fn a_renewal_codex_refuses_is_said_once_on_the_accounts_row_everywhere() {
    let (a, b, witness) = (machine("lease-codex-dead-a"), machine("lease-codex-dead-b"), Fake::default());
    let id = codex_made(&a);
    a.signins.set_codex_login(&id, &codex_auth("crt-1", -2)).unwrap();
    round(&a, &witness).await;
    give(&a, &b);
    assert!(
        !b.signins.renewal_refused(&id, "Codex couldn't renew its sign-in: Failed to refresh token: 400", true),
        "not the holder: not its to say"
    );
    assert!(!a.signins.renewal_refused(&id, "its CLI didn't answer in time", true), "no answer isn't a refusal");
    assert!(a.signins.renewal_refused(&id, "Codex couldn't renew its sign-in: Failed to refresh token: 400", true));
    assert!(!a.signins.renewal_refused(&id, "Codex couldn't renew its sign-in: Failed to refresh token: 400", true), "said once");
    assert_eq!(a.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED));
    assert_eq!(a.signins.refused_renewals(), vec![id.clone()], "signed out: the page offers Sign in again");
    // The exchanges before the refusal asked for reads: that ask taken first.
    let _ = tokio::time::timeout(Duration::from_millis(10), a.signins.read_now.notified()).await;
    let quiet = tokio::time::timeout(Duration::from_millis(200), a.signins.read_now.notified());
    a.signins.shared();
    assert!(quiet.await.is_err(), "a refused renewal isn't read again at every exchange");
    give(&a, &b);
    assert_eq!(b.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED), "said on the other machine's row too");
    assert_eq!(b.signins.refused_renewals(), vec![id.clone()], "signed out there too");
    // The lease's rounds go on, the witness answering both: the note stays where it is.
    for _ in 0..5 {
        minutes(1).await;
        round(&a, &witness).await;
        give(&a, &b);
        b.signins.want_take(&id);
        round(&b, &witness).await;
    }
    assert_eq!(a.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED), "kept through the witness's answers");
    assert_eq!(b.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED), "kept there too");
    a.signins.renewal_worked(&id);
    assert_eq!(a.signins.lease_note(&id), None);
    give(&a, &b);
    assert_eq!(b.signins.lease_note(&id), None, "gone everywhere once it renews");
    assert!(a.signins.refused_renewals().is_empty() && b.signins.refused_renewals().is_empty());
}

/// Seen 2026-12-23: three linked machines, the holder's renewal refused. A copy (no word of its own on it) gave the
/// login on without the note, a third machine took that as "renews again", then the holder's as refused, each flip a
/// change given on to every link: ~1000 flips a minute, and the links too busy with sign-ins to answer anything else.
/// Only the holder's word counts: a copy's gift leaves the note as it is.
#[tokio::test(start_paused = true)]
async fn a_copys_gift_never_undoes_the_holders_refused_renewal() {
    let (a, b, c, witness) = (machine("lease-flip-a"), machine("lease-flip-b"), machine("lease-flip-c"), Fake::default());
    let id = codex_made(&a);
    a.signins.set_codex_login(&id, &codex_auth("crt-1", -2)).unwrap();
    round(&a, &witness).await;
    give(&a, &c);
    assert!(a.signins.renewal_refused(&id, "Codex couldn't renew its sign-in: Failed to refresh token: 400", true));
    give(&a, &b);
    assert_eq!(b.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED));
    for _ in 0..3 {
        assert!(!give(&c, &b), "a copy's gift changes nothing");
        assert!(!give(&a, &b), "nor the holder's, said again");
    }
    assert_eq!(b.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED));
    a.signins.renewal_worked(&id);
    give(&a, &b);
    assert_eq!(b.signins.lease_note(&id), None, "the holder's word that it renews again");
}

/// Codex account `id` signed in again on `m` (signins.rs `signed_in_again`): a pending sign-in's login goes into it.
fn codex_signed_in_again(m: &Machine, id: &str, login: &Value) {
    let pending = m.signins.save(SignIn { id: String::new(), pending: true, ..m.signins.get(id).unwrap() }).unwrap().id;
    let folder = m.signins.folder(Provider::Codex, &pending).unwrap();
    std::fs::write(folder.join("auth.json"), login.to_string()).unwrap();
    m.signins.signed_in_again(&pending, id, None, None).unwrap();
}

/// Seen 2026-12-24: the user signed a refused account in again on the holder; its row said "couldn't be renewed" here
/// and on every linked machine until its next due read, minutes later. A new sign-in takes the note away at once,
/// everywhere, and its usage is read now; a refusal after it says so again.
#[tokio::test(start_paused = true)]
async fn a_new_sign_in_takes_a_refused_renewals_note_away_at_once_everywhere() {
    let (a, b, witness) = (machine("lease-codex-again-a"), machine("lease-codex-again-b"), Fake::default());
    let id = codex_made(&a);
    a.signins.set_codex_login(&id, &codex_auth("crt-1", -2)).unwrap();
    round(&a, &witness).await;
    give(&a, &b);
    assert!(a.signins.renewal_refused(&id, "Codex couldn't renew its sign-in: Failed to refresh token: 400", true));
    give(&a, &b);
    assert_eq!(b.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED));
    let _ = tokio::time::timeout(Duration::from_millis(10), a.signins.read_now.notified()).await;
    let read = tokio::time::timeout(Duration::from_millis(200), a.signins.read_now.notified());
    codex_signed_in_again(&a, &id, &codex_auth("crt-2", 10));
    assert!(read.await.is_ok(), "its usage read now");
    assert_eq!(a.signins.lease_note(&id), None, "gone here at once");
    assert_eq!(a.signins.choose(Provider::Codex, zerod::now(), None).map(|s| s.id), Some(id.clone()), "chosen again");
    give(&a, &b);
    assert_eq!(b.signins.lease_note(&id), None, "and on the linked machine");
    a.signins.set_codex_login(&id, &codex_auth("crt-2", -2)).unwrap();
    assert!(a.signins.renewal_refused(&id, "Codex couldn't renew its sign-in: Failed to refresh token: 400", true), "refused again");
    assert_eq!(a.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED));
}

/// The same signed in again on a machine that doesn't hold its lease: the note goes there at once and the holder's
/// word on the old login doesn't bring it back; the holder, given the new login, takes its note away too.
#[tokio::test(start_paused = true)]
async fn a_new_sign_in_where_the_lease_isnt_isnt_undone_by_the_holders_word_on_the_old_login() {
    let (a, b, witness) = (machine("lease-codex-again-elsewhere-a"), machine("lease-codex-again-elsewhere-b"), Fake::default());
    let id = codex_made(&a);
    a.signins.set_codex_login(&id, &codex_auth("crt-1", -2)).unwrap();
    round(&a, &witness).await;
    give(&a, &b);
    round(&b, &witness).await;
    assert!(a.signins.renewal_refused(&id, "Codex couldn't renew its sign-in: Failed to refresh token: 400", true));
    give(&a, &b);
    assert_eq!(b.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED));
    codex_signed_in_again(&b, &id, &codex_auth("crt-2", 10));
    assert_eq!(b.signins.lease_note(&id), None, "gone here at once");
    give(&a, &b);
    assert_eq!(b.signins.lease_note(&id), None, "the holder's word on the old login doesn't bring it back");
    give(&b, &a);
    assert_eq!(a.signins.lease_note(&id), None, "the holder, given the new login, says so too");
    give(&a, &b);
    assert_eq!(b.signins.lease_note(&id), None);
}

/// The user signs the account in again on a machine that doesn't hold its lease (the holder's refresh token dead): the
/// new login reaches the holder's folder, which refreshes it from then on, and this machine keeps its new access token.
#[tokio::test(start_paused = true)]
async fn a_sign_in_again_where_the_lease_isnt_reaches_the_holders_folder() {
    let (a, b, witness) = (machine("lease-again-a"), machine("lease-again-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    give(&a, &b);
    round(&b, &witness).await;
    assert!(!refreshes(&b, &id));
    refreshed(&b, &id, &login("at-new", "rt-new", 480));
    round(&b, &witness).await;
    assert!(!refreshes(&b, &id), "not the holder: its folder lets go of the refresh token");
    assert_eq!(folder(&b, &id)["accessToken"], "at-new", "its own new access token kept");
    give(&b, &a);
    assert!(a.signins.holds(&id));
    assert_eq!(folder(&a, &id)["refreshToken"], "rt-new", "the holder's folder has the new login");
    round(&a, &witness).await;
    give(&a, &b);
    assert_eq!(folder(&b, &id)["accessToken"], "at-new");
}

/// A Claude login as Claude Code leaves it at its fixed end (`refreshTokenExpiresAt`; an item seen 2027-01-02): both
/// tokens empty, its expiry 0, `loginEnded` set.
fn ended_login() -> Value {
    json!({"accessToken": "", "refreshToken": "", "expiresAt": 0, "loginEnded": "time_limit", "refreshTokenExpiresAt": zerod::now_ms() - 60_000,
           "scopes": ["user:inference"], "subscriptionType": "max"})
}

/// Seen 2027-01-02: a Claude login reached its fixed end on its holder. A linked Mac wrote its own older, expired access
/// token back over what its Claude Code had, and its task failed on a 401 instead of being signed out. An ended login
/// is signed out on every machine: no older login is written over it, no witness is asked for it, no task starts as it.
#[tokio::test(start_paused = true)]
async fn a_login_at_its_end_is_signed_out_everywhere_and_no_older_copy_is_written_back() {
    let (a, b, c, witness) = (machine("lease-ended-a"), machine("lease-ended-b"), machine("lease-ended-c"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    give(&a, &b);
    give(&a, &c);
    assert_eq!(folder(&c, &id)["accessToken"], "at-1");
    // Its end: Claude Code marks it on A, and on B, refused there too. C's folder has the old access token still.
    refreshed(&a, &id, &ended_login());
    refreshed(&b, &id, &ended_login());
    round(&a, &witness).await;
    assert!(a.signins.ended(&id), "the holder knows");
    assert!(!a.signins.holds(&id), "and lets go: there's nothing to renew");
    let asked = *witness.asked.lock().unwrap();
    for _ in 0..2 {
        give(&a, &b);
        give(&a, &c);
        round(&b, &witness).await;
        round(&c, &witness).await;
        b.signins.back_from_away();
        c.signins.back_from_away();
        round(&a, &witness).await;
        minutes(1).await;
    }
    assert_eq!(*witness.asked.lock().unwrap(), asked, "no witness asked for an ended login");
    for m in [&a, &b] {
        assert_eq!(stored(m, &id)["loginEnded"], "time_limit", "no older login written over its end: {}", stored(m, &id));
    }
    assert_eq!(stored(&c, &id)["accessToken"], "at-1", "C's folder as it was");
    for m in [&a, &b, &c] {
        assert!(m.signins.ended(&id), "{} knows it ended", m.me);
        assert!(m.signins.refused_renewals().contains(&id), "its row says signed out");
        assert_eq!(m.signins.lease_note(&id).as_deref(), Some(zerod::lease::RENEWAL_REFUSED));
        assert!(m.signins.choose(Provider::Claude, zerod::now(), None).is_none(), "no task starts as it");
    }
}

/// The same with its holder silent (away, or an older zerod): a linked Mac knows the end from its own whole login's
/// date, writes nothing over its folder, and asks no witness for it.
#[tokio::test(start_paused = true)]
async fn a_login_past_its_end_date_is_ended_from_the_whole_login_alone() {
    let (a, b, witness) = (machine("lease-end-date-a"), machine("lease-end-date-b"), Fake::default());
    let mut first = login("at-1", "rt-1", 480);
    first["refreshTokenExpiresAt"] = json!(zerod::now_ms() - 60_000);
    let id = made(&a, &first);
    a.signins.harvest(&id);
    let mut given = a.signins.shared();
    for entry in given["logins"].as_array_mut().unwrap() {
        entry.as_object_mut().unwrap().remove("ended");
    }
    b.signins.take_shared(&a.device, &given);
    refreshed(&b, &id, &json!({"accessToken": "", "refreshToken": "", "expiresAt": 0}));
    b.signins.back_from_away();
    round(&b, &witness).await;
    assert_eq!(stored(&b, &id)["accessToken"], "", "nothing written over its folder: {}", stored(&b, &id));
    assert!(b.signins.ended(&id));
    assert_eq!(*witness.asked.lock().unwrap(), 0, "no witness asked");
    assert!(b.signins.choose(Provider::Claude, zerod::now(), None).is_none());
}

/// Who Claude Code says folder `id` on `m` is signed in as (its `.claude.json`).
fn claude_account(m: &Machine, id: &str, email: &str) {
    let folder = m.home.join("claude-homes").join(id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(".claude.json"), json!({"oauthAccount": {"emailAddress": email}}).to_string()).unwrap();
}

/// Claude account `id` signed in again on `m` as `email`: a pending sign-in runs Claude Code's /login in its own folder,
/// then its login goes to the account (signins.rs `signed_in_again`).
fn claude_signed_in_again(m: &Machine, id: &str, login: &Value, email: &str) -> Result<SignIn, String> {
    let pending = m.signins.save(SignIn { id: String::new(), pending: true, ..m.signins.get(id).unwrap() }).unwrap().id;
    m.signins.set_claude_login(&pending, login).unwrap();
    claude_account(m, &pending, email);
    m.signins.signed_in_again(&pending, id, None, None)
}

/// Signed in again as another account: refused in zerod's words, the old login left as it was (signed out), the other
/// account never taking its id, tasks or default.
#[tokio::test(start_paused = true)]
async fn a_claude_login_signed_in_again_as_another_account_is_refused_and_left_as_it_was() {
    let (a, witness) = (machine("lease-again-other"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    claude_account(&a, &id, "me@example.com");
    round(&a, &witness).await;
    refreshed(&a, &id, &ended_login());
    round(&a, &witness).await;
    let refused = claude_signed_in_again(&a, &id, &login("at-other", "rt-other", 480), "other@example.com");
    assert_eq!(refused.unwrap_err(), "This signed in as other@example.com, not me@example.com: add it as a new account instead");
    assert!(a.signins.ended(&id), "still signed out");
    assert_eq!(stored(&a, &id)["loginEnded"], "time_limit", "its folder as it was: {}", stored(&a, &id));
}

/// Seen 2027-01-02: to sign an ended login in again, the user had to remove it and add it anew: new ids, and 27 tasks
/// left on the old ones. Signed in again, it's the same account: its id and default kept, signed in again at once, its
/// new login taken under the lease, and given to the linked machines, whose older word of its end doesn't undo it.
#[tokio::test(start_paused = true)]
async fn a_claude_login_signed_in_again_keeps_its_id_and_reaches_every_machine() {
    let (a, b, witness) = (machine("lease-ended-again-a"), machine("lease-ended-again-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    a.signins.set_default(Provider::Claude, &id).unwrap();
    round(&a, &witness).await;
    give(&a, &b);
    refreshed(&a, &id, &ended_login());
    round(&a, &witness).await;
    give(&a, &b);
    assert!(b.signins.ended(&id));
    claude_account(&b, &id, "me@example.com");
    claude_signed_in_again(&b, &id, &login("at-new", "rt-new", 480), "Me@example.com").unwrap();
    assert!(!b.signins.ended(&id) && b.signins.refused_renewals().is_empty(), "signed in again at once");
    assert_eq!(b.signins.list().len(), 1, "the pending sign-in gone, the account kept");
    assert_eq!(b.signins.choose(Provider::Claude, zerod::now(), None).map(|s| s.id), Some(id.clone()), "chosen again");
    give(&a, &b);
    assert!(!b.signins.ended(&id), "A's word on the old login doesn't end the new one");
    // A's lease on the ended login lapses unrenewed; B asks for it at its next round.
    round(&b, &witness).await;
    minutes(6).await;
    round(&b, &witness).await;
    assert!(b.signins.holds(&id) && refreshes(&b, &id), "its new login taken under the lease: {}", folder(&b, &id));
    give(&b, &a);
    assert!(!a.signins.ended(&id) && a.signins.refused_renewals().is_empty());
    assert_eq!(folder(&a, &id)["accessToken"], "at-new");
    assert!(!refreshes(&a, &id));
    assert_eq!(a.signins.default_for(Provider::Claude).map(|s| s.id), Some(id.clone()), "still the default");
    assert_eq!(a.signins.choose(Provider::Claude, zerod::now(), None).map(|s| s.id), Some(id));
}

/// Settings › Agents says when each Claude login signs out (`endsAt`): its fixed end, known where it was made and on
/// every linked machine, whose folders have the access token alone.
#[tokio::test(start_paused = true)]
async fn a_claude_logins_end_date_is_known_on_every_machine() {
    let (a, b) = (machine("lease-ends-a"), machine("lease-ends-b"));
    let first = login("at-1", "rt-1", 480);
    let (id, end) = (made(&a, &first), first["refreshTokenExpiresAt"].as_i64());
    assert_eq!(a.signins.login_ends(&id), end, "from its folder, no whole login kept yet");
    a.signins.harvest(&id);
    give(&a, &b);
    assert!(folder(&b, &id).get("refreshTokenExpiresAt").is_none(), "B's folder has the access token alone");
    assert_eq!(b.signins.login_ends(&id), end, "from the whole login kept there");
}

/// Zero tells the user once, three days before, that a Claude login made on this machine ends: never for one with
/// longer to go, never twice for the same end, and never from a machine that has only a copy of it.
#[tokio::test(start_paused = true)]
async fn a_claude_login_ending_within_three_days_is_warned_of_once_where_it_was_made() {
    let (a, b) = (machine("lease-warn-a"), machine("lease-warn-b"));
    let mut soon = login("at-1", "rt-1", 480);
    soon["refreshTokenExpiresAt"] = json!(zerod::now_ms() + 2 * 86_400_000);
    let (ending, later) = (made(&a, &soon), made(&a, &login("at-2", "rt-2", 480)));
    let end = soon["refreshTokenExpiresAt"].as_i64().unwrap();
    assert_eq!(a.signins.end_warnings(zerod::now_ms()), [("me@example.com".to_string(), end)], "the one ending soon alone");
    assert!(a.signins.end_warnings(zerod::now_ms()).is_empty(), "once");
    for id in [&ending, &later] {
        a.signins.harvest(id);
    }
    give(&a, &b);
    assert!(b.signins.end_warnings(zerod::now_ms()).is_empty(), "never from a copy");
    assert!(restarted(&a, "lease-warn-a").signins.end_warnings(zerod::now_ms()).is_empty(), "kept as told");
}

/// A refresh the Keychain wouldn't keep (locked, refused) is never stripped from the folder for an older login: the
/// newest is what the machine keeps and gives on, until a write takes.
#[tokio::test(start_paused = true)]
async fn a_refresh_the_keychain_wont_keep_is_still_the_login_kept_and_given_on() {
    let (a, witness) = (machine("lease-store-fails"), Fake::default());
    // A Codex login: its folder is a file on every system, so only the store refuses.
    let id = codex_made(&a);
    a.signins.set_codex_login(&id, &codex_auth("crt-1", 9)).unwrap();
    round(&a, &witness).await;
    assert!(a.signins.holds(&id));
    let (read, refusing) = (a.values.clone(), Arc::new(std::sync::atomic::AtomicBool::new(true)));
    let write = a.values.clone();
    let refuses = refusing.clone();
    a.signins.set_secrets(Arc::new(move |service, account| read.lock().unwrap().get(&format!("{service}|{account}")).cloned()));
    a.signins.set_store(Arc::new(move |service, account, value| {
        if refuses.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("the Keychain is locked".into());
        }
        let mut values = write.lock().unwrap();
        match value {
            Some(value) => values.insert(format!("{service}|{account}"), value.into()),
            None => values.remove(&format!("{service}|{account}")),
        };
        Ok(())
    }));
    let newer = codex_auth("crt-2", 8);
    a.signins.set_codex_login(&id, &newer).unwrap();
    let codex = |m: &Machine| m.signins.codex_login(&id).unwrap();
    a.signins.before_sleep();
    assert_eq!(codex(&a)["tokens"]["refresh_token"], "", "let go: the folder has its access token alone");
    assert_eq!(codex(&a)["tokens"]["access_token"], newer["tokens"]["access_token"], "the newest access token, not the store's");
    let given = a.signins.shared();
    let entry = given["logins"].as_array().unwrap().iter().find(|l| l["signin"]["id"] == id).unwrap().clone();
    assert_eq!(entry["codex"]["tokens"]["refresh_token"], "crt-2", "the newest refresh token is kept, and given on whole");
    refusing.store(false, std::sync::atomic::Ordering::Relaxed);
    a.signins.back_from_away();
    round(&a, &witness).await;
    assert_eq!(codex(&a)["tokens"]["refresh_token"], "crt-2", "held again: the newest whole login back in the folder");
}

/// The witness's signature, as the account server checks it (g5-vector.json, apps/account/test/vector.test.ts).
#[test]
fn a_lease_ask_is_signed_as_the_witness_checks_it() {
    let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 1);
    let key = ed25519_dalek::SigningKey::from_bytes(&seed);
    let ask = Ask { login: "ab".repeat(32), want: "take", epoch: 3, generation: 7 };
    let body = zerod::lease::signed(&key, "https://console.withzero.dev", &ask, 1_765_900_000_000);
    assert_eq!(
        body,
        json!({"signing": "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=", "login": "ab".repeat(32), "want": "take", "epoch": 3,
               "generation": 7, "at": 1_765_900_000_000i64,
               "signature": "/9kX9x69NeUc8HsoTtj03LtPbBjSU2ITGW6mbhP7yY1ldiZ+/w+eqQd/xcMtSofiIeQw2Vs7LQt/P9QJaetpBw=="})
    );
}

/// The witness's answers as curl prints them: a row on a 200; busy on a 429 (its limit) or a 400 (a clock off, a
/// signature it can't check); on no account on a 403; none a lapse nor the lazy rule. Anything else is no witness.
#[test]
fn the_witness_answers_a_row_only_on_a_200() {
    let row = r#"{"held":true,"epoch":2,"holder":"k","generation":5,"until":1}"#;
    assert_eq!(
        zerod::lease::answered(&format!("{row}\n200")),
        Answer::Row(Row { held: true, epoch: 2, holder: Some("k".into()), generation: 5 })
    );
    for status in ["429", "400"] {
        assert_eq!(zerod::lease::answered(&format!("{{\"error\":\"no\"}}\n{status}")), Answer::Busy, "{status}");
    }
    // On no account: its own answer, busy in the round and said on the sign-in's row.
    assert_eq!(zerod::lease::answered("{\"message\":\"that machine is on no account\"}\n403"), Answer::NotInAccount);
    for status in ["500", "000"] {
        assert_eq!(zerod::lease::answered(&format!("{{\"error\":\"no\"}}\n{status}")), Answer::Away, "{status}");
    }
    assert_eq!(zerod::lease::answered(""), Answer::Away);
}

/// What the witness is told of a login: a hash of its sign-in's id, never a token.
#[test]
fn the_witness_never_sees_a_token() {
    let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
    let ask = Ask { login: zerod::lease::login_id("abc123"), want: "renew", epoch: 1, generation: 1 };
    let body = zerod::lease::signed(&key, zerod::lease::ORIGIN, &ask, 1).to_string();
    assert!(!body.contains("abc123"));
    assert_eq!(ask.login.len(), 64);
}

/// The whole login crosses the link zerod to zerod, and nothing else: never the socket's answers, never an event.
#[tokio::test]
async fn a_shared_login_s_tokens_are_never_on_the_socket_or_in_an_event() {
    use crate::federation::{mac, pair, plug};
    use crate::tunnel::call;
    let (a, b) = (mac("lease-socket-a").await, mac("lease-socket-b").await);
    pair(&a, &b);
    let mut events = Vec::new();
    for m in [&a, &b] {
        let values: Arc<Mutex<HashMap<String, String>>> = Arc::default();
        let (read, write) = (values.clone(), values);
        let signins = &m.zerod.daemon.signins;
        signins.set_secrets(Arc::new(move |s, acc| read.lock().unwrap().get(&format!("{s}|{acc}")).cloned()));
        signins.set_store(Arc::new(move |s, acc, v| {
            let mut values = write.lock().unwrap();
            match v {
                Some(v) => values.insert(format!("{s}|{acc}"), v.into()),
                None => values.remove(&format!("{s}|{acc}")),
            };
            Ok(())
        }));
        let own = m.home.join("dot-claude");
        std::fs::create_dir_all(&own).unwrap();
        signins.set_claude_dir(own);
        signins.set_me(&m.device());
        events.push(m.zerod.notices.subscribe());
    }
    let signin = SignIn {
        id: String::new(),
        cli: Provider::Claude,
        kind: Kind::ClaudeHome,
        label: "me@example.com".into(),
        plan: None,
        variable: None,
        pending: false,
        at_limit: None,
    };
    let id = b.zerod.daemon.signins.save(signin).unwrap().id;
    b.zerod.daemon.signins.set_claude_login(&id, &login("at-secret", "rt-secret", 480)).unwrap();
    let witness = Fake::default();
    step(&b.zerod.daemon.signins, &b.device(), &witness, true).await;
    let (_ab, _ba) = (plug(&a, &b), plug(&b, &a));
    for _ in 0..500 {
        if a.zerod.daemon.signins.lease(&id).is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(a.zerod.daemon.signins.lease(&id).unwrap().holder, Some(b.device()), "the lease reached A");
    for m in [&a, &b] {
        let listed = call(&m.socket, json!({"op": "signIns"})).await.unwrap().to_string();
        assert!(!listed.contains("rt-secret") && !listed.contains("at-secret"), "{listed}");
        let refused = call(&m.socket, json!({"op": "peerSignIns"})).await.unwrap_err();
        assert!(!refused.contains("secret"), "{refused}");
    }
    // Events are names alone ("signins"): nothing of a value.
    for mut heard in events {
        while let Ok(name) = heard.try_recv() {
            assert!(!name.contains("secret"));
        }
    }
}

/// On a Mac, Claude Code keeps a /login it refreshes in its folder's Keychain item: a lease taken writes the whole
/// login there, and a lease lost takes the refresh token out of it, the access token staying.
#[cfg(target_os = "macos")]
#[tokio::test(start_paused = true)]
async fn on_a_mac_the_holders_claude_code_item_has_the_whole_login_and_loses_its_refresh_token_with_the_lease() {
    let (a, b, witness) = (machine("lease-item-a"), machine("lease-item-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 4));
    round(&a, &witness).await;
    give(&a, &b);
    let item = |m: &Machine| -> Value {
        let service = zerod::signins::claude_keychain(Some(&m.home.join("claude-homes").join(&id)));
        let text = m.values.lock().unwrap().get(&format!("{service}|{}", zerod::signins::claude_user())).cloned().unwrap_or_default();
        serde_json::from_str::<Value>(&text).unwrap_or_default()["claudeAiOauth"].clone()
    };
    assert_eq!(item(&a)["refreshToken"], "rt-1");
    assert!(item(&b)["refreshToken"].is_null(), "B's item: the access token alone");
    witness.cut(&a.me, true);
    minutes(6).await;
    round(&b, &witness).await;
    assert_eq!((item(&b)["accessToken"].as_str(), item(&b)["refreshToken"].as_str()), (Some("at-1"), Some("rt-1")), "taken: whole");
    witness.cut(&a.me, false);
    round(&a, &witness).await;
    assert!(item(&a)["refreshToken"].is_null() && item(&a)["accessToken"] == "at-1", "lost: the access token alone");
}

/// Seen 2026-12-25 on a linked Mac running the standalone: Claude Code had made a Keychain item of its own in a copy's
/// folder at 14:10 and read only that from then on, while Zero wrote the holder's renewals into the folder's file; a
/// task there woke at 23:11 on the item's old token, refused as revoked. A copy's folder with an item gets them there.
#[cfg(target_os = "macos")]
#[tokio::test(start_paused = true)]
async fn a_copys_folder_with_a_claude_code_item_of_its_own_gets_the_holders_renewals_there() {
    let (a, b, witness) = (machine("copy-item-a"), machine("copy-item-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    give(&a, &b);
    let key =
        format!("{}|{}", zerod::signins::claude_keychain(Some(&b.home.join("claude-homes").join(&id))), zerod::signins::claude_user());
    // Claude Code starts in B's folder and saves its item, the login it read and a server's sign-in of its own.
    b.signins.environment(&b.signins.get(&id).unwrap()).unwrap();
    let server = json!({"accessToken": "mcp-1", "refreshToken": "mcp-r", "expiresAt": zerod::now_ms() + 3_600_000});
    let theirs = json!({"claudeAiOauth": folder(&b, &id), "mcpOAuth": {"linear|ab12": server}});
    b.values.lock().unwrap().insert(key.clone(), theirs.to_string());
    refreshed(&a, &id, &login("at-2", "rt-2", 480));
    round(&a, &witness).await;
    give(&a, &b);
    let item: Value = serde_json::from_str(&b.values.lock().unwrap()[&key]).unwrap();
    assert_eq!(item["claudeAiOauth"]["accessToken"], "at-2", "the holder's renewal, where Claude Code reads it");
    assert!(item["claudeAiOauth"]["refreshToken"].is_null(), "never the refresh token");
    assert_eq!(item["mcpOAuth"]["linear|ab12"], server, "its own server's sign-in kept");
    assert_eq!(folder(&b, &id)["accessToken"], "at-2", "read back from there");
}

/// As on the M1 (2026-12-25): the copy here is the holder's latest, but Claude Code's item made before the last renewal
/// holds a revoked token. The holder's next gift, the same login again, puts the current one in the item.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_claude_code_item_older_than_its_copy_gets_the_current_login_at_the_next_gift() {
    let (a, b, witness) = (machine("stale-item-a"), machine("stale-item-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    give(&a, &b);
    let key =
        format!("{}|{}", zerod::signins::claude_keychain(Some(&b.home.join("claude-homes").join(&id))), zerod::signins::claude_user());
    let stale = json!({"claudeAiOauth": folder(&b, &id)});
    refreshed(&a, &id, &login("at-2", "rt-2", 480));
    round(&a, &witness).await;
    give(&a, &b);
    assert_eq!(folder(&b, &id)["accessToken"], "at-2", "the copy is current");
    // Claude Code starts in B's folder, and its item holds what it read before the renewal.
    b.signins.environment(&b.signins.get(&id).unwrap()).unwrap();
    b.values.lock().unwrap().insert(key.clone(), stale.to_string());
    round(&a, &witness).await;
    give(&a, &b);
    let item: Value = serde_json::from_str(&b.values.lock().unwrap()[&key]).unwrap();
    assert_eq!(item["claudeAiOauth"]["accessToken"], "at-2", "the current login, where Claude Code reads it");
}

/// curl as the witness's client runs it: each config it was given, and canned answers in turn.
#[derive(Default)]
struct Curl {
    answers: Mutex<Vec<String>>,
    asked: Mutex<Vec<(Vec<String>, String)>>,
}

impl zerod::integrations::Fetcher for Curl {
    fn run(&self, argv: Vec<String>, stdin: Option<String>) -> Fut<'_, Result<String, String>> {
        self.asked.lock().unwrap().push((argv, stdin.unwrap_or_default()));
        let answer = self.answers.lock().unwrap().remove(0);
        Box::pin(async move { Ok(answer) })
    }
}

/// The account server's witness asked as it takes it: the signed body POSTed as JSON to its lease path, no cookie nor
/// Origin, the status read back from curl.
#[tokio::test]
async fn the_console_posts_the_signed_ask_as_json_and_reads_the_status() {
    let home = crate::common::temp_dir("lease-console");
    let curl = Arc::new(Curl::default());
    let row = r#"{"held":true,"epoch":2,"holder":"k","generation":5,"until":1}"#;
    *curl.answers.lock().unwrap() = vec![format!("{row}\n200"), "{\"message\":\"slow down\"}\n429".into()];
    let mut zerod = crate::tunnel::zerod_in(&home);
    zerod.integrations = zerod::integrations::Integrations::open(&home, curl.clone());
    let console = zerod::lease::Console { zerod: zerod.clone(), origin: "https://witness.test".into() };
    let ask = Ask { login: zerod::lease::login_id("abc"), want: "take", epoch: 1, generation: 2 };
    assert_eq!(console.ask("", &ask).await, Answer::Row(Row { held: true, epoch: 2, holder: Some("k".into()), generation: 5 }));
    assert_eq!(console.ask("", &ask).await, Answer::Busy);

    let (argv, config) = curl.asked.lock().unwrap()[0].clone();
    assert_eq!(argv, ["curl", "-sS", "-K", "-"]);
    assert!(config.contains("url = \"https://witness.test/api/auth/zero/lease\"\n"), "{config}");
    assert!(config.contains("header = \"Content-Type: application/json\"\n"));
    assert!(config.contains("write-out = \"\\n%{http_code}\"\n"));
    assert!(!config.to_lowercase().contains("cookie") && !config.to_lowercase().contains("origin:"));
    let data = config.lines().find_map(|l| l.strip_prefix("data = \"")).unwrap().trim_end_matches('"');
    let body: Value = serde_json::from_str(&data.replace("\\\"", "\"").replace("\\\\", "\\")).unwrap();
    let key = zerod::account::signing(&zerod).unwrap();
    assert_eq!(body, zerod::lease::signed(&key, "https://witness.test", &ask, body["at"].as_i64().unwrap()));
}

/// The account server as the real one answers a lease ask (apps/account/src/zero.ts `zeroLease`): its signature
/// checked, then the device table looked up by signing key (filled by the statements of G1's attach), a key with no
/// row refused 403 "that machine is on no account", and any other answered 200 with the lease as `Fake` keeps it.
#[derive(Default)]
struct AccountServer {
    devices: Mutex<HashSet<String>>,
    lease: Fake,
}

impl AccountServer {
    /// A Mac attached to an account: its statement checked as the account server checks it, its row kept.
    fn attach(&self, origin: &str, email: &str, challenge: &str, statement: &Value) {
        let text = |field: &str| statement[field].as_str().unwrap().to_string();
        let key: [u8; 32] = zerod::images::unbase64(&text("signing")).unwrap().try_into().unwrap();
        let signature: [u8; 64] = zerod::images::unbase64(&text("signature")).unwrap().try_into().unwrap();
        let body = zerod::account::fields(&[email, challenge, &text("signing"), &text("noise"), &text("relay"), &text("mac")]);
        let scope = zerod::account::scope(origin);
        assert!(zerod::mesh::verify(&key, zerod::mesh::Context::AccountDevice, &scope, &body, &signature), "a statement that checks");
        self.devices.lock().unwrap().insert(text("signing"));
    }

    fn answer(&self, config: &str) -> String {
        let data = config.lines().find_map(|l| l.strip_prefix("data = \"")).unwrap().trim_end_matches('"');
        let ask: Value = serde_json::from_str(&data.replace("\\\"", "\"").replace("\\\\", "\\")).unwrap();
        let (signing, login, want) = (ask["signing"].as_str().unwrap(), ask["login"].as_str().unwrap(), ask["want"].as_str().unwrap());
        let (epoch, generation, at) = (ask["epoch"].as_u64().unwrap(), ask["generation"].as_u64().unwrap(), ask["at"].as_i64().unwrap());
        let key: [u8; 32] = zerod::images::unbase64(signing).unwrap().try_into().unwrap();
        let signature: [u8; 64] = zerod::images::unbase64(ask["signature"].as_str().unwrap()).unwrap().try_into().unwrap();
        let body = zerod::account::fields(&[signing, login, want, &epoch.to_string(), &generation.to_string(), &at.to_string()]);
        let scope = zerod::account::scope(zerod::lease::ORIGIN);
        if !zerod::mesh::verify(&key, zerod::mesh::Context::Lease, &scope, &body, &signature) {
            return "{\"message\":\"the machine's signature doesn't check\"}\n400".into();
        }
        if !self.devices.lock().unwrap().contains(signing) {
            return "{\"message\":\"that machine is on no account\"}\n403".into();
        }
        let want = match want {
            "take" => "take",
            "renew" => "renew",
            _ => "read",
        };
        let Answer::Row(row) = self.lease.decide(signing, &Ask { login: login.into(), want, epoch, generation }) else { unreachable!() };
        format!("{}\n200", json!({"held": row.held, "epoch": row.epoch, "holder": row.holder, "generation": row.generation, "until": 0}))
    }
}

impl zerod::integrations::Fetcher for AccountServer {
    fn run(&self, _: Vec<String>, stdin: Option<String>) -> Fut<'_, Result<String, String>> {
        let answer = self.answer(&stdin.unwrap_or_default());
        Box::pin(async move { Ok(answer) })
    }
}

/// A test zerod whose sign-ins keep their values in memory, never the Mac's Keychain, and a login made on it.
fn with_login(zerod: &zerod::server::Zerod) -> String {
    in_memory(&zerod.daemon.signins, &Arc::default());
    made_on(&zerod.daemon.signins, &login("at-1", "rt-1", 4))
}

/// `zerod`'s lease round with the account server as its witness, signed with its own key, as `lease::run` makes it.
async fn console_round(zerod: &zerod::server::Zerod, home: &std::path::Path, server: &Arc<AccountServer>) {
    let mut asking = zerod.clone();
    asking.integrations = zerod::integrations::Integrations::open(home, server.clone());
    let me = zerod::images::base64(zerod::account::signing(zerod).unwrap().verifying_key().as_bytes());
    zerod.daemon.signins.set_me(&me);
    let console = zerod::lease::Console { zerod: asking, origin: zerod::lease::ORIGIN.into() };
    step(&zerod.daemon.signins, &me, &console, true).await;
}

/// G1's attach is what lets a machine take a lease: one attached through the account (its statement, so its device row
/// at the witness) takes and is answered 200; one on no account is answered 403, which is busy (never the lazy rule),
/// and its sign-in's row says why, for the page.
#[tokio::test]
async fn an_attached_machine_takes_the_lease_and_one_on_no_account_is_told_why_and_waits() {
    let server = Arc::new(AccountServer::default());
    let (attached_home, alone_home) = (crate::common::temp_dir("lease-attached"), crate::common::temp_dir("lease-unattached"));
    let relay = crate::tunnel::relay().await;
    let (attached_socket, attached) = crate::tunnel::zerod_at(&attached_home).await;
    zerod::tunnel::start_remote(&attached, &relay.url).expect("a relay on this machine");
    crate::tunnel::until(&attached_socket, |s| s["status"] == "connected").await;
    let (email, challenge) = ("user@example.com", "000000000000000000000000000000000000000000000000000000000000002a");
    let ask = json!({"origin": zerod::lease::ORIGIN, "email": email, "challenge": challenge});
    let statement = zerod::account::op(&attached, "accountStatement", &ask, "", "A page").await.unwrap();
    server.attach(zerod::lease::ORIGIN, email, challenge, &statement);

    let id = with_login(&attached);
    console_round(&attached, &attached_home, &server).await;
    assert!(attached.daemon.signins.holds(&id), "taken: answered 200");
    let listed = crate::tunnel::call(&attached_socket, json!({"op": "signIns"})).await.unwrap();
    assert!(listed["lease"].get(&id).is_none(), "nothing to say: {}", listed["lease"]);

    let (alone_socket, alone) = crate::tunnel::zerod_at(&alone_home).await;
    let id = with_login(&alone);
    console_round(&alone, &alone_home, &server).await;
    assert!(!alone.daemon.signins.holds(&id));
    assert!(alone.daemon.signins.lease(&id).is_none_or(|l| l.holder.is_none()), "no lazy claim on a 403");
    assert!(alone.daemon.signins.claude_login(&id).unwrap()["refreshToken"].is_string(), "busy: its login as it was");
    let listed = crate::tunnel::call(&alone_socket, json!({"op": "signIns"})).await.unwrap();
    let note = listed["lease"][&id].as_str().unwrap_or_default();
    assert!(note.contains("add it to your Zero account"), "said on its row: {}", listed["lease"]);
    assert_eq!(listed["signedOut"], json!([]), "not in the account isn't signed out: no Sign in again");
    // Attached at last: answered 200, and the note goes.
    server.devices.lock().unwrap().insert(zerod::images::base64(zerod::account::signing(&alone).unwrap().verifying_key().as_bytes()));
    console_round(&alone, &alone_home, &server).await;
    assert!(alone.daemon.signins.holds(&id));
    let listed = crate::tunnel::call(&alone_socket, json!({"op": "signIns"})).await.unwrap();
    assert!(listed["lease"].get(&id).is_none(), "{}", listed["lease"]);
}

/// The note changes once per change of the witness's answer, so it's logged once, not every round.
#[tokio::test(start_paused = true)]
async fn a_403_is_noted_once_until_the_witness_answers_otherwise() {
    let a = machine("lease-note");
    let id = made(&a, &login("at-1", "rt-1", 4));
    assert!(a.signins.lease_note(&id).is_none());
    assert!(a.signins.note_lease(&id, Some(zerod::lease::NOT_IN_ACCOUNT)), "a change: logged");
    assert!(!a.signins.note_lease(&id, Some(zerod::lease::NOT_IN_ACCOUNT)), "the same again: not");
    assert_eq!(a.signins.lease_note(&id).as_deref(), Some(zerod::lease::NOT_IN_ACCOUNT));
    assert!(a.signins.note_lease(&id, None), "gone: logged");
    assert!(!a.signins.note_lease(&id, None));
}

/// A machine that loses a login's lease starts its CLIs on it again, between turns, so none goes on with a refresh
/// token it read before: one between turns is stopped now (its next message starts it again), one mid-turn as its turn
/// ends, and a task on another account is left running.
#[tokio::test(start_paused = true)]
async fn losing_the_lease_starts_that_logins_clis_again_between_turns() {
    let home = crate::common::temp_dir("lease-restart");
    let daemon = zerod::daemon::Daemon::open(&home.join("zerod"), crate::endings::listening(Arc::default())).unwrap();
    daemon.signins.set_claude_dir(home.join("dot-claude"));
    in_memory(&daemon.signins, &Arc::default());
    daemon.signins.set_me("signing-me");
    let id = made_on(&daemon.signins, &login("at-1", "rt-1", 480));
    let other = made_on(&daemon.signins, &login("at-9", "rt-9", 480));
    let options = |signin: &str| zerod::daemon::Options {
        cwd: Some(home.to_str().unwrap().into()),
        signin: Some(signin.into()),
        ..Default::default()
    };
    let (idle, busy, elsewhere) = (
        daemon.start(Provider::Claude, "hi", options(&id)).unwrap(),
        daemon.start(Provider::Claude, "hi", options(&id)).unwrap(),
        daemon.start(Provider::Claude, "hi", options(&other)).unwrap(),
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    let status = |status, turn: Option<&str>| zerod::model::Change::Status { status, turn: turn.map(Into::into), error: None };
    for task in [&idle, &elsewhere] {
        daemon.session(task).unwrap().change(status(zerod::model::Status::Idle, None));
    }
    daemon.session(&busy).unwrap().change(status(zerod::model::Status::Working, Some("t1")));

    // Held, then lost (the witness gave it to another): its folder stripped, its CLIs started again.
    daemon.signins.lose(&id, None);
    daemon.restart_lost().await;
    crate::common::until(&daemon.session(&idle).unwrap(), |c| c.status == zerod::model::Status::Offline).await;
    assert!(daemon.session(&busy).unwrap().is_attached(), "not stopped mid-turn");
    assert!(daemon.next(&busy).is_some_and(|n| n.restart), "started again as its turn ends");
    assert!(daemon.session(&elsewhere).unwrap().is_attached() && daemon.next(&elsewhere).is_none(), "another account's runs on");
    // Lost once: nothing more to start again.
    daemon.restart_lost().await;
    assert!(daemon.next(&elsewhere).is_none());
}

/// macOS is about to sleep (lease.rs's power hook calls `before_sleep`): every login held here is stripped first, so no
/// CLI can refresh on wake before the lease is read again; no round asks anything until it wakes; and on wake the lease
/// is read at once, the whole login back where it's still this machine's.
#[tokio::test(start_paused = true)]
async fn before_sleep_a_holder_lets_go_and_asks_nothing_until_it_wakes() {
    let (a, witness) = (machine("lease-sleep"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    assert!(a.signins.holds(&id) && refreshes(&a, &id));
    a.signins.take_lost();

    a.signins.before_sleep();
    assert!(!a.signins.holds(&id) && !refreshes(&a, &id), "stripped: {}", folder(&a, &id));
    assert_eq!(folder(&a, &id)["accessToken"], "at-1", "its access token stays");
    assert_eq!(a.signins.take_lost(), vec![id.clone()], "its CLIs start again");
    // A round between the strip and the sleep (a tick, a 401) asks nothing and gives nothing back.
    let asked = *witness.asked.lock().unwrap();
    a.signins.want_take(&id);
    assert!(!round(&a, &witness).await);
    assert_eq!(*witness.asked.lock().unwrap(), asked, "asleep: nothing asked");
    assert!(!refreshes(&a, &id));

    // Awake (the hook's powered-on): read at once, and still its own.
    minutes(1).await;
    a.signins.back_from_away();
    round(&a, &witness).await;
    assert!(a.signins.holds(&id) && refreshes(&a, &id), "taken back on wake");
}

/// The hook holds macOS's sleep only so long: a strip that takes longer is left to finish on its own.
#[test]
fn the_wait_before_sleep_is_bounded() {
    let start = std::time::Instant::now();
    assert!(!zerod::lease::bounded(Duration::from_millis(100), || std::thread::sleep(Duration::from_secs(2))), "not done in time");
    assert!(start.elapsed() < Duration::from_secs(1), "let go at the bound: {:?}", start.elapsed());
    assert!(zerod::lease::bounded(zerod::lease::BEFORE_SLEEP, || {}), "done");
}

/// A letting go before sleep that outlasts the bound finishes on wake: the wake waits for it, so a lease taken back
/// on wake is never stripped after.
#[test]
fn a_late_letting_go_before_sleep_never_strips_what_the_wake_took_back() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    let (a, witness) = (machine("lease-late-sleep"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    rt.block_on(round(&a, &witness));
    assert!(a.signins.holds(&id) && refreshes(&a, &id));

    // The first Keychain read before sleep stalls (a slow Keychain, the Mac asleep) until it's let go.
    let (stall, go) = (Arc::new(std::sync::atomic::AtomicBool::new(true)), Arc::new(std::sync::Barrier::new(2)));
    let (stalls, waits, values) = (stall.clone(), go.clone(), a.values.clone());
    a.signins.set_secrets(Arc::new(move |service, account| {
        if stalls.swap(false, std::sync::atomic::Ordering::SeqCst) {
            waits.wait();
            waits.wait();
        }
        values.lock().unwrap().get(&format!("{service}|{account}")).cloned()
    }));
    std::thread::scope(|s| {
        let sleeping = s.spawn(|| a.signins.before_sleep());
        go.wait();
        let waking = s.spawn(|| a.signins.back_from_away());
        std::thread::sleep(Duration::from_millis(200));
        rt.block_on(round(&a, &witness));
        go.wait();
        sleeping.join().unwrap();
        waking.join().unwrap();
    });
    assert!(!a.signins.asleep(), "awake");
    rt.block_on(round(&a, &witness));
    assert!(a.signins.holds(&id) && refreshes(&a, &id), "held, its refresh token back: {}", folder(&a, &id));
}

/// The lead's Keychain check (saved-work/mesh-offline/g5-keychain-check.md), never run on its own: zerod's write of a
/// dummy login into the Claude Code item of the scratch folder `ZERO_KEYCHAIN_CHECK_DIR`, read back as zerod reads it.
/// Nothing here touches a live folder's item: the folder's name must say it's the check's.
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn keychain_check_writes_a_scratch_folders_item() {
    let dir = std::env::var("ZERO_KEYCHAIN_CHECK_DIR").expect("ZERO_KEYCHAIN_CHECK_DIR, the scratch folder");
    assert!(dir.contains("zero-keychain-check"), "a scratch folder, never a live one: {dir}");
    let service = zerod::signins::claude_keychain(Some(std::path::Path::new(&dir)));
    let user = zerod::signins::claude_user();
    let dummy = json!({"claudeAiOauth": {"accessToken": "dummy-access", "refreshToken": "dummy-refresh", "expiresAt": 4_102_444_800_000i64,
                       "scopes": ["user:inference"], "subscriptionType": "max"}})
    .to_string();
    zerod::vault::write_claude_item(&service, &user, Some(&dummy)).unwrap();
    assert_eq!(zerod::vault::claude_item(&service, &user).ok().flatten().as_deref(), Some(dummy.as_str()), "read back");
    println!("written: {service}");
}

/// A graceful restart (zerod becoming its new build, its agents handed over) is no time away: the holder keeps its
/// lease and its folder's refresh token, so no CLI on that login is stopped to start again (2026-12-30: three idle
/// agents went offline 10 s after the take-over), and its renewal's clock runs on from before the exec.
#[tokio::test(start_paused = true)]
async fn a_graceful_restart_keeps_the_holders_lease_and_its_clis_running() {
    let (a, witness) = (machine("lease-graceful"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    assert!(a.signins.holds(&id) && refreshes(&a, &id));
    a.signins.hand_over();
    let reopened = restarted(&a, "lease-graceful");
    drop(a);
    let a = reopened;
    a.signins.carry_over();
    assert!(a.signins.started(), "carried over");
    let kept = stored(&a, &id);
    assert!(a.signins.holds(&id) && kept["refreshToken"].is_string(), "still held: {kept}");
    assert!(a.signins.take_lost().is_empty(), "no CLI on it starts again");
    // The witness out of reach just then: renewed a moment ago, it holds on, and lets go on the clock from before.
    witness.cut(&a.me, true);
    round(&a, &witness).await;
    assert!(a.signins.holds(&id) && stored(&a, &id)["refreshToken"].is_string());
    minutes(3).await;
    round(&a, &witness).await;
    assert!(!a.signins.holds(&id) && !stored(&a, &id)["refreshToken"].is_string(), "let go before its lease can lapse");
}

/// Any other start (killed, crashed, the Mac restarted) is back from away: the folder keeps its access token alone, and
/// its CLIs start again, until the lease is read.
#[tokio::test(start_paused = true)]
async fn a_cold_start_strips_the_holders_folder_until_the_lease_is_read() {
    let (a, witness) = (machine("lease-cold"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    let reopened = restarted(&a, "lease-cold");
    drop(a);
    let a = reopened;
    a.signins.carry_over();
    assert!(!a.signins.started());
    let kept = stored(&a, &id);
    assert!(!a.signins.holds(&id) && kept["accessToken"] == "at-1" && !kept["refreshToken"].is_string(), "stripped: {kept}");
    assert_eq!(a.signins.take_lost(), vec![id.clone()]);
    round(&a, &witness).await;
    assert!(a.signins.holds(&id) && stored(&a, &id)["refreshToken"].is_string());
}

/// A handed-over lease the next build doesn't come up to read soon (the exec failed, a later cold start) is no carry.
#[tokio::test(start_paused = true)]
async fn a_lease_handed_over_long_ago_is_read_again() {
    let (a, witness) = (machine("lease-stale-hand"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    a.signins.hand_over();
    let file = a.home.join("lease-held.json");
    let mut held: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    held["at"] = json!(zerod::now_ms() - 120_000);
    std::fs::write(&file, held.to_string()).unwrap();
    let reopened = restarted(&a, "lease-stale-hand");
    drop(a);
    let a = reopened;
    a.signins.carry_over();
    assert!(!a.signins.started());
    let kept = stored(&a, &id);
    assert!(!a.signins.holds(&id) && kept["accessToken"] == "at-1" && !kept["refreshToken"].is_string(), "stripped: {kept}");
    assert!(!file.exists(), "read once");
}

/// Links down for a graceful restart's exec and back within the minute are no time away; a sleep, a first round, and
/// links back up any other time are.
#[test]
fn links_back_just_after_a_graceful_restart_are_no_time_away() {
    use zerod::lease::back_from_away;
    let second = Some(Duration::from_secs(1));
    assert!(!back_from_away(Some(false), true, false, second), "links back after the exec");
    assert!(back_from_away(Some(false), true, false, Some(Duration::from_secs(120))), "links back long after");
    assert!(back_from_away(Some(false), true, false, None), "links back, no restart carried");
    assert!(back_from_away(Some(false), false, true, second), "a sleep");
    assert!(back_from_away(None, true, false, second), "a first round");
    assert!(!back_from_away(Some(true), true, false, None), "links as they were");
}

/// A lease taken without the witness (the lazy rule) is carried over a graceful restart too.
#[tokio::test(start_paused = true)]
async fn a_graceful_restart_keeps_a_lazily_taken_lease() {
    let (a, b, witness) = (machine("lease-graceful-lazy-a"), machine("lease-graceful-lazy-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 4));
    round(&a, &witness).await;
    give(&a, &b);
    witness.cut(&a.me, true);
    witness.cut(&b.me, true);
    minutes(6).await;
    round(&b, &witness).await;
    assert!(b.signins.holds(&id) && !b.signins.lease(&id).unwrap().witnessed, "taken lazily");
    b.signins.hand_over();
    let reopened = restarted(&b, "lease-graceful-lazy-b");
    drop(b);
    let b = reopened;
    b.signins.carry_over();
    assert!(b.signins.started());
    assert!(b.signins.holds(&id) && stored(&b, &id)["refreshToken"].is_string() && b.signins.take_lost().is_empty());
    round(&b, &witness).await;
    assert!(b.signins.holds(&id) && stored(&b, &id)["refreshToken"].is_string());
}

/// The lease carried over is held from zerod's start (Daemon::take_over), before its signing key is read or a linked
/// Mac's word arrives: a gift taken first doesn't strip the holder's folder (links came up the second the restart's
/// agents were stopped, 2026-12-30).
#[tokio::test(start_paused = true)]
async fn a_linked_macs_word_before_the_first_round_of_a_graceful_restart_strips_nothing() {
    let (a, b, witness) = (machine("lease-graceful-gift-a"), machine("lease-graceful-gift-b"), Fake::default());
    let id = made(&a, &login("at-1", "rt-1", 480));
    round(&a, &witness).await;
    give(&a, &b);
    a.signins.hand_over();
    let reopened = unsigned_at("lease-graceful-gift-a", a.home.clone(), a.values.clone());
    drop(a);
    let a = reopened;
    a.signins.carry_over();
    give(&b, &a);
    assert!(a.signins.holds(&id) && stored(&a, &id)["refreshToken"].is_string(), "still held: {}", stored(&a, &id));
    assert!(a.signins.take_lost().is_empty(), "no CLI on it starts again");
    a.signins.set_me(&a.me);
    assert!(a.signins.started());
    round(&a, &witness).await;
    assert!(a.signins.holds(&id) && stored(&a, &id)["refreshToken"].is_string());
}

/// A usage read that didn't ask Codex to renew (the folder stripped as it started: back from away) and failed with a
/// 401 is no refused renewal, even if the lease's round gave the folder its refresh token back meanwhile (2026-12-30:
/// "Signed out" seconds after a restart, on both machines).
#[tokio::test(start_paused = true)]
async fn a_401_on_a_read_that_renewed_nothing_is_no_refused_renewal() {
    let (a, witness) = (machine("lease-codex-401"), Fake::default());
    let id = codex_made(&a);
    a.signins.set_codex_login(&id, &codex_auth("crt-1", -2)).unwrap();
    round(&a, &witness).await;
    assert!(a.signins.renew_due(&id));
    let error = "Codex refused: failed to fetch codex rate limits: GET https://chatgpt.com/backend-api/wham/usage failed: 401 Unauthorized";
    assert!(!a.signins.renewal_refused(&id, error, false), "it renewed nothing");
    assert_eq!(a.signins.lease_note(&id), None);
    assert!(a.signins.renewal_refused(&id, error, true), "a 401 after its renewal is");
}
