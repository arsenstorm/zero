//! What a task's change asks of the user, decided in zerod (alerts.rs): ported from ZeroCore's TaskAlerts with its
//! tests, case by case, then who is told (the phones, when the user is away) and when.
// Its tests of what the standalone lacks (phones, the direct path, the mesh) are left out of a standalone build, and
// the helpers only they use with them.
#![cfg_attr(feature = "standalone", allow(unused_imports, dead_code))]

use std::collections::HashMap;

use serde_json::json;
use zerod::alerts::{Alert, Decider, Kind, Row, announced, changes, due, needing_you, note, plain};

/// A lead's row as zerod's board sends it: its team's state, its own, and a worker's when it has one.
#[derive(Clone)]
struct R {
    id: String,
    state: String,
    own: Option<String>,
    worker: Option<String>,
    now: Option<String>,
    needs: Option<String>,
    trouble: Option<String>,
    asks: Vec<String>,
    quiet: bool,
    on_you: Vec<(String, String)>,
}

fn r(id: &str, state: &str) -> R {
    R {
        id: id.into(),
        state: state.into(),
        own: None,
        worker: None,
        now: None,
        needs: None,
        trouble: None,
        asks: vec![],
        quiet: false,
        on_you: vec![],
    }
}

impl R {
    fn own(mut self, own: &str) -> R {
        self.own = Some(own.into());
        self
    }
    fn worker(mut self, worker: &str) -> R {
        self.worker = Some(worker.into());
        self
    }
    fn now(mut self, now: &str) -> R {
        self.now = Some(now.into());
        self
    }
    fn needs(mut self, needs: &str) -> R {
        self.needs = Some(needs.into());
        self
    }
    fn trouble(mut self, trouble: &str) -> R {
        self.trouble = Some(trouble.into());
        self
    }
    fn asks(mut self, asks: &[&str]) -> R {
        self.asks = asks.iter().map(|a| a.to_string()).collect();
        self
    }
    fn quiet(mut self) -> R {
        self.quiet = true;
        self
    }
    fn on_you(mut self, issues: &[(&str, &str)]) -> R {
        self.on_you = issues.iter().map(|(t, x)| (t.to_string(), x.to_string())).collect();
        self
    }
    fn row(&self) -> Row {
        let team: Vec<_> =
            self.worker.iter().map(|w| json!({"session": format!("w-{}", self.id), "state": w, "place": "w", "asks": []})).collect();
        serde_json::from_value(json!({
            "session": self.id, "task": format!("Task {}", self.id), "workspace": "zero", "place": "p", "online": true,
            "state": self.state, "own": self.own.clone().unwrap_or(self.state.clone()),
            "now": self.now, "needs": self.needs, "trouble": self.trouble,
            "asks": self.asks.iter().enumerate().map(|(i, t)| json!({"id": format!("a{i}"), "title": t})).collect::<Vec<_>>(),
            "workers": team.len(), "team": team, "quiet": self.quiet,
            "issues": self.on_you.iter().map(|(t, x)| json!({"ticket": t, "state": "you", "text": x, "since": 0})).collect::<Vec<_>>(),
        }))
        .unwrap()
    }
}

fn rows(rows: &[R]) -> Vec<Row> {
    rows.iter().map(R::row).collect()
}

fn alert(session: &str, kind: Kind, state: &str, body: &str) -> Alert {
    Alert { session: session.into(), kind, state: state.into(), title: format!("Task {session}"), body: body.into() }
}

fn once(old: &[R], new: &[R]) -> (Vec<Alert>, Vec<String>) {
    changes(&rows(old), &rows(new), &mut HashMap::new())
}

#[test]
fn a_task_that_comes_to_need_the_user_is_an_alert() {
    let (alerts, cleared) = once(&[r("1", "working")], &[r("1", "needsYou").asks(&["Merge it?"])]);
    assert_eq!(alerts, [alert("1", Kind::NeedsYou, "needsYou", "Merge it?")]);
    assert!(cleared.is_empty());
}

#[test]
fn working_and_idle_are_no_alert() {
    let (alerts, cleared) = once(&[r("1", "idle")], &[r("1", "working")]);
    assert!(alerts.is_empty() && cleared.is_empty());
}

