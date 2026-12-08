//! What a task's change asks of the user, and who is told: ZeroCore's TaskAlerts ported here, so the phones hear with
//! Zero.app closed. The app keeps the Mac's own notifications and sounds; zerod pushes to the phones when the user is
//! away, and holds what came while they were at the Mac for five minutes (`due`), as the app did.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::server::Zerod;

/// A board row as alerts read it (board.rs's Row, as sent): states by their names.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub session: String,
    pub task: String,
    pub state: String,
    pub own: String,
    pub now: Option<String>,
    pub needs: Option<String>,
    #[serde(default)]
    pub trouble: Option<String>,
    #[serde(default)]
    pub asks: Vec<Waiting>,
    #[serde(default)]
    pub quiet: bool,
    #[serde(default)]
    pub issues: Vec<Issue>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Waiting {
    pub id: String,
    pub title: String,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Issue {
    pub ticket: String,
    pub state: String,
    pub text: String,
}

/// The board as zerod sends it, as alerts read it.
pub fn rows(board: &[crate::board::Row]) -> Vec<Row> {
    serde_json::from_value(json!(board)).unwrap_or_default()
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    NeedsYou,
    Trouble,
    Finished,
}

/// One task's notification: one per task, replaced by its next and cleared once it's out of date.
#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub session: String,
    pub kind: Kind,
    /// The state it came to: what its sound is chosen by.
    pub state: String,
    pub title: String,
    pub body: String,
}

/// A lead's row as it stands for the user: its own state, or a worker's ask, which only the user can answer, as its
/// own. A worker finishing or stuck is its lead's to deal with. Working, idle and paused ask nothing.
fn standing(row: &Row) -> Option<(Kind, &str, bool)> {
    let own = row.own.as_str();
    if own == "needsYou" {
        return Some((Kind::NeedsYou, own, false));
    }
    if row.state == "needsYou" {
        return Some((Kind::NeedsYou, "needsYou", true));
    }
    match own {
        "trouble" | "blocked" => Some((Kind::Trouble, own, false)),
        // A reply to a turn Zero started (an event, a worker's report): there to read, nothing to tell.
        "answered" if row.quiet => None,
        // Over to you: a step only the user can take, so it's told as Needs you is.
        "handed" => Some((Kind::NeedsYou, own, false)),
        "done" | "answered" | "waiting" => Some((Kind::Finished, own, false)),
        _ => None,
    }
}

/// Ends that a turn Zero started leaves as they were: back at the one last announced, nothing new to say.
const SETTLED: &[&str] = &["done", "waiting", "handed"];

fn on_you(row: &Row) -> Vec<&Issue> {
    row.issues.iter().filter(|i| i.state == "you").collect()
}

fn issues_said(row: &Row) -> String {
    on_you(row).iter().map(|i| format!("{} {}", i.ticket, i.text)).collect::<Vec<_>>().join("|")
}

/// What a task was announced as: its state, and when it needs the user, what it asks (its open asks, else its words;
/// its issues alone, not the lead's latest words, which change with every turn).
fn announcement(row: &Row, state: &str) -> String {
    if state != "needsYou" {
        return state.into();
    }
    let issues = issues_said(row);
    let asked = match row.asks.is_empty() {
        true if issues.is_empty() => row.now.clone().unwrap_or_default(),
        true => String::new(),
        false => row.asks.iter().map(|a| format!("{} {}", a.id, a.title)).collect::<Vec<_>>().join("|"),
    };
    format!("{state}:{asked}#{issues}")
}

/// What the tasks stand at as if announced: what was news before zerod started isn't news again.
pub fn announced(rows: &[Row]) -> HashMap<String, String> {
    let standing = rows.iter().filter_map(|row| standing(row).filter(|s| !s.2).map(|s| (row.session.clone(), announcement(row, s.1))));
    standing.collect()
}

