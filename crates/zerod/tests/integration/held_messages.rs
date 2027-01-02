//! What holds a task's messages, and what gets past: the user's and its lead's words always do (unless the user paused
//! it, it's blocked on an ask, or signed out), as do every other task's, however often they write (no limit: the user,
//! 2026-12-06). No queue outlives its reason: a task it waited on put away wakes it, and words a restart or an
//! unarchiving left behind go.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::{eventually, temp_dir};
use crate::endings::listening;
use zerod::daemon::{Daemon, Options};
use zerod::model::{Change, Item, ItemKind, ItemStatus, Provider, Status};

struct Team {
    daemon: Arc<Daemon>,
    lead: String,
    fixer: String,
    verifier: String,
    sent: Arc<Mutex<String>>,
    home: std::path::PathBuf,
}

/// A lead and two workers, the fixer and its verifier (labelled "verifier"), each between turns.
async fn team(name: &str) -> Team {
    team_on(name, listening).await
}

/// `team`, its agents started by `runtime` (given where they write what they're sent).
async fn team_on(name: &str, runtime: impl FnOnce(Arc<Mutex<String>>) -> zerod::daemon::Runtime) -> Team {
    let home = temp_dir(name);
    let sent = Arc::new(Mutex::new(String::new()));
    let daemon = Daemon::open(&home.join("zerod"), runtime(sent.clone())).unwrap();
    let lead = daemon.start(Provider::Claude, "lead", Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() }).unwrap();
    let fixer = daemon.spawn(&lead, Provider::Claude, "fix it", Default::default()).unwrap();
    let verifier = daemon.spawn(&lead, Provider::Claude, "verify it", Default::default()).unwrap();
    daemon.label(&verifier, Some("verifier"), None).unwrap();
    // Each first turn begun (its prompt written), however long a busy machine takes: one that begins after it's set
    // idle is mid-turn again, and takes its lead's words at once.
    for prompt in ["lead", "fix it", "verify it"] {
        let seen = format!("\"content\":\"{prompt}\"");
        eventually(&format!("the prompt {prompt}"), || sent.lock().unwrap().contains(&seen)).await;
    }
    let t = Team { daemon, lead, fixer, verifier, sent, home: home.join("zerod") };
    settle(&t).await;
    t
}

