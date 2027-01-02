//! Rotating logins shared by every linked machine, refreshed by one at a time (saved-work/mesh-offline/g5-protocol.md):
//! a Claude Code /login or a Codex ChatGPT login is kept whole on every machine (signins.rs), but only the lease's
//! holder's CLI folder has its refresh token, as a reused refresh token can revoke the whole login. A witness on the
//! account server decides the lease; when it can't be reached, a machine takes it only once its holder has been silent
//! over the mesh for five minutes ("lazy"). On any doubt the folder keeps the access token alone.

use std::sync::Arc;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use serde_json::{Value, json};

use crate::images::base64;
use crate::inbox::Fut;
use crate::mesh::{Context, sign};
use crate::server::Zerod;
use crate::signins::SignIns;

/// The account server the witness is on (apps/account wrangler.toml `ORIGIN`).
pub const ORIGIN: &str = "https://console.withzero.dev";
/// How long the witness grants a lease for.
pub const LIFE: Duration = Duration::from_secs(5 * 60);
/// How often the rounds run.
pub const TICK: Duration = Duration::from_secs(60);
/// How often a holder renews with the witness: it allows ten requests a minute per address, for every login and
/// machine behind it. Between renewals the holder's renewal is heard over the mesh alone.
pub const RENEW: Duration = Duration::from_secs(2 * 60);
/// A holder that couldn't renew for this long (since it sent the ask the witness last renewed on) lets go: two rounds
/// before the lease can lapse, whatever a round's asks take.
pub const LET_GO: Duration = Duration::from_secs(3 * 60);
/// Without the witness, the silence over the mesh after which another machine may take the lease.
pub const SILENT: Duration = Duration::from_secs(5 * 60);
/// How long macOS's sleep is held for the logins held here to let go (`power`).
pub const BEFORE_SLEEP: Duration = Duration::from_secs(5);
/// What a sign-in's row says while the witness answers 403 (`Answer::NotInAccount`).
pub const NOT_IN_ACCOUNT: &str = "This machine can't renew this sign-in until you add it to your Zero account.";
/// What a sign-in's row says, on every linked machine, while its holder's CLI refuses to renew it (`renewal_refused`).
pub const RENEWAL_REFUSED: &str = "Signed out. Sign in to it again.";
/// Back from away, how long a CLI's start on a borrowed login waits for a linked Mac to give it (`SignIns::wait_current`).
pub const AWAY_WAIT: Duration = Duration::from_secs(10);
/// A machine asks for the lease when its access token ends within this (ms).
pub const ENDING: i64 = 10 * 60_000;

/// What a machine asks the witness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The login's opaque id: hex SHA-256 of its sign-in's id, never a token.
    pub login: String,
    pub want: &'static str,
    pub epoch: u64,
    pub generation: u64,
}

/// The witness's row for a login, as it answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub held: bool,
    pub epoch: u64,
    pub holder: Option<String>,
    pub generation: u64,
}

/// The witness's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Row(Row),
    /// Its rate limit (429): try again at the next round. Never a lapse, never "unreachable" for the lazy rule.
    Busy,
    /// 403: this machine is on no account at the witness (not attached through the account, G1). Busy, as the witness
    /// answered (a lazy take beside a witnessed holder could revoke the whole login), and said on the sign-in's row.
    NotInAccount,
    /// Unreachable, or an answer it couldn't read: the lazy rule.
    Away,
}

/// The lease's witness: the account server's (`Console`), or a test's.
pub trait Witness: Send + Sync {
    /// `ask`, by the machine whose signing key is `signing` (base64).
    fn ask(&self, signing: &str, ask: &Ask) -> Fut<'_, Answer>;
}