/// From one board to the next: the tasks whose standing changed to one that asks something of the user, and those
/// whose notification is out of date (moved on from, or gone from the board). `announced` keeps what each task was
/// last announced as.
pub fn changes(old: &[Row], new: &[Row], announced: &mut HashMap<String, String>) -> (Vec<Alert>, Vec<String>) {
    let (mut alerts, mut cleared) = (vec![], vec![]);
    for row in new {
        let previous = old.iter().find(|o| o.session == row.session);
        let (now, before) = (standing(row), previous.and_then(standing));
        let was_on_you = |ticket: &str| previous.is_some_and(|p| on_you(p).iter().any(|i| i.ticket == ticket));
        // An issue of a lead's newly on the user is news, though the lead was on them already.
        let new_issue = on_you(row).into_iter().find(|i| !was_on_you(&i.ticket));
        if now.map(|n| (n.1, n.2)) == before.map(|b| (b.1, b.2)) && new_issue.is_none() {
            continue;
        }
        if before.is_some() {
            cleared.push(row.session.clone())
        }
        let Some((kind, state, worker)) = now else { continue };
        let said = announcement(row, state);
        let asks_again = SETTLED.contains(&state) || state == "needsYou";
        if !worker && asks_again && announced.get(&row.session) == Some(&said) {
            continue;
        }
        // Its issues alone again, all of them announced already: nothing new.
        let issues = issues_said(row);
        if !worker
            && state == "needsYou"
            && row.asks.is_empty()
            && !issues.is_empty()
            && new_issue.is_none()
            && announced.get(&row.session).is_some_and(|a| a.ends_with(&format!("#{issues}")))
        {
            continue;
        }
        announced.insert(row.session.clone(), said);
        // An issue that has just turned to the user is the news, by its ticket.
        let issue = new_issue.or_else(|| on_you(row).into_iter().next());
        let news = issue.filter(|_| state == "needsYou" && !worker).map(|i| format!("{}: {}", i.ticket, i.text));
        let body = news.unwrap_or_else(|| body(row, state, worker));
        alerts.push(Alert { session: row.session.clone(), kind, state: state.into(), title: plain(&row.task), body: plain(&body) });
    }
    for row in old {
        if !new.iter().any(|n| n.session == row.session) && standing(row).is_some() {
            cleared.push(row.session.clone())
        }
    }
    (alerts, cleared)
}

/// Alerts held while the user was at the Mac (`held`, with when, ms) that still stand `after` ms on: the user may have
/// walked away just then, so they go to the phone. Not when the user has touched the Mac since: they heard it.
pub fn due(held: &HashMap<String, (Alert, i64)>, rows: &[Row], now: i64, last_input: i64, after: i64) -> Vec<Alert> {
    let mut due: Vec<Alert> = held
        .values()
        .filter(|(alert, at)| {
            let row = rows.iter().find(|r| r.session == alert.session);
            now - at >= after && last_input <= *at && row.and_then(standing).is_some_and(|s| s.1 == alert.state)
        })
        .map(|(alert, _)| alert.clone())
        .collect();
    due.sort_by(|a, b| a.session.cmp(&b.session));
    due
}

/// The tasks waiting on the user, a worker's ask counted as its lead's.
pub fn needing_you(rows: &[Row]) -> usize {
    rows.iter().filter(|r| standing(r).is_some_and(|s| s.1 == "needsYou")).count()
}

/// What a push seals for the phone: its words, and the ask it answers while that waits on the user (its id, kind and
/// options), which the phone makes the notification's buttons.
pub fn note(alert: &Alert, ask: Option<&crate::ask::Ask>) -> Value {
    let mut note = json!({"title": alert.title, "body": alert.body});
    let for_you = |a: &&crate::ask::Ask| {
        use crate::ask::{AskKind, AskState};
        a.state == AskState::Waiting && !matches!(a.kind, AskKind::Note | AskKind::Message) && a.same_as.is_none()
    };
    if let Some(ask) = ask.filter(for_you) {
        note["ask"] = json!(ask.id);
        note["kind"] = json!(ask.kind);
        note["options"] = json!(serde_json::to_string(&ask.options).unwrap_or_default());
    }
    note
}