/// Each of the team between turns with nothing waiting for it: the workers' turns set idle end unanswered, which their
/// lead hears, and hearing it starts a turn of its own, set idle in turn. Twice in a row, so nothing is on its way.
async fn settle(t: &Team) {
    let mut quiet = 0;
    for _ in 0..500 {
        let mut settled = true;
        for id in [&t.lead, &t.fixer, &t.verifier] {
            let session = t.daemon.session(id).unwrap();
            if session.summary().status != Status::Idle {
                session.change(Change::Status { status: Status::Idle, turn: None, error: None });
                settled = false;
            }
            if waiting(t, id).contains("\"text\"") {
                settled = false;
            }
        }
        quiet = if settled { quiet + 1 } else { 0 };
        if quiet == 2 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the team never settled: {}", said(t));
}

/// What waits in `id`'s queue (pending.json), as kept.
fn waiting(t: &Team, id: &str) -> String {
    std::fs::read_to_string(t.home.join("sessions").join(id).join("pending.json")).unwrap_or_default()
}

/// What `id` was told: given to it, or queued for its next turn (it's in one yet). Read in this order, words moving from
/// the queue to it in between are missed, never counted twice: counts are waited for (`eventually`).
fn told(t: &Team, id: &str) -> String {
    said(t) + &waiting(t, id)
}

async fn idle(daemon: &Daemon, id: &str) {
    daemon.session(id).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
}

/// Until zerod has heard `id` as `attention`.
async fn heard(daemon: &Daemon, id: &str, attention: zerod::model::Attention) {
    eventually(&format!("{id} heard as {attention:?}"), || daemon.heard_as(id) == Some(attention)).await
}

/// A turn: the user's message (or Zero's), the agent's answer, between turns again; each step heard before the next,
/// so a busy machine never hears the turn only once it's over (and misses that it was one).
async fn turn(session: &zerod::session::Session, daemon: &Daemon, n: usize, said: &str, answer: &str) {
    session.change(Change::Status { status: Status::Working, turn: Some(format!("t{n}")), error: None });
    heard(daemon, &session.id(), zerod::model::Attention::Working).await;
    let item = |id: String, kind| Change::Item { item: Item { at: None, id, turn: None, kind, status: ItemStatus::Done } };
    session.change(item(format!("u{n}"), ItemKind::User { text: said.into(), images: vec![], sent: None, delivery: None }));
    session.change(item(format!("a{n}"), ItemKind::Agent { text: answer.into(), final_answer: true }));
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    // Heard as ended, or heard and acted on: Zero gave it its next words at once (sent back, woken), a turn again.
    let id = session.id();
    eventually("the turn's end heard", || {
        daemon.heard_as(&id).is_some_and(|a| a != zerod::model::Attention::Working) || session.summary().status != Status::Idle
    })
    .await;
}

fn said(t: &Team) -> String {
    t.sent.lock().unwrap().clone()
}

#[tokio::test]
async fn an_empty_turn_end_wakes_no_one() {
    // Two tasks waiting on each other would wake each other forever on turns that say nothing.
    let t = team("held-empty").await;
    let (fixing, verifying) = (t.daemon.session(&t.fixer).unwrap(), t.daemon.session(&t.verifier).unwrap());
    turn(&fixing, &t.daemon, 1, "fix it", "Fix pushed.\n\n[zero: waiting on verifier]").await;
    turn(&verifying, &t.daemon, 1, "verify it", &format!("[zero: waiting on {}]", t.fixer)).await;
    assert!(!said(&t).contains("which you wait on"), "{}", said(&t));
    // One that waits on no one, ending with nothing to say, still wakes the task waiting on it.
    turn(&verifying, &t.daemon, 2, "go on", "[zero: done]").await;
    eventually("the fixer woken", || told(&t, &t.fixer).contains("verifier, which you wait on, ended its turn: nothing")).await;
}

#[tokio::test]
async fn a_task_waiting_on_one_put_away_or_stopped_is_woken() {
    let t = team("held-archived").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    turn(&fixing, &t.daemon, 1, "fix it", "Fix pushed.\n\n[zero: waiting on verifier]").await;
    t.daemon.archive(&t.verifier).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(said(&t).contains("verifier, which you wait on, was put away."), "{}", said(&t));
    assert!(!said(&t).contains("was put away.\\n"), "no way to reply to a task put away: {}", said(&t));

    // Its process ending mid-turn: stopped, not an old answer passed off as its turn's end.
    let other = t.daemon.spawn(&t.lead, Provider::Claude, "check it", Default::default()).unwrap();
    t.daemon.label(&other, Some("checker"), None).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    idle(&t.daemon, &other).await;
    turn(&fixing, &t.daemon, 2, "go on", "Asked the checker.\n\n[zero: waiting on checker]").await;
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
    turn(&fixing, &t.daemon, 1, "carry on", "On it.").await;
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
    turn(&fixing, &t.daemon, 1, "fix it", &format!("Asked my lead.\n\n[zero: waiting on {}]", t.lead)).await;
    turn(&leading, &t.daemon, 1, "go on", "Looked at the worker's question.\n\n[zero: waiting]").await;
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
        let daemon = t.daemon.clone();
        async move {
            fixing.change(Change::Status { status: Status::Working, turn: Some(format!("l{n}")), error: None });
            heard(&daemon, &fixing.id(), zerod::model::Attention::Working).await;
            let user = ItemKind::User { text: said, images: vec![], sent: None, delivery: None };
            fixing.change(Change::Item { item: Item { at: None, id: format!("lu{n}"), turn: None, kind: user, status: ItemStatus::Done } });
            fixing.change(Change::Failed { failure: Some(zerod::model::Failure::of(limit)) });
            fixing.change(Change::Status { status: Status::Idle, turn: None, error: None });
            heard(&daemon, &fixing.id(), zerod::model::Attention::Limited).await;
        }
    };
    let limits = || told(&t, &t.lead).matches("hit a usage limit").count();
    at_the_limit(1, "go on".into()).await;
    eventually("its lead hears of the limit", || limits() == 1).await;
    // Zero's own event is a try too, as a task's word is; the limit still there, the lead hears nothing new.
    t.daemon.tell_from_zero(&t.fixer, "A pull request you follow changed");
    eventually("Zero's event given to the worker", || said(&t).contains("A pull request you follow changed")).await;
    at_the_limit(2, zerod::model::from_line("zero", "A pull request you follow changed")).await;
    eventually("no news for its lead", || limits() == 1).await;
    assert_eq!(t.daemon.notify_from(&t.fixer, &t.lead, "The plan is raised: carry on").unwrap(), None, "not held");
    eventually("its lead's words given to the worker", || said(&t).contains("The plan is raised: carry on")).await;
    at_the_limit(3, zerod::model::from_line(&t.lead, "The plan is raised: carry on")).await;
    eventually("its lead hears the limit is still there", || limits() == 2).await;
}