/// The login id the witness knows a sign-in by: hex SHA-256 of its id.
pub fn login_id(signin: &str) -> String {
    crate::integrations::sha256(signin.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The witness's request body, signed by `key` at `at` (ms): the one place its format lives.
/// The signature is over the account server's message (sig.ts): "zero lease v1", SHA-256 of the origin, then the fields
/// [signing, login, want, epoch, generation, at], the three numbers as decimal strings.
pub fn signed(key: &SigningKey, origin: &str, ask: &Ask, at: i64) -> Value {
    let signing = base64(key.verifying_key().as_bytes());
    let (epoch, generation, at_text) = (ask.epoch.to_string(), ask.generation.to_string(), at.to_string());
    let body = crate::account::fields(&[&signing, &ask.login, ask.want, &epoch, &generation, &at_text]);
    let signature = base64(&sign(key, Context::Lease, &crate::account::scope(origin), &body));
    json!({"signing": signing, "login": ask.login, "want": ask.want, "epoch": ask.epoch, "generation": ask.generation, "at": at,
           "signature": signature})
}

/// The witness's answer as curl printed it (its body, then a line with the HTTP status): its row on a 200; busy on a
/// 429, or a 400 (this clock over five minutes off, or a signature it can't check); a 403 this machine on no account.
/// None of those is the lazy rule. Anything else (no answer, a server down) is no witness: the lazy rule.
pub fn answered(printed: &str) -> Answer {
    let Some((body, status)) = printed.trim_end_matches('\n').rsplit_once('\n') else { return Answer::Away };
    match status.trim() {
        "429" | "400" => Answer::Busy,
        "403" => Answer::NotInAccount,
        "200" => row(body).map_or(Answer::Away, Answer::Row),
        _ => Answer::Away,
    }
}

fn row(body: &str) -> Option<Row> {
    let row: Value = serde_json::from_str(body).ok()?;
    Some(Row {
        held: row["held"].as_bool()?,
        epoch: row["epoch"].as_u64()?,
        holder: row["holder"].as_str().map(String::from),
        generation: row["generation"].as_u64()?,
    })
}

/// The account server's witness, asked with curl through the integrations' fetcher, signed with this Mac's key.
pub struct Console {
    pub zerod: Zerod,
    pub origin: String,
}

impl Witness for Console {
    fn ask(&self, _: &str, ask: &Ask) -> Fut<'_, Answer> {
        let ask = ask.clone();
        Box::pin(async move {
            let Ok(key) = crate::account::signing(&self.zerod) else { return Answer::Away };
            let body = signed(&key, &self.origin, &ask, crate::now_ms());
            let url = format!("{}/api/auth/zero/lease", self.origin);
            let config = crate::integrations::curl_config(&url, None, &body.to_string(), "application/json")
                + "max-time = 15\nwrite-out = \"\\n%{http_code}\"\n";
            match self.zerod.integrations.fetch(["curl", "-sS", "-K", "-"].map(String::from).to_vec(), Some(config)).await {
                Ok(printed) => answered(&printed),
                Err(_) => Answer::Away,
            }
        })
    }
}

/// One round over every rotating login this machine has (`me` its signing key, base64): each holder renews, a machine
/// whose token is ending (or whose task got a 401) takes, a holder that lost lets go. A machine linked to no other
/// leaves its logins as they are: nothing to share, no witness asked. Whether anything changed, to share at once.
pub async fn step(signins: &SignIns, me: &str, witness: &dyn Witness, linked: bool) -> bool {
    if !linked || signins.asleep() {
        return false;
    }
    let mut changed = false;
    for id in signins.rotating() {
        changed |= round(signins, me, witness, &id).await;
    }
    changed
}

async fn round(signins: &SignIns, me: &str, witness: &dyn Witness, id: &str) -> bool {
    use Answer::{Away, Busy, NotInAccount, Row as Answered};
    // What its CLI did since the last look comes first: a new token in the folder is the next generation.
    let mut changed = signins.harvest(id);
    // An ended login has nothing to renew: let go of here, and no witness asked for it (signins.rs `ended`).
    if let Some(ended) = signins.at_end(id) {
        return changed | ended;
    }
    let Some(state) = signins.lease_state(id, me) else { return changed };
    // Before any ask: a renewal counts from when it was sent, as the witness's lease does from when it was received.
    let sent = tokio::time::Instant::now();
    let lease = state.lease.clone();
    let ask = |want: &'static str| Ask { login: login_id(id), want, epoch: lease.epoch, generation: lease.generation };
    // A grant counts only past the epoch the mesh knows of (a lazy take may be ahead of the witness), or as a renewal.
    let fits = |row: &Row| row.held && (row.epoch > lease.epoch || (state.mine && row.epoch == lease.epoch));
    if state.folder_refreshes && !state.holding {
        // Started, back from away, or a login made here: its folder may refresh, so the lease is read first.
        return changed
            | match noted(signins, id, renew_or_take(witness, me, ask(if state.mine { "renew" } else { "take" })).await) {
                Answered(row) if fits(&row) => signins.granted(id, me, &row, sent),
                Answered(row) => signins.lose(id, Some(&row)),
                // No witness: a login no machine ever held is claimed here, where it was made.
                Away if lease.holder.is_none() => signins.claim(id, me),
                // Busy: asked again next round; a login never held anywhere else stays as it is meanwhile.
                Busy | NotInAccount if lease.holder.is_none() => false,
                // Any other waits, stripped, for the witness or the mesh.
                Away | Busy | NotInAccount => signins.lose(id, None),
            };
    }
    if state.holding {
        // Half a round's slack, so a renewal due on a round isn't put off to the next by a round's own delay.
        if state.lease.witnessed && state.since_renewed.saturating_add(TICK / 2) < RENEW {
            return changed | signins.renewed_lazily(id);
        }
        changed |= match noted(signins, id, witness.ask(me, &ask("renew")).await) {
            Answered(row) if fits(&row) => signins.granted(id, me, &row, sent),
            // Refused: a lazy take the witness doesn't know of is taken there at once if it's free; else it's lost.
            Answered(_) => match noted(signins, id, witness.ask(me, &ask("take")).await) {
                Answered(row) if fits(&row) => signins.granted(id, me, &row, sent),
                Answered(row) => signins.lose(id, Some(&row)),
                Away | Busy | NotInAccount => signins.lose(id, None),
            },
            // Its own clock, whatever the witness said: let go before the witness may give the lease away.
            Away | Busy | NotInAccount if state.lease.witnessed && state.since_renewed >= LET_GO => signins.lose(id, None),
            Away | Busy | NotInAccount => signins.renewed_lazily(id),
        };
        return changed;
    }
    // A login whose whole login its folder refused isn't asked for again until back from away.
    if state.cant_hold {
        return changed;
    }
    let ending = state.ends.is_some_and(|at| at < crate::now_ms() + ENDING);
    let current = state.have >= lease.generation;
    if state.mine || ((ending || state.wanted || state.again) && current) {
        signins.asked(id);
        match noted(signins, id, renew_or_take(witness, me, ask(if state.mine { "renew" } else { "take" })).await) {
            Answered(row) if fits(&row) && current => return changed | signins.granted(id, me, &row, sent),
            Answered(row) => return changed | signins.adopt(id, &row),
            Busy | NotInAccount => return changed,
            Away => {}
        }
    }
    // The lazy rule: no witness, the holder silent over the mesh for five minutes, and this machine's token ending (or
    // its login signed in again here).
    if (ending || state.again) && current && state.since_heard >= SILENT {
        changed |= signins.claim(id, me);
    }
    changed
}

/// The witness's answer for `id`, its 403 said on the sign-in's row (and gone with any row it answers), then taken as
/// busy.
fn noted(signins: &SignIns, id: &str, answer: Answer) -> Answer {
    match answer {
        Answer::Row(_) => {
            signins.note_lease(id, None);
            answer
        }
        Answer::NotInAccount => {
            signins.note_lease(id, Some(NOT_IN_ACCOUNT));
            Answer::Busy
        }
        answer => answer,
    }
}

/// `ask` of the witness. A renewal refused on a lease no other machine holds has lapsed: asked again at once as a take.
async fn renew_or_take(witness: &dyn Witness, me: &str, ask: Ask) -> Answer {
    let answer = witness.ask(me, &ask).await;
    match &answer {
        Answer::Row(row) if ask.want == "renew" && !row.held && row.holder.as_deref().is_none_or(|h| h == me) => {
            witness.ask(me, &Ask { want: "take", ..ask }).await
        }
        _ => answer,
    }
}

/// `work` on a thread of its own, waited for up to `limit`: whether it was done by then. Past it, it's left to finish.
pub fn bounded(limit: Duration, work: impl FnOnce() + Send + 'static) -> bool {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        work();
        let _ = done.send(());
    });
    finished.recv_timeout(limit).is_ok()
}