fn body(row: &Row, state: &str, worker: bool) -> String {
    if worker {
        return "A worker needs you".to_string() + &row.asks.first().map(|a| format!(": {}", a.title)).unwrap_or_default();
    }
    let detail = match state {
        "needsYou" => row.asks.first().map(|a| a.title.clone()).or(row.now.clone()),
        "handed" => row.needs.clone().or(row.now.clone()),
        "trouble" => row.trouble.clone().or(row.now.clone()),
        _ => row.now.clone(),
    };
    let name = match state {
        "needsYou" => "Needs you",
        "trouble" => "In trouble",
        "blocked" => "Blocked",
        "handed" => "Over to you",
        "answered" => "Replied",
        "waiting" => "Waiting",
        _ => "Done",
    };
    // An ask's own question says it; the rest say their state first.
    match (state, detail) {
        ("needsYou", Some(detail)) => detail,
        (_, Some(detail)) => format!("{name}: {detail}"),
        (_, None) => name.into(),
    }
}

static LINE_MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(#{1,6}\s+|>\s*|(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?)").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap());

/// Markdown as a notification shows it: its words without the marks that are only noise there (**, `, #, links'
/// addresses, list markers, code fences), its lines run together, and short.
pub fn plain(text: &str) -> String {
    const LIMIT: usize = 200;
    let parts: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("```") && !line.starts_with("~~~"))
        .map(|line| inline(&LINE_MARK.replace(line, "")).trim().to_string())
        .filter(|words| !words.is_empty())
        .collect();
    let joined = parts.join(" · ").split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= LIMIT {
        return joined;
    }
    joined.chars().take(LIMIT - 1).collect::<String>().trim().to_string() + "…"
}

/// A line's inline marks taken off: links to their words, code and emphasis marks dropped. `_` and `*` count only at
/// a word's edge, so snake_case stays.
fn inline(line: &str) -> String {
    let line = LINK.replace_all(line, "$1").replace("**", "").replace("__", "").replace("~~", "").replace('`', "");
    let chars: Vec<char> = line.chars().collect();
    let word = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| c.is_alphanumeric());
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        let (before, after) = (word(i.checked_sub(1)), word(Some(i + 1)));
        if matches!(c, '_' | '*') && before != after {
            continue;
        }
        out.push(*c)
    }
    out
}

/// What the decider says to do: push these alerts to the phones, clear these ids on the devices (told the connected
/// ones), and the ones pushed before among them by a quiet push.
#[derive(Default, Debug, PartialEq)]
pub struct Out {
    pub pushes: Vec<Alert>,
    pub cleared: Vec<String>,
    pub unpushed: Vec<String>,
}

impl Out {
    pub fn is_empty(&self) -> bool {
        self.pushes.is_empty() && self.cleared.is_empty() && self.unpushed.is_empty()
    }
}

/// Five minutes held, then the phones; a held alert forgotten after ten.
const HELD_FOR: i64 = 5 * 60 * 1000;
/// A push the relay refused (over its limit a minute, or no answer): tried again a minute on, each wait twice the
/// last, until it would be this old.
const RETRY_AFTER: i64 = 60 * 1000;
const RETRY_FOR: i64 = 10 * 60 * 1000;

/// A push to one phone, to try again.
pub struct Retry {
    push: Value,
    first: i64,
    wait: i64,
    next: i64,
}

/// Boards and ticks in, what to tell out: the alerts worked out from each board, pushed when the user is away and held
/// when at the Mac. What was announced and pushed is kept across restarts (zerod's home), the rest isn't.
#[derive(Serialize, Deserialize, Default)]
pub struct Decider {
    announced: HashMap<String, String>,
    pushed: BTreeSet<String>,
    #[serde(skip)]
    last: Option<Vec<Row>>,
    #[serde(skip)]
    held: HashMap<String, (Alert, i64)>,
    /// Not kept across a restart: each holds a phone's push token, which stays in the vault.
    #[serde(skip)]
    retrying: Vec<Retry>,
}