#[test]
fn a_finished_task_says_how_it_ended() {
    let (alerts, _) = once(&[r("1", "working")], &[r("1", "handed").needs("Merge the PR")]);
    assert_eq!(alerts, [alert("1", Kind::NeedsYou, "handed", "Over to you: Merge the PR")]);
    assert_eq!(needing_you(&rows(&[r("1", "handed").needs("Merge the PR")])), 0);
    let (done, _) = once(&[r("1", "working")], &[r("1", "done").now("Fixed the build")]);
    assert_eq!(done.iter().map(|a| a.body.as_str()).collect::<Vec<_>>(), ["Done: Fixed the build"]);
}

#[test]
fn a_task_in_trouble_says_why_not_its_last_answer() {
    let stuck = r("1", "trouble").now("The setting is built and installed").trouble("Running `cargo test` for 12 min · looks stuck");
    let (alerts, _) = once(&[r("1", "working")], &[stuck]);
    assert_eq!(alerts[0].body, "In trouble: Running cargo test for 12 min · looks stuck");
}

#[test]
fn a_worker_that_needs_the_user_is_its_leads_alert() {
    let (alerts, _) = once(&[r("1", "working")], &[r("1", "needsYou").own("working").worker("needsYou").asks(&["Which DB?"])]);
    assert_eq!(alerts, [alert("1", Kind::NeedsYou, "needsYou", "A worker needs you: Which DB?")]);
}

#[test]
fn a_worker_finishing_is_no_alert() {
    assert!(once(&[r("1", "working").worker("working")], &[r("1", "working").worker("done")]).0.is_empty());
}

#[test]
fn an_alert_moved_on_from_is_cleared() {
    let (alerts, cleared) = once(&[r("1", "needsYou")], &[r("1", "working")]);
    assert!(alerts.is_empty() && cleared == ["1"]);
    assert_eq!(once(&[r("1", "done")], &[]).1, ["1"]);
    assert_eq!(once(&[r("1", "answered")], &[r("1", "idle")]).1, ["1"]);
}

#[test]
fn the_badge_counts_tasks_waiting_on_the_user() {
    let board = rows(&[r("1", "needsYou"), r("2", "needsYou").own("working").worker("needsYou"), r("3", "done")]);
    assert_eq!(needing_you(&board), 2);
}

#[test]
fn the_same_standing_isnt_announced_twice() {
    let (alerts, cleared) = once(&[r("1", "needsYou").asks(&["A?"])], &[r("1", "needsYou").asks(&["A?", "B?"])]);
    assert!(alerts.is_empty() && cleared.is_empty());
}

#[test]
fn notifications_are_plain_text() {
    assert_eq!(plain("**PR #12** is `open`, see [the diff](https://x.dev)."), "PR #12 is open, see the diff.");
    assert_eq!(plain("## Done\n\n- [x] Tests pass\n- Ship _it_\n> quoted"), "Done · Tests pass · Ship it · quoted");
    assert_eq!(plain("```swift\nlet a = 1\n```\nAfter"), "let a = 1 · After");
    assert!(plain(&"word ".repeat(100)).chars().count() <= 200);
    assert_eq!(plain("snake_case_name stays"), "snake_case_name stays");
    let (alerts, _) = once(&[r("a", "working")], &[r("a", "answered").now("**Merged** `#42`")]);
    assert_eq!(alerts[0].body, "Replied: Merged #42");
}

#[test]
fn a_settled_task_back_to_the_same_end_after_zeros_turn_is_no_new_alert() {
    let mut announced = HashMap::new();
    assert_eq!(changes(&rows(&[r("1", "working")]), &rows(&[r("1", "done")]), &mut announced).0.len(), 1);
    changes(&rows(&[r("1", "done")]), &rows(&[r("1", "working")]), &mut announced);
    assert!(changes(&rows(&[r("1", "working")]), &rows(&[r("1", "done")]), &mut announced).0.is_empty());
    changes(&rows(&[r("2", "working")]), &rows(&[r("2", "needsYou").asks(&["Merge it?"])]), &mut announced);
    changes(&rows(&[r("2", "needsYou")]), &rows(&[r("2", "working")]), &mut announced);
    let again = changes(&rows(&[r("2", "working")]), &rows(&[r("2", "needsYou").asks(&["Deploy it?"])]), &mut announced);
    assert_eq!(again.0.len(), 1, "a task asking again is always news");
}

