//! What holds a task's messages, and what gets past: the user's and its lead's words always do (unless the user paused
//! it, it's blocked on an ask, or signed out), as do every other task's, however often they write (no limit: the user,
//! 2026-12-06). No queue outlives its reason: a task it waited on put away wakes it, and words a restart or an
//! unarchiving left behind go.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::temp_dir;
use crate::endings::{listening, turn};
use zerod::daemon::{Daemon, Options};
use zerod::model::{Change, Item, ItemKind, ItemStatus, Provider, Status};

struct Team {
    daemon: Arc<Daemon>,
    lead: String,
    fixer: String,
    verifier: String,
    sent: Arc<Mutex<String>>,
}

/// A lead and two workers, the fixer and its verifier (labelled "verifier"), each between turns.
async fn team(name: &str) -> Team {
    let home = temp_dir(name);
    let sent = Arc::new(Mutex::new(String::new()));
    let daemon = Daemon::open(&home.join("zerod"), listening(sent.clone())).unwrap();
    let lead = daemon.start(Provider::Claude, "lead", Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() }).unwrap();
    let fixer = daemon.spawn(&lead, Provider::Claude, "fix it", Default::default()).unwrap();
    let verifier = daemon.spawn(&lead, Provider::Claude, "verify it", Default::default()).unwrap();
    daemon.label(&verifier, Some("verifier"), None).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    for id in [&lead, &fixer, &verifier] {
        idle(&daemon, id).await
    }
    Team { daemon, lead, fixer, verifier, sent }
}

async fn idle(daemon: &Daemon, id: &str) {
    daemon.session(id).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
}

fn said(t: &Team) -> String {
    t.sent.lock().unwrap().clone()
}

#[tokio::test]
async fn an_empty_turn_end_wakes_no_one() {
    // Two tasks waiting on each other would wake each other forever on turns that say nothing.
    let t = team("held-empty").await;
    let (fixing, verifying) = (t.daemon.session(&t.fixer).unwrap(), t.daemon.session(&t.verifier).unwrap());
    turn(&fixing, 1, "fix it", "Fix pushed.\n\n[zero: waiting on verifier]").await;
    turn(&verifying, 1, "verify it", &format!("[zero: waiting on {}]", t.fixer)).await;
    assert!(!said(&t).contains("which you wait on"), "{}", said(&t));
    // One that waits on no one, ending with nothing to say, still wakes the task waiting on it.
    turn(&verifying, 2, "go on", "[zero: done]").await;
    assert!(said(&t).contains("verifier, which you wait on, ended its turn: nothing"), "{}", said(&t));
}