impl Decider {
    /// A new board at `now` (ms): `away`, no one at the Mac to hear; `wanted`, the kinds the user turned on.
    pub fn board(&mut self, rows: Vec<Row>, now: i64, away: bool, wanted: &dyn Fn(Kind) -> bool) -> Out {
        let Some(last) = self.last.replace(rows.clone()) else {
            // The first board is how things stand: what stood before is no news.
            self.announced.extend(announced(&rows));
            return Out::default();
        };
        let (alerts, cleared) = changes(&last, &rows, &mut self.announced);
        let mut out = Out::default();
        for id in &cleared {
            self.held.remove(id);
            if self.pushed.remove(id) {
                out.unpushed.push(id.clone())
            }
        }
        out.cleared = cleared;
        for alert in alerts.into_iter().filter(|a| wanted(a.kind)) {
            match away {
                true => {
                    self.pushed.insert(alert.session.clone());
                    out.pushes.push(alert)
                }
                false => drop(self.held.insert(alert.session.clone(), (alert, now))),
            }
        }
        out
    }

    /// Every half minute: what was held and still stands, unseen, five minutes on, goes to the phones.
    pub fn tick(&mut self, now: i64, last_input: i64) -> Out {
        let rows = self.last.clone().unwrap_or_default();
        let pushes = due(&self.held, &rows, now, last_input, HELD_FOR);
        for alert in &pushes {
            self.held.remove(&alert.session);
            self.pushed.insert(alert.session.clone());
        }
        self.held.retain(|_, (_, at)| now - *at < 2 * HELD_FOR);
        Out { pushes, ..Out::default() }
    }

    /// A push the relay didn't take at `now`.
    pub fn refused(&mut self, push: Value, now: i64) {
        // A newer one for the same task and phone replaces the older: never tried after it.
        let same = |r: &Retry| !push["collapse"].is_null() && r.push["collapse"] == push["collapse"] && r.push["token"] == push["token"];
        self.retrying.retain(|r| !same(r));
        self.retrying.push(Retry { push, first: now, wait: RETRY_AFTER, next: now + RETRY_AFTER })
    }

    /// A push for the task `collapse` going out to every phone: its older ones aren't tried again.
    pub fn pushing(&mut self, collapse: &str) {
        self.retrying.retain(|r| r.push["collapse"] != collapse)
    }

    /// The pushes due again at `now`, taken out to be tried (`again` if refused once more). A task's that was cleared
    /// since goes; a quiet clear always stays, and so does a Terminal push (terminal.rs: no task's, never cleared).
    pub fn retries(&mut self, now: i64) -> Vec<Retry> {
        let pushed = &self.pushed;
        let kept = |id: &str| pushed.contains(id) || id.starts_with(crate::terminal::PUSHED);
        self.retrying.retain(|r| r.push["quiet"] == true || r.push["collapse"].as_str().is_some_and(kept));
        let (due, later) = std::mem::take(&mut self.retrying).into_iter().partition(|r| r.next <= now);
        self.retrying = later;
        due
    }

    /// Refused again at `now`: tried after twice the last wait, unless it would be too old by then.
    pub fn again(&mut self, mut retry: Retry, now: i64) {
        retry.wait *= 2;
        retry.next = now + retry.wait;
        if retry.next - retry.first <= RETRY_FOR {
            self.retrying.push(retry)
        }
    }

    /// A task looked at on a device: its notification goes from the others, and quietly where it was pushed.
    pub fn looked(&mut self, id: &str) -> Out {
        self.held.remove(id);
        let unpushed = if self.pushed.remove(id) { vec![id.to_string()] } else { vec![] };
        Out { cleared: vec![id.to_string()], unpushed, ..Out::default() }
    }
}