#[test]
fn a_reply_to_a_turn_zero_started_is_no_alert() {
    assert!(once(&[r("1", "working")], &[r("1", "answered").quiet()]).0.is_empty());
    assert_eq!(once(&[r("1", "working")], &[r("1", "answered")]).0.len(), 1, "a reply to the user is");
    let asking = once(&[r("1", "working")], &[r("1", "needsYou").asks(&["Merge it?"]).quiet()]);
    assert_eq!(asking.0.len(), 1, "what needs the user is news, whoever started the turn");
}

#[test]
fn a_task_back_at_the_same_open_question_after_zeros_turn_is_no_new_alert() {
    let mut announced = HashMap::new();
    let asking = r("1", "needsYou").asks(&["Merge it?"]);
    assert_eq!(changes(&rows(&[r("1", "working")]), &rows(std::slice::from_ref(&asking)), &mut announced).0.len(), 1);
    for _ in 0..2 {
        changes(&rows(std::slice::from_ref(&asking)), &rows(&[r("1", "working").asks(&["Merge it?"])]), &mut announced);
        let back = changes(&rows(&[r("1", "working").asks(&["Merge it?"])]), &rows(&[asking.clone().quiet()]), &mut announced);
        assert!(back.0.is_empty(), "the same question, still open: nothing new");
    }
    let another = changes(&rows(&[r("1", "working")]), &rows(&[r("1", "needsYou").asks(&["Merge it?", "Deploy it?"])]), &mut announced);
    assert_eq!(another.0.len(), 1);
}

#[test]
fn an_alert_sounded_at_the_mac_goes_to_the_phone_if_it_still_stands_minutes_later() {
    let start = 1_000_000;
    let replied =
        Alert { session: "1".into(), kind: Kind::Finished, state: "answered".into(), title: "Task 1".into(), body: "Replied: done".into() };
    let held = HashMap::from([("1".to_string(), (replied.clone(), start))]);
    let still = rows(&[r("1", "answered")]);
    assert!(due(&held, &still, start + 299_000, start, 300_000).is_empty(), "not yet");
    assert_eq!(due(&held, &still, start + 300_000, start, 300_000), std::slice::from_ref(&replied), "unseen five minutes on");
    assert!(due(&held, &rows(&[r("1", "read")]), start + 300_000, start, 300_000).is_empty(), "seen meanwhile");
    assert!(due(&held, &rows(&[r("1", "working")]), start + 300_000, start, 300_000).is_empty(), "moved on");
    assert!(due(&held, &still, start + 300_000, start + 60_000, 300_000).is_empty(), "the user was there after it came");
    assert_eq!(due(&held, &still, start + 300_000, start - 1_000, 300_000), [replied], "nobody there since");
}

#[test]
fn an_issue_that_turns_to_the_user_says_which_and_what_it_needs() {
    let mut announced = HashMap::new();
    let first = changes(
        &rows(&[r("1", "working")]),
        &rows(&[r("1", "needsYou").now("Two PRs are green.").on_you(&[("ENG-1", "merge decision")])]),
        &mut announced,
    );
    assert_eq!(first.0[0].body, "ENG-1: merge decision");
    let second = changes(
        &rows(&[r("1", "needsYou").on_you(&[("ENG-1", "merge decision")])]),
        &rows(&[r("1", "needsYou").on_you(&[("ENG-1", "merge decision"), ("ENG-2", "the OCI Apply")])]),
        &mut announced,
    );
    assert_eq!(second.0[0].body, "ENG-2: the OCI Apply");
}

#[test]
fn an_issue_still_on_the_user_is_not_news_again_after_each_turn() {
    let mut announced = HashMap::new();
    let issue = [("ENG-1", "Live in production; move it to PM review")];
    let first = changes(&rows(&[r("1", "working")]), &rows(&[r("1", "needsYou").now("Merged #1.").on_you(&issue)]), &mut announced);
    assert_eq!(first.0.len(), 1);
    changes(&rows(&[r("1", "needsYou").now("Merged #1.").on_you(&issue)]), &rows(&[r("1", "working").on_you(&issue)]), &mut announced);
    let again =
        changes(&rows(&[r("1", "working").on_you(&issue)]), &rows(&[r("1", "needsYou").now("Opened #2.").on_you(&issue)]), &mut announced);
    assert!(again.0.is_empty(), "the same issue, still on the user");
    let asked = changes(
        &rows(&[r("1", "working").on_you(&issue)]),
        &rows(&[r("1", "needsYou").now("Opened #3.").asks(&["Merge #3?"]).on_you(&issue)]),
        &mut announced,
    );
    assert_eq!(asked.0.len(), 1);
}