#[tokio::test]
async fn words_for_a_worker_at_a_usage_limit_with_a_reset_say_why_they_wait() {
    // Its CLI gave the limit with when it resets: words wait for the reset (which tells it to carry on), and the task
    // that wrote is told so, rather than the worker resumed for words it can't take.
    let t = team("held-until-reset").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    let limit = zerod::model::Usage { limited: true, resets_at: Some(zerod::now() + 3_600), ..Default::default() };
    fixing.change(Change::Usage { usage: limit });
    eventually("the worker at its limit", || fixing.summary().attention() == zerod::model::Attention::Limited).await;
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
    turn(&fixing, &t.daemon, 1, &zerod::model::from_line(&t.lead, "go on"), "Still on it.\n\n[zero: waiting]").await;
    let reports = || told(&t, &t.lead).matches("is waiting: Still on it.").count();
    eventually("its lead hears the first turn", || reports() == 1).await;
    fixing.change(Change::Status { status: Status::Working, turn: Some("t2".into()), error: None });
    heard(&t.daemon, &t.fixer, zerod::model::Attention::Working).await;
    fixing.change(Change::Status { status: Status::Idle, turn: None, error: None });
    eventually("its end heard", || t.daemon.heard_as(&t.fixer) != Some(zerod::model::Attention::Working)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reports(), 1, "and only that: {}", told(&t, &t.lead));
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
    // An error, so `zero send` exits non-zero (2026-12-22: it exited 0, and the words went unheard).
    let why = t.daemon.notify_and_start(&t.fixer, &t.lead, "Carry on").await.unwrap_err();
    assert!(why.starts_with(&format!("{} can't start: ", t.fixer)) && why.contains("in its queue"), "{why}");
    // One that starts says nothing.
    let t2 = team("held-can-start").await;
    let fixing = t2.daemon.session(&t2.fixer).unwrap();
    fixing.stop();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(t2.daemon.notify_and_start(&t2.fixer, &t2.lead, "Carry on").await.unwrap(), None);
}

/// A lead lifts the hold of a worker the user stopped (`zero unpause` naming it): what waited for it goes, the user's
/// own queued words with it, as their Release would (the user, 2026-12-30). With no task named, nothing the user
/// stopped is let go: only what was paused.
#[tokio::test]
async fn a_lead_unpausing_its_worker_lifts_the_users_stop() {
    let t = team("held-unpaused").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    fixing.change(Change::Status { status: Status::Working, turn: None, error: None });
    t.daemon.queue(&t.fixer, "the user's next words", &[]).unwrap();
    t.daemon.interrupt(&t.fixer).await.unwrap();
    idle(&t.daemon, &t.fixer).await;
    assert!(t.daemon.notify_from(&t.fixer, &t.lead, "lead: go on").unwrap().is_some(), "held for the user");
    t.daemon.unpause(&[]).await;
    assert!(t.daemon.queued(&t.fixer).1, "unpause naming none lets no Stop go");
    let resumed = t.daemon.unpause(std::slice::from_ref(&t.fixer)).await;
    assert!(resumed.contains(&t.fixer), "{resumed:?}");
    assert!(!t.daemon.queued(&t.fixer).1, "no longer held");
    for _ in 0..1200 {
        if said(&t).contains("the user's next words") && said(&t).contains("lead: go on") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await
    }
    assert!(said(&t).contains("the user's next words") && said(&t).contains("lead: go on"), "{}", said(&t));
}

/// The same for a worker the user stopped whose agent is gone (offline): unpausing it starts its agent for what waited.
#[tokio::test]
async fn a_lead_unpausing_its_offline_stopped_worker_starts_it() {
    let t = team("held-unpaused-offline").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    fixing.change(Change::Status { status: Status::Working, turn: None, error: None });
    t.daemon.queue(&t.fixer, "the user's next words", &[]).unwrap();
    t.daemon.interrupt(&t.fixer).await.unwrap();
    idle(&t.daemon, &t.fixer).await;
    t.daemon.stop(&t.fixer).unwrap();
    eventually("the fixer offline", || !t.daemon.session(&t.fixer).unwrap().is_attached()).await;
    assert!(t.daemon.queued(&t.fixer).1, "held for the user");
    assert!(t.daemon.unpause(std::slice::from_ref(&t.fixer)).await.contains(&t.fixer));
    eventually("its agent started again", || t.daemon.session(&t.fixer).unwrap().is_attached()).await;
}

/// `listening`, its control answers a second late while `slow` is set: an agent slow to take its MCP servers.
fn slow_listening(sent: Arc<Mutex<String>>, slow: Arc<std::sync::atomic::AtomicBool>) -> zerod::daemon::Runtime {
    Arc::new(move |_, _, _| {
        let (ours, mut theirs) = tokio::io::duplex(1 << 16);
        let (writer, reader) = tokio::io::duplex(1 << 20);
        let (sent, slow) = (sent.clone(), slow.clone());
        tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            let mut lines = tokio::io::BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                sent.lock().unwrap().push_str(&format!("{line}\n"));
                let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
                if message["type"] == "control_request" {
                    if slow.load(std::sync::atomic::Ordering::SeqCst) {
                        tokio::time::sleep(Duration::from_secs(1)).await
                    }
                    let answer = serde_json::json!({"type": "control_response",
                        "response": {"subtype": "success", "request_id": message["request_id"], "response": {}}});
                    let _ = theirs.write_all(format!("{answer}\n").as_bytes()).await;
                }
            }
            std::mem::forget(theirs);
        });
        Ok(zerod::session::Transport::new(ours, writer))
    })
}