/// macOS's sleep and wake, heard through IOKit (`IORegisterForSystemPower`) on a thread of its own: before the Mac
/// sleeps, every login held here lets go (`SignIns::before_sleep`), its sleep held until done or for `BEFORE_SLEEP` at
/// most; as it wakes, back from away at once (the round reads the lease again), not at the next round a minute on.
#[cfg(target_os = "macos")]
mod power {
    use std::ffi::c_void;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use crate::daemon::Daemon;

    // IOKit's messages (IOMessage.h): sys_iokit | sub_iokit_common | the code.
    const CAN_SLEEP: u32 = 0xe000_0270;
    const WILL_SLEEP: u32 = 0xe000_0280;
    const POWERED_ON: u32 = 0xe000_0300;

    type Callback = extern "C" fn(*mut c_void, u32, u32, *mut c_void);

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IORegisterForSystemPower(refcon: *mut c_void, port: *mut *mut c_void, callback: Callback, notifier: *mut u32) -> u32;
        fn IOAllowPowerChange(root: u32, notification: isize) -> i32;
        fn IONotificationPortGetRunLoopSource(port: *mut c_void) -> *mut c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopGetCurrent() -> *mut c_void;
        fn CFRunLoopAddSource(run_loop: *mut c_void, source: *mut c_void, mode: *const c_void);
        fn CFRunLoopRun();
    }

    /// The root power domain's port, for each answer to macOS.
    static ROOT: AtomicU32 = AtomicU32::new(0);

    extern "C" fn heard(refcon: *mut c_void, _: u32, message: u32, argument: *mut c_void) {
        let daemon = unsafe { &*(refcon as *const Arc<Daemon>) };
        let allow = || unsafe { IOAllowPowerChange(ROOT.load(Ordering::Relaxed), argument as isize) };
        match message {
            CAN_SLEEP => {
                allow();
            }
            WILL_SLEEP => {
                let letting_go = daemon.clone();
                if !super::bounded(super::BEFORE_SLEEP, move || letting_go.signins.before_sleep()) {
                    eprintln!("zerod: the logins held here were still letting go as the Mac went to sleep");
                }
                allow();
            }
            POWERED_ON => daemon.signins.back_from_away(),
            _ => {}
        }
    }

    /// Hears sleep and wake for as long as zerod runs.
    pub fn watch(daemon: Arc<Daemon>) {
        std::thread::spawn(move || {
            let refcon = Box::into_raw(Box::new(daemon)) as *mut c_void;
            let (mut port, mut notifier) = (std::ptr::null_mut(), 0u32);
            let root = unsafe { IORegisterForSystemPower(refcon, &mut port, heard, &mut notifier) };
            if root == 0 {
                eprintln!("zerod: macOS's sleep can't be heard: the logins held here let go only on wake");
                return;
            }
            ROOT.store(root, Ordering::Relaxed);
            unsafe {
                CFRunLoopAddSource(CFRunLoopGetCurrent(), IONotificationPortGetRunLoopSource(port), kCFRunLoopDefaultMode);
                CFRunLoopRun();
            }
        });
    }
}