#[test]
fn what_stands_at_launch_is_not_news_once_the_task_moves_and_comes_back() {
    let issue = [("ENG-1", "Live in production; move it to PM review")];
    let at_launch = rows(&[r("1", "needsYou").now("Merged #1.").on_you(&issue)]);
    let mut announced = announced(&at_launch);
    changes(&at_launch, &rows(&[r("1", "working").on_you(&issue)]), &mut announced);
    let back =
        changes(&rows(&[r("1", "working").on_you(&issue)]), &rows(&[r("1", "needsYou").now("Opened #2.").on_you(&issue)]), &mut announced);
    assert!(back.0.is_empty());
}

#[test]
fn a_push_carries_the_ask_its_notification_answers() {
    let alert =
        Alert { session: "s1".into(), kind: Kind::NeedsYou, state: "needsYou".into(), title: "Task".into(), body: "Ship it?".into() };
    let agent = zerod::ask::AgentIdentity { name: "zerod-s1".into(), host: "mac".into(), ..Default::default() };
    let mut ask = zerod::ask::Ask::new(zerod::ask::AskKind::Choice, "Ship it?", agent, 3600);
    ask.options = vec!["Yes".into(), "Something else…".into()];
    let sealed = note(&alert, Some(&ask));
    assert_eq!(
        (sealed["title"].as_str(), sealed["ask"].as_str(), sealed["kind"].as_str()),
        (Some("Task"), Some(ask.id.as_str()), Some("choice"))
    );
    let options: Vec<String> = serde_json::from_str(sealed["options"].as_str().unwrap()).unwrap();
    assert_eq!(options, ["Yes", "Something else…"]);
    ask.state = zerod::ask::AskState::Answered;
    assert_eq!(note(&alert, Some(&ask)), json!({"title": "Task", "body": "Ship it?"}));
    assert_eq!(note(&alert, None), json!({"title": "Task", "body": "Ship it?"}));
}

// Who is told, and when: the phones when the user is away; at the Mac, held, and the phones five minutes on.

fn all(_: Kind) -> bool {
    true
}

#[test]
fn away_a_row_that_needs_the_user_is_pushed_and_its_clear_goes_only_where_it_was_pushed() {
    let mut decider = Decider::default();
    assert!(decider.board(rows(&[r("1", "working"), r("2", "working")]), 0, true, &all).is_empty(), "the first board is how things stand");
    let told = decider.board(rows(&[r("1", "needsYou").asks(&["Merge it?"]), r("2", "working")]), 1_000, true, &all);
    assert_eq!(told.pushes, [alert("1", Kind::NeedsYou, "needsYou", "Merge it?")]);
    let moved = decider.board(rows(&[r("1", "working"), r("2", "needsYou")]), 2_000, false, &all);
    assert_eq!(moved.cleared, ["1"]);
    assert_eq!(moved.unpushed, ["1"], "a quiet clear for the one pushed");
    assert!(moved.pushes.is_empty(), "at the Mac: held, not pushed");
    let again = decider.board(rows(&[r("1", "working"), r("2", "working")]), 3_000, false, &all);
    assert_eq!((again.cleared, again.unpushed), (vec!["2".to_string()], vec![]), "never pushed, no quiet push");
}

#[test]
fn at_the_mac_an_alert_is_held_and_pushed_five_minutes_on_unless_the_user_was_there() {
    let mut decider = Decider::default();
    decider.board(rows(&[r("1", "working"), r("2", "working")]), 0, false, &all);
    assert!(decider.board(rows(&[r("1", "needsYou"), r("2", "done")]), 10_000, false, &all).pushes.is_empty());
    assert!(decider.tick(309_000, 0).pushes.is_empty(), "not five minutes yet");
    let due = decider.tick(310_000, 0);
    assert_eq!(due.pushes.iter().map(|a| a.session.as_str()).collect::<Vec<_>>(), ["1", "2"]);
    assert!(decider.tick(400_000, 0).pushes.is_empty(), "once");
    decider.board(rows(&[r("1", "working"), r("2", "working")]), 410_000, false, &all);
    decider.board(rows(&[r("1", "needsYou").asks(&["Again?"]), r("2", "working")]), 420_000, false, &all);
    assert!(decider.tick(720_000, 500_000).pushes.is_empty(), "the user touched the Mac since: they heard it");
}