/// Where the app last said the user is: in Zero at the Mac (`present`), and when they last touched it (ms). Or, with
/// no app, where the Mac's own input says (`sampled`).
#[derive(Clone, Copy)]
pub struct Presence {
    present: bool,
    input: i64,
    at: i64,
    sampled: bool,
}

/// The Mac's input, as `sample` reads it: how long since the user last touched it (ms), and whether its screen is locked.
#[derive(Clone, Copy)]
pub struct Idle {
    pub ms: i64,
    pub locked: bool,
}

/// Where `sample` reads the Mac's input: this Mac's own (`mac_idle`), or a test's. None: it can't say.
pub type IdleSource = fn() -> Option<Idle>;

/// The decider, read from zerod's home the first time, what of it was written last, and the presence (none: no app or
/// input to say, or an app that pushes for itself).
pub struct Alerting {
    decider: Option<Decider>,
    saved: String,
    pub(crate) presence: Option<Presence>,
    idle: IdleSource,
}

impl Default for Alerting {
    fn default() -> Alerting {
        Alerting { decider: None, saved: String::new(), presence: None, idle: mac_idle }
    }
}

/// Where the Mac's input is read from, from now on.
pub fn idle_from(zerod: &Zerod, source: IdleSource) {
    zerod.integrations.tunnel.alerting.lock().unwrap().idle = source;
}

/// Touched this recently, and not locked, the user is at the Mac: the app's rule (Notifications.swift).
const AT_THE_MAC: i64 = 120 * 1000;

/// With no app to say where the user is, the Mac's own input does, every half minute (off the decider's path: the read
/// asks the window server). Nothing where the Mac can't say: the user counts as away, as before.
async fn sample(zerod: Zerod) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
    loop {
        tick.tick().await;
        let tunnel = &zerod.integrations.tunnel;
        if tunnel.app_open() {
            continue;
        }
        let source = tunnel.alerting.lock().unwrap().idle;
        let Some(idle) = tokio::task::spawn_blocking(source).await.ok().flatten() else { continue };
        let now = crate::now_ms();
        let presence = Presence { present: !idle.locked && idle.ms < AT_THE_MAC, input: now - idle.ms, at: now, sampled: true };
        tunnel.alerting.lock().unwrap().presence = Some(presence);
    }
}

/// This Mac's input: CoreGraphics' time since any input event, and its session's lock. None outside a window server's
/// session (over ssh, a background session): nothing to say.
#[cfg(target_os = "macos")]
fn mac_idle() -> Option<Idle> {
    use crate::vault::{CFDictionaryGetValue, Cf, string};
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
        fn CGSessionCopyCurrentDictionary() -> crate::vault::CFTypeRef;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: crate::vault::CFTypeRef;
    }
    // kCGEventSourceStateCombinedSessionState, kCGAnyInputEventType.
    const COMBINED: i32 = 0;
    const ANY_INPUT: u32 = u32::MAX;
    let session = Cf(unsafe { CGSessionCopyCurrentDictionary() });
    if session.0.is_null() {
        return None;
    }
    let locked = unsafe { CFDictionaryGetValue(session.0, string("CGSSessionScreenIsLocked").0) } == unsafe { kCFBooleanTrue };
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED, ANY_INPUT) };
    Some(Idle { ms: (seconds * 1000.0) as i64, locked })
}

#[cfg(not(target_os = "macos"))]
fn mac_idle() -> Option<Idle> {
    None
}

/// An app that says nothing for this long has gone (asleep, hung): the user isn't at it.
const PRESENT_FOR: i64 = 90 * 1000;

/// presence {present, input}: the app, on each change and every half minute. From then on zerod pushes for it.
pub fn presence(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let present = args["present"].as_bool().ok_or("Present or not?")?;
    let at = crate::now_ms();
    let presence = Presence { present, input: args["input"].as_i64().unwrap_or(at), at, sampled: false };
    zerod.integrations.tunnel.alerting.lock().unwrap().presence = Some(presence);
    Ok(Value::Null)
}