/// Whether a round after zerod's first finds this machine back from away: a sleep (`slept`), or links up (`up`) after
/// none were (`were_up`). Not the links coming back in the minute after a graceful restart carried the lease over
/// (`carried`, how long ago): the same links, down only for the exec.
pub fn back_from_away(were_up: Option<bool>, up: bool, slept: bool, carried: Option<Duration>) -> bool {
    let relinked = up && were_up == Some(false) && !carried.is_some_and(|ago| ago < crate::signins::HELD_WITHIN);
    were_up.is_none() || slept || relinked
}

/// The lease's rounds, every minute and when a task's 401 asks for one, while zerod runs. A clock that jumped ahead of
/// the monotonic one (a sleep), or links coming up after none were, is back from away: the lease is read again before
/// a CLI here may refresh.
pub async fn run(zerod: Zerod) {
    #[cfg(target_os = "macos")]
    power::watch(zerod.daemon.clone());
    // A folder that lost its refresh token (a lease lost, or stripped back from away): its CLIs start again.
    let restarting = zerod.daemon.clone();
    tokio::spawn(async move {
        loop {
            restarting.signins.lost_now.notified().await;
            restarting.restart_lost().await;
        }
    });
    let witness: Arc<dyn Witness> = Arc::new(Console { zerod: zerod.clone(), origin: ORIGIN.into() });
    let mut tick = tokio::time::interval(TICK);
    let (mut wall, mut mono) = (crate::now_ms(), tokio::time::Instant::now());
    // The links at the last round (none before the first: zerod starting is back from away), and this Mac's signing
    // key, made only once it's linked to another.
    let (mut were_up, mut me): (Option<bool>, Option<String>) = (None, None);
    // Whether this is the first round, and when a graceful restart carried the lease over.
    let (mut first, mut carried) = (true, None::<tokio::time::Instant>);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = zerod.daemon.signins.take_now.notified() => {}
        }
        let (wall_now, mono_now) = (crate::now_ms(), tokio::time::Instant::now());
        let slept = (wall_now - wall) - mono_now.duration_since(mono).as_millis() as i64 > 2 * 60_000;
        (wall, mono) = (wall_now, mono_now);
        let up = !zerod.integrations.tunnel.links.lock().unwrap().is_empty();
        let linked = zerod.integrations.devices.list().iter().any(|d| d.kind == crate::devices::Kind::Mac);
        let away = back_from_away(were_up, up, slept, carried.map(|at| mono_now.duration_since(at)));
        were_up = Some(up);
        if !linked {
            continue;
        }
        if me.is_none() {
            let Ok(key) = crate::account::signing(&zerod) else { continue };
            let signing = base64(key.verifying_key().as_bytes());
            zerod.daemon.signins.set_me(&signing);
            me = Some(signing);
        }
        // zerod's first round: back from away, unless its own build before handed the lease over (a graceful restart).
        if std::mem::take(&mut first) {
            if zerod.daemon.signins.started() {
                carried = Some(mono_now);
            }
        } else if away {
            zerod.daemon.signins.back_from_away();
        }
        let me = me.as_deref().unwrap_or_default();
        if step(&zerod.daemon.signins, me, witness.as_ref(), linked).await {
            let _ = zerod.notices.send("signins");
        }
    }
}