#[test]
fn a_kind_switched_off_is_never_pushed() {
    let mut decider = Decider::default();
    decider.board(rows(&[r("1", "working")]), 0, true, &all);
    let finished_off = |kind: Kind| kind != Kind::Finished;
    assert!(decider.board(rows(&[r("1", "done")]), 1_000, true, &finished_off).pushes.is_empty());
    decider.board(rows(&[r("1", "working")]), 2_000, true, &finished_off);
    assert_eq!(decider.board(rows(&[r("1", "trouble")]), 3_000, true, &finished_off).pushes.len(), 1);
}

#[test]
fn a_decider_started_again_from_what_it_kept_pushes_nothing_new_and_still_clears() {
    let mut decider = Decider::default();
    decider.board(rows(&[r("1", "working")]), 0, true, &all);
    decider.board(rows(&[r("1", "needsYou").asks(&["Merge it?"])]), 1_000, true, &all);
    let kept = serde_json::to_value(&decider).unwrap();
    let mut again: Decider = serde_json::from_value(kept).unwrap();
    assert!(again.board(rows(&[r("1", "needsYou").asks(&["Merge it?"])]), 5_000, true, &all).is_empty(), "the board as it stood");
    let moved = again.board(rows(&[r("1", "working")]), 6_000, true, &all);
    assert_eq!(moved.unpushed, ["1"], "what it pushed before is cleared after");
}

// The decider at work in zerod: its board, the phones through the stand-in relay, the app attached or not.

use crate::common::temp_dir;
use crate::tunnel::{Phone, Relay, call, code, host, phone, relay};
use std::path::PathBuf;
use std::time::Duration;
use zerod::images::unbase64;
use zerod::noise::{Key, open_note};

/// A Mac with two phones taking pushes, and a task on it that's idle.
async fn mac_with_phones(name: &str) -> (PathBuf, zerod::server::Zerod, Key, Relay, Vec<(Key, Phone)>, String) {
    let (dir, relay) = (temp_dir(name), relay().await);
    let (socket, zerod, mac) = host(&dir, &relay, name).await;
    let mut phones = vec![];
    for token in ["apns-1", "apns-2"] {
        let (key, invite) = (Key::random(), code(&socket, "work").await);
        let mut device = phone(&relay, name, mac.public(), &key, json!({"name": token, "code": invite.code})).await.unwrap();
        device.call(json!({"op": "pushToken", "token": token})).await.unwrap();
        phones.push((key, device));
    }
    let options = zerod::daemon::Options { cwd: Some(dir.to_str().unwrap().into()), label: Some("Ship it".into()), ..Default::default() };
    let id = zerod.daemon.start(zerod::model::Provider::Claude, "hi", options).unwrap();
    crate::common::attached(&zerod.daemon, &id).await;
    let idle = zerod::model::Change::Status { status: zerod::model::Status::Idle, turn: None, error: None };
    zerod.daemon.session(&id).unwrap().change(idle);
    // The board as it stands, taken in first.
    tokio::time::sleep(Duration::from_millis(600)).await;
    (socket, zerod, mac, relay, phones, id)
}

/// The task asks the user something, as its agent's `zero ask` does.
fn ask(zerod: &zerod::server::Zerod, id: &str, title: &str) -> String {
    let agent = zerod::ask::AgentIdentity { name: format!("zerod-{id}"), host: "mac".into(), ..Default::default() };
    zerod.inbox.create(zerod::ask::Ask::new(zerod::ask::AskKind::Choice, title, agent, 3600), false).id
}

/// The pushes the relay was given, once `there` holds of them: waited for, a minute at the most, as a push is sent
/// when its work is done and that takes as long as the machine gives it (a build at low priority gives little).
/// What is expected NOT to come is still waited out by time (`pushes_after`): nothing else can show that.
async fn pushes_when(relay: &Relay, there: impl Fn(&[serde_json::Value]) -> bool) -> Vec<serde_json::Value> {
    for _ in 0..1200 {
        let pushes = relay.pushes.lock().unwrap().clone();
        if there(&pushes) {
            return pushes;
        }
        tokio::time::sleep(Duration::from_millis(50)).await
    }
    relay.pushes.lock().unwrap().clone()
}