#[tokio::test]
async fn a_task_waiting_on_one_put_away_or_stopped_is_woken() {
    let t = team("held-archived").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    turn(&fixing, 1, "fix it", "Fix pushed.\n\n[zero: waiting on verifier]").await;
    t.daemon.archive(&t.verifier).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(said(&t).contains("verifier, which you wait on, was put away."), "{}", said(&t));
    assert!(!said(&t).contains("was put away.\\n"), "no way to reply to a task put away: {}", said(&t));

    // Its process ending mid-turn: stopped, not an old answer passed off as its turn's end.
    let other = t.daemon.spawn(&t.lead, Provider::Claude, "check it", Default::default()).unwrap();
    t.daemon.label(&other, Some("checker"), None).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    idle(&t.daemon, &other).await;
    turn(&fixing, 2, "go on", "Asked the checker.\n\n[zero: waiting on checker]").await;
    let checking = t.daemon.session(&other).unwrap();
    checking.change(Change::Status { status: Status::Working, turn: Some("c1".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    checking.change(Change::Status { status: Status::Offline, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(said(&t).contains("checker, which you wait on, stopped"), "{}", said(&t));
}

#[tokio::test]
async fn words_a_restart_left_for_a_parked_task_go_once_zerod_is_up() {
    // A hold kept in memory (the pair's limit) is gone with the restart: what it held is no longer held, and goes.
    let home = temp_dir("held-restart");
    let sent = Arc::new(Mutex::new(String::new()));
    let daemon = Daemon::open(&home.join("zerod"), listening(sent.clone())).unwrap();
    let id = daemon.start(Provider::Claude, "hi", Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() }).unwrap();
    crate::common::attached(&daemon, &id).await;
    daemon.session(&id).unwrap().change(Change::Status { status: Status::Offline, turn: None, error: None });
    drop(daemon);
    let report = zerod::model::from_line("01a1other", "round 3 findings");
    let queued = serde_json::json!([{"id": "q1", "text": report, "report": true}]);
    std::fs::write(home.join("zerod/sessions").join(&id).join("pending.json"), queued.to_string()).unwrap();

    let again = Daemon::open(&home.join("zerod"), listening(sent.clone())).unwrap();
    assert_eq!(again.deliver_stranded(), std::slice::from_ref(&id), "resumed for them");
    tokio::time::sleep(Duration::from_millis(200)).await;
    idle(&again, &id).await;
    assert!(sent.lock().unwrap().contains("round 3 findings"), "{}", sent.lock().unwrap());
    assert!(again.deliver_stranded().is_empty(), "once");
}

#[tokio::test]
async fn a_leads_words_bring_a_put_away_worker_back_past_what_it_left() {
    // Put away with words waiting, a worker comes back with them held for the user; its lead's words still go.
    let t = team("held-unarchived").await;
    t.daemon.session(&t.fixer).unwrap().change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    t.daemon.notify_from(&t.fixer, &t.verifier, "left behind").unwrap();
    t.daemon.archive(&t.fixer).await.unwrap();
    assert_eq!(t.daemon.notify_from(&t.fixer, &t.lead, "lead: back to it").unwrap(), None);
    tokio::time::sleep(Duration::from_millis(200)).await;
    idle(&t.daemon, &t.fixer).await;
    assert!(said(&t).contains("lead: back to it"), "{}", said(&t));
}

#[tokio::test]
async fn a_message_held_says_why() {
    let t = team("held-why").await;
    // Another task's words, however many came before: nothing holds them.
    assert_eq!(t.daemon.notify_from(&t.fixer, &t.verifier, "once more").unwrap(), None);
    t.daemon.pause(std::slice::from_ref(&t.fixer), Duration::from_millis(10)).await;
    let why = t.daemon.notify_from(&t.fixer, &t.lead, "lead").unwrap().expect("held while paused");
    assert!(why.contains("paused"), "{why}");
}

#[tokio::test]
async fn the_users_stop_holds_its_leads_words_too() {
    let t = team("held-stopped").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    fixing.change(Change::Status { status: Status::Working, turn: None, error: None });
    t.daemon.queue(&t.fixer, "the user's next words", &[]).unwrap();
    t.daemon.interrupt(&t.fixer).await.unwrap();
    idle(&t.daemon, &t.fixer).await;
    let why = t.daemon.notify_from(&t.fixer, &t.lead, "lead: go on").unwrap().expect("held for the user");
    assert!(why.contains("stopped"), "{why}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!said(&t).contains("lead: go on"), "{}", said(&t));
    assert!(!said(&t).contains("the user's next words"), "{}", said(&t));
}

#[tokio::test]
async fn the_users_own_message_lifts_their_stops_hold() {
    // Stopped with a message queued, the task's queue is held "until the user writes to it". Written to between turns
    // (sent, not queued), it was held on: every answer, report and message for it waited from then on, unseen. Now
    // what others say goes; the user's own message their Stop held still waits for their Release.
    let t = team("held-written").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    fixing.change(Change::Status { status: Status::Working, turn: None, error: None });
    t.daemon.queue(&t.fixer, "the user's next words", &[]).unwrap();
    t.daemon.interrupt(&t.fixer).await.unwrap();
    idle(&t.daemon, &t.fixer).await;
    t.daemon.send(&t.fixer, zerod::session::Message::text("carry on"), zerod::session::ModelChoice::default()).await.unwrap();
    let why = t.daemon.notify_from(&t.fixer, &t.lead, "lead: go on").unwrap();
    assert_eq!(why, None, "the user wrote to it: nothing holds its lead's words");
    turn(&fixing, 1, "carry on", "On it.").await;
    assert!(said(&t).contains("lead: go on"), "{}", said(&t));
    assert!(!said(&t).contains("the user's next words"), "still held for the user: {}", said(&t));
    assert!(t.daemon.queued(&t.fixer).1, "and shown held");
    t.daemon.release(&t.fixer).unwrap();
    // Waited for, not timed: released words go to its agent as fast as the machine gives the work, and a fixed fifth
    // of a second was too short at low priority.
    for _ in 0..1200 {
        if said(&t).contains("the user's next words") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await
    }
    assert!(said(&t).contains("the user's next words"), "{}", said(&t));
}

/// Words that couldn't be passed on aren't lost. A worker's Codex ended as its lead's words were on their way to it
/// mid-turn: taken from its queue to be sent, they go back to the front of it (before what was waiting behind them),
/// kept on disk as any waiting words, and its conversation says they go when Codex is back, not only that they
/// couldn't be passed on.
#[tokio::test]
async fn words_that_could_not_be_passed_on_wait_for_the_agent_to_be_back() {
    use tokio::io::AsyncReadExt;
    let home = temp_dir("held-not-passed");
    // Each agent started: what ends it when dropped (its output closes), by its task; and all zerod writes to them.
    let started: Arc<Mutex<Vec<(String, tokio::io::DuplexStream)>>> = Arc::default();
    let written: Arc<Mutex<String>> = Arc::default();
    let runtime: zerod::daemon::Runtime = {
        let (started, written) = (started.clone(), written.clone());
        Arc::new(move |conversation, _, _| {
            let (reads, ends) = tokio::io::duplex(1 << 16);
            let (writes, mut drain) = tokio::io::duplex(1 << 20);
            started.lock().unwrap().push((conversation.id.clone(), ends));
            let written = written.clone();
            tokio::spawn(async move {
                let mut chunk = [0u8; 4096];
                while let Ok(n @ 1..) = drain.read(&mut chunk).await {
                    written.lock().unwrap().push_str(&String::from_utf8_lossy(&chunk[..n]))
                }
            });
            Ok(zerod::session::Transport::new(reads, writes))
        })
    };
    let daemon = Daemon::open(&home.join("zerod"), runtime).unwrap();
    let lead = daemon.start(Provider::Claude, "lead", Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() }).unwrap();
    // The standalone starts a Codex worker only with a Codex account of Zero's.
    let account = zerod::signins::SignIn {
        id: String::new(),
        cli: Provider::Codex,
        kind: zerod::signins::Kind::CodexHome,
        label: "codex@example.com".into(),
        plan: None,
        variable: None,
        pending: false,
        at_limit: None,
    };
    daemon.signins.save(account).unwrap();
    let worker = daemon.spawn(&lead, Provider::Codex, "work", Default::default()).unwrap();
    let other = daemon.spawn(&lead, Provider::Claude, "other", Default::default()).unwrap();
    // Every step waited for by what it brings about, a minute at the most, never by a time that a busy machine
    // outlasts (it failed so in CI and under load).
    let until = async |what: &str, there: &dyn Fn() -> bool| {
        for _ in 0..1200 {
            if there() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await
        }
        panic!("never: {what}")
    };
    let session = daemon.session(&worker).unwrap();
    until("its Codex started", &|| session.is_attached()).await;
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    let pending = || std::fs::read_to_string(home.join("zerod/sessions").join(&worker).join("pending.json")).unwrap_or_default();
    // A sibling's words wait for its turn to end; its lead's go at once, mid-turn: taken from its queue to be sent.
    daemon.notify_from(&worker, &other, "from its sibling").unwrap();
    until("its sibling's words wait", &|| pending().contains("from its sibling")).await;
    daemon.notify_from(&worker, &lead, "from its lead").unwrap();
    until("its lead's words are taken to be sent", &|| !pending().contains("from its lead")).await;
    // Its Codex ends before it took them.
    let sent_before = written.lock().unwrap().len();
    started.lock().unwrap().retain(|(task, _)| *task != worker);
    let noted = || {
        let items = daemon.get(&worker).unwrap().items;
        items.into_iter().find_map(|i| match i.kind {
            zerod::model::ItemKind::Notice { text, .. } if text.starts_with("Couldn't pass on") => Some(text),
            _ => None,
        })
    };
    until("said in its conversation", &|| noted().is_some()).await;
    let note = noted().unwrap();
    assert!(note.contains("goes when Codex is back"), "{note}");
    // Not lost: back in its queue, or already given to the Codex zerod started again for them.
    let given_again = || written.lock().unwrap()[sent_before..].contains("from its lead");
    until("its lead's words are back, or went to its Codex started again", &|| pending().contains("from its lead") || given_again()).await;
    let kept = pending();
    assert!(kept.matches("from its lead").count() <= 1, "once: {kept}");
    if let (Some(leads), Some(siblings)) = (kept.find("from its lead"), kept.find("from its sibling")) {
        assert!(leads < siblings, "back at the front, before what waited behind them: {kept}");
    }
}

#[tokio::test]
async fn a_worker_waiting_on_its_lead_isnt_woken_by_its_turns() {
    // Its lead writes to it with zero send: the lead's turn ending is no news to it, or the two would ping-pong.
    let t = team("wait-lead").await;
    let (fixing, leading) = (t.daemon.session(&t.fixer).unwrap(), t.daemon.session(&t.lead).unwrap());
    turn(&fixing, 1, "fix it", &format!("Asked my lead.\n\n[zero: waiting on {}]", t.lead)).await;
    turn(&leading, 1, "go on", "Looked at the worker's question.\n\n[zero: waiting]").await;
    assert!(!said(&t).contains("which you wait on"), "{}", said(&t));
}

#[tokio::test]
async fn a_leads_words_reach_a_worker_stopped_at_a_usage_limit() {
    // The worker's turn ended at its limit; the user raised their plan. Nothing tells Zero the limit is gone until a
    // turn runs: its lead's word is that turn, not words a resume was for and never given (seen 2026-12-07). A limit
    // still there ends the turn again, and the lead hears so, though it heard the same before. Zero's own events
    // try too.
    let t = team("held-limited").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    let limit = "You've hit your usage limit. Try again at Dec 12th, 2026 10:20 PM.";
    let at_the_limit = |n: usize, said: String| {
        let fixing = fixing.clone();
        async move {
            fixing.change(Change::Status { status: Status::Working, turn: Some(format!("l{n}")), error: None });
            tokio::time::sleep(Duration::from_millis(100)).await;
            let user = ItemKind::User { text: said, images: vec![], sent: None, delivery: None };
            fixing.change(Change::Item { item: Item { at: None, id: format!("lu{n}"), turn: None, kind: user, status: ItemStatus::Done } });
            fixing.change(Change::Failed { failure: Some(zerod::model::Failure::of(limit)) });
            fixing.change(Change::Status { status: Status::Idle, turn: None, error: None });
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    };
    at_the_limit(1, "go on".into()).await;
    assert_eq!(said(&t).matches("hit a usage limit").count(), 1, "its lead heard: {}", said(&t));
    // Zero's own event is a try too, as a task's word is; the limit still there, the lead hears nothing new.
    t.daemon.tell_from_zero(&t.fixer, "A pull request you follow changed");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(said(&t).contains("A pull request you follow changed"), "given to the worker: {}", said(&t));
    at_the_limit(2, zerod::model::from_line("zero", "A pull request you follow changed")).await;
    assert_eq!(said(&t).matches("hit a usage limit").count(), 1, "the same news: {}", said(&t));
    assert_eq!(t.daemon.notify_from(&t.fixer, &t.lead, "The plan is raised: carry on").unwrap(), None, "not held");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(said(&t).contains("The plan is raised: carry on"), "given to the worker: {}", said(&t));
    at_the_limit(3, zerod::model::from_line(&t.lead, "The plan is raised: carry on")).await;
    assert_eq!(said(&t).matches("hit a usage limit").count(), 2, "its lead hears the limit is still there: {}", said(&t));
}

#[tokio::test]
async fn words_for_a_worker_at_a_usage_limit_with_a_reset_say_why_they_wait() {
    // Its CLI gave the limit with when it resets: words wait for the reset (which tells it to carry on), and the task
    // that wrote is told so, rather than the worker resumed for words it can't take.
    let t = team("held-until-reset").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    let limit = zerod::model::Usage { limited: true, resets_at: Some(zerod::now() + 3_600), ..Default::default() };
    fixing.change(Change::Usage { usage: limit });
    tokio::time::sleep(Duration::from_millis(200)).await;
    let held = t.daemon.notify_from(&t.fixer, &t.lead, "Are you there?").unwrap();
    assert!(held.as_deref().is_some_and(|why| why.contains("usage limit") && why.contains("resets")), "{held:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!said(&t).contains("Are you there?"), "{}", said(&t));
}

#[tokio::test]
async fn a_worker_woken_again_after_its_leads_words_isnt_reported_twice() {
    // Its lead's words were the last it was given; a later wake (a background run of its own) ends the same way: no
    // news for the lead. Only a turn that failed on the lead's words is said again.
    let t = team("held-no-repeat").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    turn(&fixing, 1, &zerod::model::from_line(&t.lead, "go on"), "Still on it.\n\n[zero: waiting]").await;
    fixing.change(Change::Status { status: Status::Working, turn: Some("t2".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    fixing.change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(said(&t).matches("is waiting: Still on it.").count(), 1, "{}", said(&t));
}

#[tokio::test]
async fn a_tasks_words_to_a_parked_task_that_cant_start_say_why_at_once() {
    // Words that resume a parked task: when it can't start (no account free to take over, no sandbox), the task that
    // wrote is told why as it sends, not left to find the task still offline minutes on (seen 2026-12-07).
    let t = team("held-cant-start").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    fixing.stop();
    for _ in 0..50 {
        if fixing.summary().status == Status::Offline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    t.daemon.has_no_sandbox();
    let said = t.daemon.notify_and_start(&t.fixer, &t.lead, "Carry on").await.unwrap();
    assert!(said.as_deref().is_some_and(|why| why.starts_with("can't start: ") && why.contains("in its queue")), "{said:?}");
    // One that starts says nothing.
    let t2 = team("held-can-start").await;
    let fixing = t2.daemon.session(&t2.fixer).unwrap();
    fixing.stop();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(t2.daemon.notify_and_start(&t2.fixer, &t2.lead, "Carry on").await.unwrap(), None);
}