/// Where the user is, as the decider is told: whether zerod decides (no app, or one that says where the user is),
/// whether they're away from the Mac, and when they last touched it.
struct At {
    deciding: bool,
    away: bool,
    input: i64,
}

fn file(zerod: &Zerod) -> std::path::PathBuf {
    zerod.daemon.home().join("alerts.json")
}

/// `change` made to the decider, kept in zerod's home when what's kept of it changed.
fn with(zerod: &Zerod, change: impl FnOnce(&mut Decider, &At) -> Out) -> Out {
    let tunnel = &zerod.integrations.tunnel;
    let (app, now) = (tunnel.app_open(), crate::now_ms());
    let mut alerting = tunnel.alerting.lock().unwrap();
    // What zerod sampled stands only while no app is open: an app says where the user is, or pushes for itself.
    let presence = alerting.presence.filter(|p| !(app && p.sampled));
    let away = presence.is_none_or(|p| !p.present || now - p.at > PRESENT_FOR || tunnel.phone_heard() > p.input);
    let at = At { deciding: !app || presence.is_some(), away, input: presence.map_or(0, |p| p.input) };
    let decider = alerting
        .decider
        .get_or_insert_with(|| std::fs::read(file(zerod)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default());
    let out = change(decider, &at);
    let kept = serde_json::to_string(decider).unwrap_or_default();
    if kept != alerting.saved {
        let written = zerod.daemon.home().join("alerts.json.new");
        match std::fs::write(&written, &kept).and_then(|_| std::fs::rename(&written, file(zerod))) {
            Ok(()) => alerting.saved = kept,
            Err(error) => eprintln!("zerod: couldn't keep the alerts: {error}"),
        }
    }
    out
}

/// The board, as it changes, and every half minute what was held: told to the phones while zerod decides. With an
/// app that pushes for itself, the board is still followed (what's announced), and nothing is pushed.
pub async fn run(zerod: Zerod) {
    tokio::spawn(sample(zerod.clone()));
    use tokio::sync::broadcast::error::RecvError;
    let (mut sessions, mut asks) = (zerod.daemon.subscribe(), zerod.inbox.subscribe());
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
    loop {
        let board = rows(&zerod.shared_board());
        let state = crate::device_ops::app_state(&zerod);
        let out = with(&zerod, |decider, at| {
            // Not deciding, never away: what the app pushes itself isn't recorded as pushed here, nor cleared from here.
            let out = decider.board(board.clone(), crate::now_ms(), at.deciding && at.away, &|kind| wanted(&state, kind));
            if at.deciding {
                return out;
            }
            decider.held.clear();
            Out { unpushed: out.unpushed, ..Out::default() }
        });
        tell(&zerod, &board, &state, out).await;
        tokio::select! {
            heard = sessions.recv() => if matches!(heard, Err(RecvError::Closed)) { return },
            heard = asks.recv() => if matches!(heard, Err(RecvError::Closed)) { return },
            _ = tick.tick() => {
                let out = with(&zerod, |decider, at| if at.deciding { decider.tick(crate::now_ms(), at.input) } else { Out::default() });
                tell(&zerod, &board, &state, out).await;
                retry(&zerod, crate::now_ms()).await;
            }
        }
        // Settled, as the board's feed is: a session streaming changes it many times a second.
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

/// A phone opened a task: its notification goes from the other phones.
pub async fn looked(zerod: &Zerod, id: &str) {
    if id.is_empty() {
        return;
    }
    let out = with(zerod, |decider, _| decider.looked(id));
    tell(zerod, &[], &Value::Null, out).await;
}

/// The kinds the user turned on in the app (Settings › Notifications): all, until it has said.
fn wanted(state: &Value, kind: Kind) -> bool {
    let name = match kind {
        Kind::NeedsYou => "needsYou",
        Kind::Trouble => "trouble",
        Kind::Finished => "finished",
    };
    state["notify"][name].as_bool().unwrap_or(true)
}

/// The sound a state plays, by the app's settings (its `sounds`, by state, "" for none), else its kind's own.
fn sound(state: &Value, of: &str) -> String {
    let default = match of {
        "needsYou" | "handed" => "Blow",
        "trouble" | "blocked" => "Bottle",
        _ => "Hero",
    };
    state["sounds"][of].as_str().unwrap_or(default).to_string()
}

/// What the decider said, done: each alert sealed and pushed to every phone, collapsed by its task; clears told to the devices linked now, and quietly pushed where they were pushed.
async fn tell(zerod: &Zerod, board: &[Row], state: &Value, out: Out) {
    let tunnel = &zerod.integrations.tunnel;
    for alert in &out.pushes {
        // The ask it answers, so the phone's notification has its buttons: the task's (or a worker's) first still open.
        let asks = board.iter().find(|r| r.session == alert.session).map(|r| r.asks.clone()).unwrap_or_default();
        let ask = asks.iter().filter_map(|a| zerod.inbox.ask(&a.id)).find(|a| a.state == crate::ask::AskState::Waiting);
        // content-available: the phone's app woken a moment too, to tell the watch (its complications).
        let mut aps = json!({"alert": {"title": "Zero", "body": "A task has news"}, "mutable-content": 1, "content-available": 1});
        let sound = sound(state, &alert.state);
        if !sound.is_empty() {
            aps["sound"] = json!(format!("{sound}.aiff"))
        }
        with(zerod, |decider, _| {
            decider.pushing(&alert.session);
            Out::default()
        });
        // The task's id: the phone takes a notification's id for its task (to open it, reply to it, clear it).
        send(zerod, json!({"payload": {"aps": aps}, "note": note(alert, ask.as_ref()), "collapse": alert.session})).await;
    }
    if !out.cleared.is_empty() {
        tunnel.tell(&json!({"event": "clear", "ids": out.cleared}));
    }
    if !out.unpushed.is_empty() {
        send(zerod, json!({"payload": {"aps": {"content-available": 1}, "clear": out.unpushed}, "quiet": true})).await;
    }
}

/// The pushes the relay refused that are due again at `now`, posted again; refused once more, later still.
pub async fn retry(zerod: &Zerod, now: i64) {
    let mut due = vec![];
    with(zerod, |decider, _| {
        due = decider.retries(now);
        Out::default()
    });
    for retry in due {
        if !crate::tunnel::repush(zerod, &retry.push).await {
            with(zerod, |decider, _| {
                decider.again(retry, now);
                Out::default()
            });
        }
    }
}

/// Through the relay; what it can't send (it has no push key) goes to the app, to send with the Mac's own, if it's open.
/// What it refused is tried again (`retry`).
pub(crate) async fn send(zerod: &Zerod, push: Value) {
    let (fallback, refused) = match crate::tunnel::push(zerod, &push).await {
        Ok(sent) => (sent["fallback"].as_array().cloned().unwrap_or_default(), sent["refused"].as_array().cloned().unwrap_or_default()),
        Err(error) => return eprintln!("zerod: couldn't push: {error}"),
    };
    if !refused.is_empty() {
        with(zerod, |decider, _| {
            refused.into_iter().for_each(|push| decider.refused(push, crate::now_ms()));
            Out::default()
        });
    }
    // ponytail: with the app closed these are lost; the relay needs a push key of its own then.
    if !fallback.is_empty() {
        let event = json!({"event": "pushFallback", "fallback": fallback, "collapse": push["collapse"], "quiet": push["quiet"] == true});
        if !zerod.integrations.tunnel.tell_app(event) {
            eprintln!("zerod: {} pushes need the app's key, and Zero.app isn't open", fallback.len());
        }
    }
}