async fn pushes_after(relay: &Relay, wait: Duration) -> Vec<serde_json::Value> {
    tokio::time::sleep(wait).await;
    relay.pushes.lock().unwrap().clone()
}

/// A Mac whose one device is the iPhone app's page, holding a token and the note key it gives (returned), and an idle
/// task on it (its id); the user's input on the Mac as `idle` says.
async fn mac_with_a_page(name: &str, idle: zerod::alerts::IdleSource) -> (zerod::server::Zerod, Key, Relay, Key, String) {
    let (dir, relay) = (temp_dir(name), relay().await);
    let zerod = crate::tunnel::zerod_in(&dir);
    zerod::alerts::idle_from(&zerod, idle);
    let (socket, zerod, mac) = crate::tunnel::host_with(&dir, zerod, &relay, name).await;
    let invite = crate::remote::browser_code(&socket).await;
    let hello = crate::remote::hello(Some(&invite.code));
    let mut page = phone(&relay, name, mac.public(), &Key::random(), hello).await.unwrap();
    let notify = Key::random();
    let note = zerod::images::base64(&notify.public());
    page.call(json!({"op": "pushToken", "token": "apns-page", "note": note})).await.unwrap();
    let options = zerod::daemon::Options { cwd: Some(dir.to_str().unwrap().into()), label: Some("Ship it".into()), ..Default::default() };
    let id = zerod.daemon.start(zerod::model::Provider::Claude, "hi", options).unwrap();
    crate::common::attached(&zerod.daemon, &id).await;
    let idle = zerod::model::Change::Status { status: zerod::model::Status::Idle, turn: None, error: None };
    zerod.daemon.session(&id).unwrap().change(idle);
    tokio::time::sleep(Duration::from_millis(600)).await;
    (zerod, mac, relay, notify, id)
}

/// The iPhone app's page, a browser on this Mac's relay: a task that needs the user is pushed to it, sealed for its
/// note key, through this Mac's own relay registration. In both builds: the standalone runs alerts too (Zero Dev alone
/// doesn't).
#[tokio::test]
async fn a_task_that_needs_the_user_is_pushed_to_the_iphone_apps_page() {
    let (zerod, mac, relay, notify, id) = mac_with_a_page("alerts-page", || None).await;
    ask(&zerod, &id, "Merge it?");
    let pushes = pushes_when(&relay, |pushes| !pushes.is_empty()).await;
    let push = pushes.iter().find(|p| p["token"] == "apns-page").expect("a push to the page");
    assert_eq!(push["payload"]["from"], zerod::images::base64(&mac.public()));
    let sealed = open_note(&unbase64(push["payload"]["zero"].as_str().unwrap()).unwrap(), &notify, &mac.public()).unwrap();
    let said: serde_json::Value = serde_json::from_slice(&sealed).unwrap();
    assert_eq!((said["title"].as_str(), said["body"].as_str()), (Some("Ship it"), Some("Merge it?")));
}

/// With no app saying where the user is, the Mac's own input does (the app's rule): touched in the last two minutes
/// and not locked, they're at the Mac and the phone stays quiet; away or locked, it's pushed.
#[tokio::test]
async fn with_no_app_the_macs_idle_time_says_whether_the_user_is_away() {
    use zerod::alerts::{Idle, IdleSource};
    let at_the_mac: IdleSource = || Some(Idle { ms: 10_000, locked: false });
    let away: IdleSource = || Some(Idle { ms: 300_000, locked: false });
    let locked: IdleSource = || Some(Idle { ms: 10_000, locked: true });
    for (name, idle, pushed) in [("alerts-at-mac", at_the_mac, false), ("alerts-away", away, true), ("alerts-locked", locked, true)] {
        let (zerod, _, relay, _, id) = mac_with_a_page(name, idle).await;
        ask(&zerod, &id, "Merge it?");
        let pushes = match pushed {
            true => pushes_when(&relay, |pushes| !pushes.is_empty()).await,
            false => pushes_after(&relay, Duration::from_secs(3)).await,
        };
        assert_eq!(!pushes.is_empty(), pushed, "{name}: {pushes:?}");
    }
}