/// A resume whose caller stops waiting (`zero send` gives up at 15 s) still runs to its end, between turns: cut short
/// once its agent was attached, the task sat attached yet offline, and no word since reached it, silently (seen
/// 2026-12-30: Claude Code took 31 s to take its MCP servers).
#[tokio::test]
async fn a_resume_its_caller_gives_up_on_still_ends_between_turns() {
    let slow = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let t = team_on("held-resume-given-up", |sent| slow_listening(sent, slow.clone())).await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    fixing.stop();
    eventually("the fixer offline", || !fixing.is_attached()).await;
    slow.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(tokio::time::timeout(Duration::from_millis(100), t.daemon.resume(&t.fixer)).await.is_err(), "given up on");
    t.daemon.notify_from(&t.fixer, &t.lead, "lead: go on").unwrap();
    eventually("its lead's words reach it", || said(&t).contains("lead: go on")).await;
}

/// A lead naming its parked worker (`zero unpause`) resumes it for words that may go, whatever left them waiting; held
/// by what only the user lifts (signed out, here), the words stay and zerod says why.
#[tokio::test]
async fn a_lead_unpausing_its_parked_worker_resumes_it_for_its_words_or_says_why() {
    let t = team("held-unpause-why").await;
    let fixing = t.daemon.session(&t.fixer).unwrap();
    fixing.stop();
    eventually("the fixer offline", || !fixing.is_attached()).await;
    fixing.change(Change::Failed { failure: Some(zerod::model::Failure::of("Not logged in · Please run /login")) });
    assert!(t.daemon.notify_from(&t.fixer, &t.lead, "lead: go on").unwrap().is_some(), "held: signed out");
    assert!(t.daemon.unpause(std::slice::from_ref(&t.fixer)).await.is_empty(), "nothing a lead lifts");
    let why = t.daemon.waiting_why(&t.fixer).unwrap_or_default();
    assert!(why.contains("signed out"), "{why}");
    fixing.change(Change::Failed { failure: None });
    assert!(t.daemon.unpause(std::slice::from_ref(&t.fixer)).await.contains(&t.fixer), "its words may go now");
    eventually("its lead's words reach it", || said(&t).contains("lead: go on")).await;
}

/// Seen 2027-01-02: the user removed a signed-out login and added it again (a new id); a worker still named the old one
/// and was held "signed out" for good, as only a turn on that removed account could lift it. A task on a sign-in that's
/// gone isn't held for it (its start picks a current account), and an account signed in again lifts its tasks' hold.
#[tokio::test]
async fn a_task_on_a_removed_or_signed_in_again_account_isnt_held_as_signed_out() {
    let t = team("held-removed-signin").await;
    let account = |label: &str| zerod::signins::SignIn {
        id: String::new(),
        cli: Provider::Claude,
        kind: zerod::signins::Kind::Token,
        label: label.into(),
        plan: None,
        variable: None,
        pending: false,
        at_limit: None,
    };
    let (gone, again) =
        (t.daemon.signins.save(account("gone@example.com")).unwrap().id, t.daemon.signins.save(account("again@example.com")).unwrap().id);
    for (worker, signin) in [(&t.fixer, &gone), (&t.verifier, &again)] {
        let session = t.daemon.session(worker).unwrap();
        session.stop();
        eventually("the worker offline", || !session.is_attached()).await;
        session.change(Change::SignedIn { signin: Some(signin.clone()) });
        session.change(Change::Failed { failure: Some(zerod::model::Failure::of("Not logged in · Please run /login")) });
        let held = t.daemon.notify_from(worker, &t.lead, "lead: one").unwrap().unwrap_or_default();
        assert!(held.contains("signed out"), "held while its account is signed out: {held}");
    }
    t.daemon.signins.delete(&gone).unwrap();
    let held = t.daemon.notify_from(&t.fixer, &t.lead, "lead: two").unwrap().unwrap_or_default();
    assert!(!held.contains("signed out"), "not held for a sign-in that's gone: {held}");
    t.daemon.account_signed_in(Provider::Claude, &again);
    let held = t.daemon.notify_from(&t.verifier, &t.lead, "lead: two").unwrap().unwrap_or_default();
    assert!(!held.contains("signed out"), "nor once its account is signed in again: {held}");
}