// Pushes to phones: the standalone serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn with_the_app_closed_a_task_that_needs_the_user_is_pushed_sealed_to_each_phone() {
    let (_socket, zerod, mac, relay, phones, id) = mac_with_phones("alerts-1").await;
    let asked = ask(&zerod, &id, "Merge it?");
    let pushes = pushes_when(&relay, |pushes| pushes.len() >= 2).await;
    assert_eq!(pushes.len(), 2, "one per phone: {pushes:?}");
    for (key, _) in &phones {
        let push = pushes
            .iter()
            .find(|p| p["payload"]["zero"].as_str().and_then(unbase64).and_then(|s| open_note(&s, key, &mac.public()).ok()).is_some())
            .expect("sealed for this phone");
        assert_eq!(push["collapse"], json!(id), "the task's id, as the phone reads a notification's (tap, reply, clear)");
        let sealed = open_note(&unbase64(push["payload"]["zero"].as_str().unwrap()).unwrap(), key, &mac.public()).unwrap();
        let note: serde_json::Value = serde_json::from_slice(&sealed).unwrap();
        assert_eq!(
            (note["title"].as_str(), note["body"].as_str(), note["ask"].as_str()),
            (Some("Ship it"), Some("Merge it?"), Some(asked.as_str()))
        );
        assert_eq!(push["payload"]["aps"]["sound"], "Blow.aiff");
        assert!(!push.to_string().contains("Merge it?"), "the words go only sealed");
    }
    zerod.inbox.withdraw(&asked, None);
    let pushes = pushes_when(&relay, |pushes| pushes.iter().filter(|p| p["quiet"] == true).count() >= 2).await;
    let quiet: Vec<_> = pushes.iter().filter(|p| p["quiet"] == true).collect();
    assert_eq!(quiet.len(), 2, "the clear, quietly, to each phone: {pushes:?}");
    assert_eq!(quiet[0]["payload"]["clear"], json!([id]));
}

// Pushes to phones: the standalone serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn an_app_that_hasnt_said_where_the_user_is_still_decides_and_one_that_has_leaves_it_to_zerod() {
    let (socket, zerod, _mac, relay, _phones, id) = mac_with_phones("alerts-2").await;
    // Zero.app as installed before: it pushes itself.
    let app = tokio::net::UnixStream::connect(&socket).await.unwrap();
    let (read, mut write) = app.into_split();
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    write.write_all(b"{\"id\":1,\"op\":\"serveDevices\"}\n").await.unwrap();
    let mut lines = tokio::io::BufReader::new(read).lines();
    lines.next_line().await.unwrap();
    let first = ask(&zerod, &id, "Merge it?");
    assert!(pushes_after(&relay, Duration::from_millis(1500)).await.is_empty(), "not twice: the app pushed this one");
    zerod.inbox.withdraw(&first, None);
    assert!(pushes_after(&relay, Duration::from_millis(1500)).await.is_empty(), "no quiet clear for a push zerod didn't send");
    // The app says the user is away from the Mac: zerod pushes from now on.
    call(&socket, json!({"op": "presence", "args": {"present": false, "input": 0}})).await.unwrap();
    ask(&zerod, &id, "Deploy it?");
    let pushed = || relay.pushes.lock().unwrap().iter().filter(|p| p["quiet"] != true).count();
    crate::common::eventually("a push to each phone", || pushed() >= 2).await;
    assert_eq!(pushed(), 2);
    drop((write, lines));
}

// Pushes to phones: the standalone serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_phone_looking_at_a_task_clears_its_push_from_the_others() {
    let (_socket, zerod, _mac, relay, mut phones, id) = mac_with_phones("alerts-3").await;
    ask(&zerod, &id, "Merge it?");
    assert_eq!(pushes_when(&relay, |pushes| pushes.len() >= 2).await.len(), 2);
    phones[0].1.call(json!({"op": "looked", "session": id})).await.unwrap();
    let cleared =
        |pushes: &[serde_json::Value]| pushes.iter().filter(|p| p["quiet"] == true && p["payload"]["clear"] == json!([id])).count();
    let pushes = pushes_when(&relay, |pushes| cleared(pushes) >= 2).await;
    assert_eq!(cleared(&pushes), 2, "{pushes:?}");
    let told = phones[1].1.line().await.unwrap();
    assert_eq!((told["event"].as_str(), told["ids"].clone()), (Some("clear"), json!([id])), "a phone linked now is told at once");
}

#[test]
fn a_refused_push_is_tried_again_a_minute_on_then_each_wait_twice_the_last_until_ten_minutes_old() {
    let mut decider = Decider::default();
    decider.board(rows(&[r("1", "working")]), 0, true, &all);
    decider.board(rows(&[r("1", "needsYou")]), 1_000, true, &all);
    decider.refused(json!({"collapse": "1"}), 1_000);
    assert!(decider.retries(60_999).is_empty(), "not a minute yet");
    let due = decider.retries(61_000);
    assert_eq!(due.len(), 1);
    decider.again(due.into_iter().next().unwrap(), 61_000);
    assert!(decider.retries(180_999).is_empty(), "two minutes on");
    let due = decider.retries(181_000);
    decider.again(due.into_iter().next().unwrap(), 181_000);
    assert!(decider.retries(420_999).is_empty(), "four minutes on");
    let due = decider.retries(421_000);
    decider.again(due.into_iter().next().unwrap(), 421_000);
    assert!(decider.retries(10_000_000).is_empty(), "the next would be over ten minutes old: dropped");
    // One for a task the user has seen since: not tried again; a quiet clear always is.
    decider.refused(json!({"collapse": "1"}), 500_000);
    decider.refused(json!({"quiet": true, "payload": {"clear": ["2"]}}), 500_000);
    decider.looked("1");
    assert_eq!(decider.retries(560_000).len(), 1);
}

/// A Terminal push (terminal.rs) is no task's: its collapse id is its own, never on the board, and nothing clears it.
/// Refused, it is tried again a minute on, as a task's, never dropped at the next tick: it is the user's only alarm
/// that someone opened a shell on their Mac.
#[test]
fn a_refused_terminal_push_is_tried_again() {
    let mut decider = Decider::default();
    decider.refused(json!({"collapse": "terminal-opened-1796677383000-0", "token": "a"}), 1_000);
    assert!(decider.retries(30_000).is_empty(), "not a minute yet");
    let due = decider.retries(61_000);
    assert_eq!(due.len(), 1, "dropped before its retry");
    decider.again(due.into_iter().next().unwrap(), 61_000);
    assert_eq!(decider.retries(181_000).len(), 1, "dropped before its second retry");
}

#[test]
fn a_newer_push_for_a_task_replaces_its_older_retry() {
    let mut decider = Decider::default();
    decider.board(rows(&[r("1", "working")]), 0, true, &all);
    decider.board(rows(&[r("1", "needsYou")]), 1_000, true, &all);
    decider.refused(json!({"collapse": "1", "token": "a", "note": "Needs you"}), 1_000);
    decider.refused(json!({"collapse": "1", "token": "b", "note": "Needs you"}), 1_000);
    // Refused again for one phone, newer: it replaces that phone's older one only.
    decider.refused(json!({"collapse": "1", "token": "a", "note": "Done"}), 2_000);
    let due = decider.retries(62_000);
    assert_eq!(due.len(), 2);
    // A newer push for the task going out: no older one for it is tried after.
    decider.refused(json!({"collapse": "1", "token": "a", "note": "Needs you"}), 70_000);
    decider.pushing("1");
    assert!(decider.retries(1_000_000).is_empty());
}

// Pushes to phones: the standalone serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_push_the_relay_refuses_goes_again_later() {
    let (_socket, zerod, _mac, relay, _phones, id) = mac_with_phones("alerts-5").await;
    relay.refusing.store(2, std::sync::atomic::Ordering::SeqCst);
    ask(&zerod, &id, "Merge it?");
    assert!(pushes_after(&relay, Duration::from_millis(1500)).await.is_empty(), "both refused");
    zerod::alerts::retry(&zerod, zerod::now_ms() + 61_000).await;
    let pushes = pushes_when(&relay, |pushes| pushes.iter().filter(|p| p["collapse"] == json!(id)).count() >= 2).await;
    assert_eq!(pushes.iter().filter(|p| p["collapse"] == json!(id)).count(), 2, "{pushes:?}");
}

#[tokio::test]
async fn presence_is_the_apps_to_tell() {
    let home = temp_dir("alerts-4");
    let mut zerod = crate::tunnel::zerod_in(&home);
    zerod.peers = std::sync::Arc::new(|_| false);
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(zerod, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let told = call(&socket, json!({"op": "presence", "args": {"present": true, "input": 0}})).await;
    assert!(told.unwrap_err().contains("only Zero.app"));
}
