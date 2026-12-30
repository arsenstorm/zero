//! zerod replacing itself with a new build without losing anyone's work: each turn under way is paused between steps
//! (a command running is waited for, never cut off), noted to carry on, and carried on by the new zerod.

use std::sync::Arc;
use std::time::Duration;

use crate::common::{eventually, temp_dir};
use zerod::daemon::{Daemon, Runtime};
use zerod::model::*;

/// An agent that stays connected and says nothing: a process behind the session, as a turn under way has.
fn alive() -> Runtime {
    Arc::new(|_, _, _| {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        std::mem::forget(theirs);
        Ok(zerod::session::Transport::new(ours, tokio::io::sink()))
    })
}

fn command(status: ItemStatus) -> Change {
    Change::Item {
        item: Item {
            id: "c1".into(),
            turn: None,
            kind: ItemKind::Command {
                command: "make test".into(),
                cwd: "/".into(),
                output: String::new(),
                exit_code: None,
                duration_ms: None,
                description: String::new(),
            },
            status,
            at: None,
        },
    }
}

#[tokio::test(start_paused = true)]
async fn a_restart_waits_for_a_running_command_then_pauses_the_turn_to_carry_on() {
    let home = temp_dir("restart");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let working =
        daemon.start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    let idle =
        daemon.start(Provider::Claude, "done already", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    // Their processes connect: a session not yet attached is one a restart has nothing to wait for. Waited for, not
    // slept on: a busy CI runner took longer than 100 ms, and the restart went ahead at once.
    for _ in 0..100 {
        if [&working, &idle].iter().all(|id| daemon.session(id).unwrap().is_attached()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let session = daemon.session(&working).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    session.change(command(ItemStatus::Running));
    daemon.session(&idle).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });

    let pausing = tokio::spawn({
        let daemon = daemon.clone();
        async move { daemon.pause_for_restart().await }
    });
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!pausing.is_finished(), "the command is left to finish");
    // The app can say what Zero waits for meanwhile: this turn's command.
    let status = daemon.restart_status();
    assert_eq!(
        (status["restarting"].as_bool(), status["waiting"][0]["session"].as_str(), status["waiting"][0]["command"].as_str()),
        (Some(true), Some(working.as_str()), Some("make test"))
    );

    session.change(command(ItemStatus::Done));
    let paused = tokio::time::timeout(Duration::from_secs(10), pausing).await.unwrap().unwrap(); // its interrupt goes unanswered here: 5 s
    assert_eq!(paused, std::slice::from_ref(&working), "only what was under way");
    assert_eq!(daemon.restart_status()["waiting"], serde_json::json!([]), "nothing left to wait for");
    // Shown as paused meanwhile, as one the user paused is: not as a task with nothing to say.
    assert!(daemon.is_paused_for_update(&working) && !daemon.is_paused_for_update(&idle));
    let words = std::fs::read_to_string(home.join("zerod/sessions").join(&working).join("pending.json")).unwrap();
    assert!(words.contains("carry on"), "kept for the new zerod to give it: {words}");
    assert!(!home.join("zerod/sessions").join(&idle).join("pending.json").exists());
    // Said in the conversation as it happens, so a turn that stops reads as paused for the update, not stopped.
    assert!(
        daemon
            .get(&working)
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(&i.kind, ItemKind::Notice { text, .. } if text == zerod::daemon::PAUSED_FOR_UPDATE))
    );
}

#[tokio::test]
async fn a_task_between_turns_with_a_run_in_the_background_carries_on_too() {
    // Its turn ended with a test run left going in the background, to wake it when done: a restart ends its process
    // and the run with it, so it's paused and carried on like a turn, told to start again what it still needs.
    let home = temp_dir("restart-background");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let waiting =
        daemon.start(Provider::Claude, "verify it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    crate::common::attached(&daemon, &waiting).await;
    let session = daemon.session(&waiting).unwrap();
    session.change(command(ItemStatus::Running));
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    let pausing = tokio::spawn({
        let daemon = daemon.clone();
        async move { daemon.pause_for_restart().await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    session.change(command(ItemStatus::Done)); // finished within the wait: the run isn't cut off when it needn't be
    let paused = tokio::time::timeout(Duration::from_secs(10), pausing).await.unwrap().unwrap();
    assert_eq!(paused, std::slice::from_ref(&waiting));
    let words = std::fs::read_to_string(home.join("zerod/sessions").join(&waiting).join("pending.json")).unwrap();
    assert!(words.contains("background"), "told what a restart stops: {words}");
}

#[tokio::test(start_paused = true)]
async fn a_task_waiting_on_the_user_is_told_its_question_went_with_the_restart() {
    // Its question (the provider's own, open in the chat) doesn't outlive the process: the new one is told so, not
    // that its turn was paused mid-step, which reads as nonsense to an agent that was only waiting.
    let home = temp_dir("restart-waiting");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let waiting =
        daemon.start(Provider::Claude, "plan it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    crate::common::attached(&daemon, &waiting).await;
    daemon.session(&waiting).unwrap().change(Change::Status { status: Status::Waiting, turn: Some("t1".into()), error: None });
    let paused = tokio::time::timeout(Duration::from_secs(10), daemon.pause_for_restart()).await.unwrap();
    assert_eq!(paused, std::slice::from_ref(&waiting));
    let words = std::fs::read_to_string(home.join("zerod/sessions").join(&waiting).join("pending.json")).unwrap();
    assert!(words.contains("waiting on the user") && words.contains("again"), "{words}");
    assert!(!words.contains("paused between steps"), "{words}");
}

#[tokio::test]
async fn a_restart_doesnt_wait_on_a_session_closed_while_its_command_ran() {
    // Closed (archived) mid-command, the session's last item still says a command runs: the pause moves on at once
    // rather than waiting out the whole allowance with everything else already paused.
    let home = temp_dir("restart-closed");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let working =
        daemon.start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    crate::common::attached(&daemon, &working).await;
    let session = daemon.session(&working).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    session.change(command(ItemStatus::Running));
    drop(session);
    let pausing = tokio::spawn({
        let daemon = daemon.clone();
        async move { daemon.pause_for_restart().await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    daemon.archive(&working).await.unwrap();
    let paused =
        tokio::time::timeout(Duration::from_secs(10), pausing).await.expect("the pause moved on once the session was closed").unwrap();
    assert!(paused.is_empty() || paused == [working.clone()]);
}

#[tokio::test(start_paused = true)]
async fn after_a_restart_only_what_it_paused_carries_on() {
    let home = temp_dir("restart-carry");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let paused =
        daemon.start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    let parked = daemon.start(Provider::Claude, "parked", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    crate::common::attached(&daemon, &parked).await;
    daemon.session(&paused).unwrap().change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    daemon.session(&parked).unwrap().change(Change::Status { status: Status::Offline, turn: None, error: None });
    // Words left for a parked task aren't carry_on's: deliver_stranded resumes it for them (held_messages.rs).
    std::fs::write(home.join("zerod/sessions").join(&parked).join("pending.json"), r#"["for when you're back"]"#).unwrap();
    assert_eq!(daemon.pause_for_restart().await, std::slice::from_ref(&paused));
    drop(daemon);

    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    assert_eq!(again.carry_on(), std::slice::from_ref(&paused), "the paused turn, not the parked task with words waiting");
    assert!(again.report_cut_short().is_empty(), "paused to carry on: no turn was cut short");
    assert!(again.carry_on().is_empty(), "once");
}

/// `zero wait` asked again on the new zerod (the CLI's link went with the exec) before the paused turn is carried on:
/// that turn isn't over, so the wait goes on, never a lead told its worker settled mid-task.
#[tokio::test(start_paused = true)]
async fn a_turn_paused_for_a_restart_isnt_settled_for_a_wait_before_it_carries_on() {
    let home = temp_dir("restart-wait");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let paused =
        daemon.start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    crate::common::attached(&daemon, &paused).await;
    daemon.session(&paused).unwrap().change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    assert_eq!(daemon.pause_for_restart().await, std::slice::from_ref(&paused));
    drop(daemon);

    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let waited = again.wait(std::slice::from_ref(&paused), false, Duration::from_secs(60)).await;
    assert!(waited.is_err(), "settled before it carried on: {:?}", waited.map(|c| c[0].attention()));
}

/// The restart's check judges by the processes, not by what the zerod before said (2026-12-24: "5 process(es) handed
/// over" as every agent died): an agent that isn't attached to this zerod by the pid it had, and a run lost on the
/// way, are said; nothing recorded is no check at all.
#[tokio::test]
async fn the_restarts_check_says_what_wasnt_carried_over() {
    let home = temp_dir("restart-check");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    assert!(zerod::carried::check(&daemon, &inbox).is_none(), "nothing recorded");
    let task = daemon
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: home.to_str().map(String::from), ..Default::default() })
        .unwrap();
    crate::common::attached(&daemon, &task).await;
    zerod::carried::record(&daemon, &inbox, "r1", &[]);
    assert_eq!(zerod::carried::last(daemon.home())["state"], "pending");
    // As the zerod before would have left it: this task's agent handed over by a pid that's no process of its.
    let live =
        serde_json::json!({"id": "r1", "agents": [[task, i32::MAX]], "runs": ["gone"], "watches": [], "servers": [], "listeners": []});
    std::fs::write(daemon.home().join("restart-live.json"), live.to_string()).unwrap();
    let checked = zerod::carried::check(&daemon, &inbox).unwrap();
    let lost: Vec<&str> = checked["lost"].as_array().unwrap().iter().filter_map(|l| l.as_str()).collect();
    assert_eq!(lost.len(), 2, "{lost:?}");
    assert!(lost[0].contains("wasn't taken over") && lost[1].contains("gone"), "{lost:?}");
    assert_eq!(zerod::carried::last(daemon.home())["id"], "r1");
    assert!(zerod::carried::check(&daemon, &inbox).is_none(), "checked once");
}

#[tokio::test]
async fn an_offline_session_whose_status_still_says_working_isnt_paused() {
    let home = temp_dir("restart-stale");
    // Its process gone at once, as one that ended is.
    let gone: Runtime = Arc::new(|_, _, _| Ok(zerod::session::Transport::new(tokio::io::empty(), tokio::io::sink())));
    let daemon = Daemon::open(&home.join("zerod"), gone).unwrap();
    let id = daemon
        .start(Provider::Claude, "old", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    let session = daemon.session(&id).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    assert!(daemon.pause_for_restart().await.is_empty(), "no process, no turn to pause");
}

#[tokio::test]
async fn a_turn_carried_on_after_a_restart_says_so_in_place_of_interrupted() {
    // The pause interrupts the turn, which the adapter notes as "Interrupted"; the new zerod, carrying it on, makes
    // that line say what happened. A stop the user pressed stays "Interrupted".
    let home = temp_dir("restart-notice");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let id = daemon
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    crate::common::attached(&daemon, &id).await;
    let session = daemon.session(&id).unwrap();
    session.change(Change::Item {
        item: Item {
            at: None,
            id: "stop".into(),
            turn: None,
            kind: ItemKind::Notice { text: "Interrupted".into(), error: false },
            status: ItemStatus::Done,
        },
    });
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    std::fs::write(home.join("zerod/paused.json"), serde_json::to_vec(std::slice::from_ref(&id)).unwrap()).unwrap();
    drop(session);
    drop(daemon);
    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    assert_eq!(again.carry_on(), std::slice::from_ref(&id));
    let notices: Vec<String> = again
        .get(&id)
        .unwrap()
        .items
        .iter()
        .filter_map(|i| match &i.kind {
            ItemKind::Notice { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(notices, [zerod::daemon::CARRIED]);
    // No "Interrupted" noted (the old zerod went before the interrupt's result): the line is added on its own.
    let other = again
        .start(Provider::Claude, "more", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    crate::common::attached(&again, &other).await;
    again.session(&other).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    std::fs::write(home.join("zerod/paused.json"), serde_json::to_vec(std::slice::from_ref(&other)).unwrap()).unwrap();
    drop(again);
    let third = Daemon::open(&home.join("zerod"), alive()).unwrap();
    assert_eq!(third.carry_on(), std::slice::from_ref(&other));
    assert!(
        third.get(&other).unwrap().items.iter().any(|i| matches!(&i.kind, ItemKind::Notice { text, .. } if text == zerod::daemon::CARRIED))
    );
}

#[tokio::test(start_paused = true)]
async fn a_worker_paused_for_a_restart_isnt_reported_to_its_lead_as_stopped() {
    let home = temp_dir("restart-report");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let lead = daemon.start(Provider::Claude, "lead it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    let worker = daemon.spawn(&lead, Provider::Claude, "work", zerod::daemon::Options::default()).unwrap();
    crate::common::attached(&daemon, &worker).await;
    daemon.session(&lead).unwrap().change(Change::Status { status: Status::Working, turn: Some("l1".into()), error: None });
    let session = daemon.session(&worker).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    tokio::time::sleep(Duration::from_millis(50)).await;
    let pausing = tokio::spawn({
        let daemon = daemon.clone();
        async move { daemon.pause_for_restart().await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    // The pause ends the worker's turn: interrupted, its process gone.
    session.change(Change::Status { status: Status::Offline, turn: None, error: None });
    let _ = tokio::time::timeout(Duration::from_secs(10), pausing).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let waiting = std::fs::read_to_string(home.join("zerod/sessions").join(&lead).join("pending.json")).unwrap_or_default();
    assert!(!waiting.contains("Worker"), "a turn paused to carry on isn't a worker stopping: {waiting}");
    drop(daemon);
    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    again.carry_on();
    assert!(again.report_cut_short().is_empty(), "nor at the start after: {waiting}");
}

#[tokio::test(start_paused = true)]
async fn a_turn_paused_for_an_update_says_so_once_however_its_agent_notes_the_stop() {
    let home = temp_dir("restart-once");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let id = daemon
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    crate::common::attached(&daemon, &id).await;
    let session = daemon.session(&id).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    // Two restarts at once (the second asked for before the first had carried it on): told to carry on once.
    let pausing = tokio::spawn({
        let daemon = daemon.clone();
        async move { daemon.pause_for_restart().await }
    });
    let again = tokio::spawn({
        let daemon = daemon.clone();
        async move { daemon.pause_for_restart().await }
    });
    // The agent notes its stop as it always does, a moment after the pause began.
    tokio::time::sleep(Duration::from_millis(300)).await;
    session.change(Change::Item {
        item: Item {
            at: None,
            id: "stop".into(),
            turn: None,
            kind: ItemKind::Notice { text: "Interrupted".into(), error: false },
            status: ItemStatus::Done,
        },
    });
    tokio::time::timeout(Duration::from_secs(15), pausing).await.unwrap().unwrap();
    tokio::time::timeout(Duration::from_secs(15), again).await.unwrap().unwrap();
    let notices: Vec<String> = daemon
        .get(&id)
        .unwrap()
        .items
        .iter()
        .filter_map(|i| match &i.kind {
            ItemKind::Notice { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(notices, [zerod::daemon::PAUSED_FOR_UPDATE], "one line, saying why it stopped");
    let words = std::fs::read_to_string(home.join("zerod/sessions").join(&id).join("pending.json")).unwrap();
    assert_eq!(words.matches("carry on").count(), 1, "{words}");
}

#[test]
fn zeros_carry_on_is_never_shown_as_a_message_of_the_users() {
    let carry = zerod::daemon::CARRY_ON;
    assert_eq!(zerod::core::without_carry_on(&format!("{carry}\n\n{carry}")), None, "twice over is still only Zero's");
    assert_eq!(
        zerod::core::without_carry_on(&format!("{carry}\n\nWorker done.")).as_deref(),
        Some("Worker done."),
        "what came with it stays"
    );
    assert_eq!(zerod::core::without_carry_on("Hello").as_deref(), Some("Hello"));
    // The note under the user's words listing the task's open asks: the agent's, not shown as theirs.
    let withdrew =
        format!("let's talk\n\n{} k3x9qa (\"Which first?\"). Withdraw what the user's words answered.", zerod::daemon::OPEN_ASKS_MARK);
    assert_eq!(zerod::core::without_carry_on(&withdrew).as_deref(), Some("let's talk"));
}

/// A real agent process: answers each line it reads with "echo N"; after the first, a line written in two halves a
/// second apart, so a restart can fall in the middle of it.
fn echoing(home: &std::path::Path, started: Arc<std::sync::atomic::AtomicUsize>) -> Runtime {
    let script = home.join("agent.sh");
    std::fs::write(&script, r#"n=0
while IFS= read -r line; do
  n=$((n+1))
  printf '{"type":"assistant","message":{"id":"m%s","content":[{"type":"text","text":"echo %s"}]}}\n' $n $n
  if [ $n = 1 ]; then printf '{"type":"assistant","message":{"id":"half","content":[{"type":"text","te'; sleep 1; printf 'xt":"split"}]}}\n'; fi
done
"#).unwrap();
    Arc::new(move |conversation: &Conversation, _: &std::path::Path, _: &[String]| {
        started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        zerod::process::spawn(
            &["/bin/sh".into(), script.to_str().unwrap().into()],
            std::path::Path::new(&conversation.cwd),
            &conversation.id,
            None,
        )
    })
}

async fn says(daemon: &Daemon, id: &str, words: &str) {
    for _ in 0..500 {
        if daemon.get(id).is_some_and(|c| c.items.iter().any(|i| matches!(&i.kind, ItemKind::Agent { text, .. } if text == words))) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never said {words}: {:?}", daemon.get(id).map(|c| c.items));
}

#[tokio::test]
async fn a_restart_hands_the_agents_running_process_to_the_new_zerod_mid_turn() {
    // The new build takes over the very process: its turn, its background commands and its subagents carry on, and
    // nothing it said across the restart (half a line included) is lost.
    let home = temp_dir("restart-handoff");
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let old = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    let id = old
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    says(&old, &id, "echo 1").await;
    assert_eq!(old.hand_off().await, vec![id.clone()]);
    assert!(home.join("zerod/handoff.json").exists(), "kept for the new zerod");

    let new = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    assert_eq!(new.take_over(), vec![id.clone()]);
    assert!(new.report_cut_short().is_empty(), "taken over: no turn was cut short");
    assert!(!home.join("zerod/handoff.json").exists(), "taken once");
    assert_eq!(new.get(&id).unwrap().status, Status::Working, "mid-turn, as it was");
    says(&new, &id, "split").await;
    new.session(&id).unwrap().send(zerod::session::Message::text("again"), zerod::session::ModelChoice::default()).await.unwrap();
    says(&new, &id, "echo 2").await;
    assert_eq!(started.load(std::sync::atomic::Ordering::SeqCst), 1, "never started again");
}

/// Handed over, a task looks offline to the zerod going (its pipes are the next one's): words for it then (a watch's
/// end, a worker's report) never resume it with a second agent beside the one handed over (seen on a Mac, 2026-12-24).
#[tokio::test]
async fn a_task_handed_over_is_never_resumed_by_the_zerod_going() {
    let home = temp_dir("restart-no-resume");
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let old = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    let id = old
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    says(&old, &id, "echo 1").await;
    assert_eq!(old.hand_off().await, vec![id.clone()]);
    assert!(old.resume(&id).await.is_err(), "refused while the restart is under way");
    assert_eq!(started.load(std::sync::atomic::Ordering::SeqCst), 1, "no second agent");
}

/// The agents to hand over are handed last: while the restart waits on another task (its first turn, a command), what
/// they say is still read. Handed first, an agent went unread for up to 2 minutes, and one that filled its pipe stopped.
#[tokio::test]
async fn agents_to_hand_over_are_read_while_the_restart_waits_on_another_task() {
    let home = temp_dir("restart-read-meanwhile");
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let daemon = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    let options = || zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() };
    let talking = daemon.start(Provider::Claude, "build it", options()).unwrap();
    says(&daemon, &talking, "echo 1").await;
    // Another task whose first turn hasn't begun: the restart waits for it.
    let held = zerod::snapshots::hold(&home);
    let starting = daemon.start(Provider::Claude, "and this", options()).unwrap();
    let readying = tokio::spawn({
        let daemon = daemon.clone();
        async move { daemon.ready_for_restart(false).await }
    });
    // The second half of the line the first agent was writing, a second later: read while the restart waits.
    says(&daemon, &talking, "split").await;
    assert!(!readying.is_finished(), "it waits for the other task's first turn");
    drop(held);
    let (handed, paused) = tokio::time::timeout(Duration::from_secs(30), readying).await.unwrap().unwrap();
    assert!(handed.contains(&talking), "handed over: {handed:?}");
    assert!(handed.contains(&starting) || paused.contains(&starting), "begun meanwhile, then handed or paused");
    assert!(!paused.contains(&talking), "handed, not paused");
}

/// A task taken over has its own variables again (process::SESSION_ENV: its account, as its CLI was started with), for
/// what zerod starts for it after: computed again by the new zerod, never kept in a file (a token can be one).
#[tokio::test]
async fn a_task_taken_over_has_its_own_variables_again() {
    let home = temp_dir("restart-env");
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let old = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    old.signins.set_secrets(crate::signins::secrets());
    let account = old.signins.save(crate::signins::signin(Provider::Claude, zerod::signins::Kind::Token, "a@example.com")).unwrap();
    let options =
        zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), signin: Some(account.id.clone()), ..Default::default() };
    let id = old.start(Provider::Claude, "build it", options).unwrap();
    says(&old, &id, "echo 1").await;
    assert_eq!(old.hand_off().await, vec![id.clone()]);
    // The exec: nothing the zerod before kept in memory is there.
    zerod::process::SESSION_ENV.lock().unwrap().remove(&id);

    let new = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    new.signins.set_secrets(crate::signins::secrets());
    assert_eq!(new.take_over(), vec![id.clone()]);
    assert_eq!(new.get(&id).unwrap().signin, Some(account.id.clone()), "kept with it, not only in memory");
    let token =
        zerod::process::environment(std::iter::empty(), &id).into_iter().find(|(k, _)| k == "CLAUDE_CODE_OAUTH_TOKEN").map(|(_, v)| v);
    assert_eq!(token, Some(format!("secret-for-{}", account.id)), "its account, as before the restart");
    assert!(!crate::common::all_text(&home).contains("secret-for-"), "never in a file");
}

/// A task whose variables can't be computed again (its sign-in gone from the Keychain meanwhile) runs on, and says
/// why what zerod starts for it runs without its account: never silently.
#[tokio::test]
async fn a_task_taken_over_without_its_own_variables_says_so() {
    let home = temp_dir("restart-env-gone");
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let old = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    old.signins.set_secrets(crate::signins::secrets());
    let account = old.signins.save(crate::signins::signin(Provider::Claude, zerod::signins::Kind::Token, "a@example.com")).unwrap();
    let options =
        zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), signin: Some(account.id.clone()), ..Default::default() };
    let id = old.start(Provider::Claude, "build it", options).unwrap();
    says(&old, &id, "echo 1").await;
    assert_eq!(old.hand_off().await, vec![id.clone()]);
    zerod::process::SESSION_ENV.lock().unwrap().remove(&id);

    let new = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    new.signins.set_secrets(Arc::new(|_: &str, _: &str| None));
    assert_eq!(new.take_over(), vec![id.clone()], "taken over all the same");
    let conversation = new.get(&id).unwrap();
    assert_eq!(conversation.status, Status::Working, "its turn goes on");
    assert!(
        conversation.items.iter().any(|i| matches!(&i.kind, ItemKind::Notice { text, .. } if text.contains("without its account"))),
        "said: {:?}",
        conversation.items
    );
}

/// A task started on an account (not its CLI's default), as before its sign-in was kept with it: meta.json without it.
/// An agent that says its first words, then becomes a zerod reading on (`zerod mcp`), whose environment the kernel gives
/// to another process, as a real CLI's: macOS keeps the environment of one of Apple's own programs (`/bin/sh`) from
/// every other, and recovery read nothing there.
fn readable(home: &std::path::Path) -> Runtime {
    let script = home.join("readable.sh");
    let first = r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"echo 1"}]}}"#;
    let (zerod, mcp, socket) = (env!("CARGO_BIN_EXE_zerod"), home.join("mcp"), home.join("none.sock"));
    let run =
        format!("read -r line\nprintf '%s\\n' '{first}'\nexec '{zerod}' mcp --home '{}' --socket '{}'\n", mcp.display(), socket.display());
    std::fs::write(&script, run).unwrap();
    Arc::new(move |conversation: &Conversation, _: &std::path::Path, _: &[String]| {
        zerod::process::spawn(
            &["/bin/sh".into(), script.to_str().unwrap().into()],
            std::path::Path::new(&conversation.cwd),
            &conversation.id,
            None,
        )
    })
}

/// A task on an account (not the first, which a fallback would give), whose meta.json says nothing of it, as before Zero
/// kept it there; beside it a task on the other account, whose CLI read by mistake would give the wrong one, not none.
async fn on_an_account_from_before(home: &std::path::Path) -> (Arc<Daemon>, String, String) {
    let daemon = Daemon::open(&home.join("zerod"), readable(home)).unwrap();
    daemon.signins.set_secrets(crate::signins::secrets());
    let other = daemon.signins.save(crate::signins::signin(Provider::Claude, zerod::signins::Kind::Token, "a@example.com")).unwrap();
    let account = daemon.signins.save(crate::signins::signin(Provider::Claude, zerod::signins::Kind::Token, "b@example.com")).unwrap();
    let on = |signin: &str| zerod::daemon::Options {
        cwd: Some(home.to_str().unwrap().into()),
        signin: Some(signin.into()),
        ..Default::default()
    };
    let beside = daemon.start(Provider::Claude, "and this", on(&other.id)).unwrap();
    says(&daemon, &beside, "echo 1").await;
    let id = daemon.start(Provider::Claude, "build it", on(&account.id)).unwrap();
    says(&daemon, &id, "echo 1").await;
    let file = home.join("zerod/sessions").join(&id).join("meta.json");
    let mut meta: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    meta.as_object_mut().unwrap().retain(|key, _| key != "signin" && key != "signin_kept");
    std::fs::write(&file, meta.to_string()).unwrap();
    (daemon, id, account.id)
}

fn token_of(id: &str) -> Option<String> {
    zerod::process::environment(std::iter::empty(), id).into_iter().find(|(k, _)| k == "CLAUDE_CODE_OAUTH_TOKEN").map(|(_, v)| v)
}

fn kept_signin(home: &std::path::Path, id: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(home.join("zerod/sessions").join(id).join("meta.json")).unwrap()).unwrap()
}

/// A task from before, handed over: its account is read once from its CLI's environment, and kept with it from then on.
#[tokio::test]
async fn a_task_from_before_handed_over_gets_its_account_back_from_its_cli() {
    let home = temp_dir("restart-recover-handed");
    let (old, id, account) = on_an_account_from_before(&home).await;
    assert!(old.hand_off().await.contains(&id));
    zerod::process::SESSION_ENV.lock().unwrap().remove(&id);

    let new = Daemon::open(&home.join("zerod"), echoing(&home, Arc::default())).unwrap();
    new.signins.set_secrets(crate::signins::secrets());
    assert_eq!(new.get(&id).unwrap().signin, None, "nothing kept said which");
    assert!(new.take_over().contains(&id));
    assert_eq!(new.get(&id).unwrap().signin, Some(account.clone()), "the one its CLI runs as");
    assert_eq!(token_of(&id), Some(format!("secret-for-{account}")));
    assert_eq!(kept_signin(&home, &id)["signin"], serde_json::json!(account), "kept from now on");
}

/// A task from before whose CLI a zerod that went down left running: read before that CLI is ended.
#[tokio::test]
async fn a_task_from_before_left_running_gets_its_account_back_before_its_cli_ends() {
    let home = temp_dir("restart-recover-left");
    let (old, id, account) = on_an_account_from_before(&home).await;
    std::mem::forget(old);

    let new = Daemon::open(&home.join("zerod"), echoing(&home, Arc::default())).unwrap();
    new.signins.set_secrets(crate::signins::secrets());
    assert!(new.take_over().is_empty(), "nothing was handed over");
    assert_eq!(new.get(&id).unwrap().signin, Some(account.clone()), "resumed, it runs as it again");
    assert_eq!(kept_signin(&home, &id)["signin"], serde_json::json!(account));
}

/// A task from before whose CLI is gone: nothing says which account it ran as. It stays on the default, and says so,
/// once.
#[tokio::test]
async fn a_task_from_before_whose_cli_is_gone_says_it_runs_on_the_default() {
    let home = temp_dir("restart-recover-gone");
    let (old, id, _) = on_an_account_from_before(&home).await;
    let file = home.join("zerod/sessions").join(&id).join("agent.json");
    let kept = std::fs::read(&file).unwrap();
    let pid = serde_json::from_slice::<serde_json::Value>(&kept).unwrap()["pid"].as_i64().unwrap() as i32;
    std::mem::forget(old);
    // Safety: a signal to the agent's own group, which this test started.
    unsafe { libc::kill(-pid, libc::SIGKILL) };
    // Gone, or a zombie: either is no CLI to read (Session::end_left's `there`). Its record as a zerod that went down
    // left it: the one forgotten here still saw its end.
    tokio::time::sleep(Duration::from_millis(300)).await;
    std::fs::write(&file, kept).unwrap();

    let unknown = |daemon: &Daemon| {
        daemon
            .get(&id)
            .unwrap()
            .items
            .iter()
            .filter(|i| matches!(&i.kind, ItemKind::Notice { text, .. } if text.contains("default account")))
            .count()
    };
    let new = Daemon::open(&home.join("zerod"), echoing(&home, Arc::default())).unwrap();
    new.take_over();
    assert_eq!(new.get(&id).unwrap().signin, None);
    assert_eq!(unknown(&new), 1, "said");
    drop(new);
    let again = Daemon::open(&home.join("zerod"), echoing(&home, Arc::default())).unwrap();
    again.take_over();
    assert_eq!(unknown(&again), 1, "once");
}

/// A real agent process that answers Claude Code's control requests (a resume asks one), and each message with "ok".
fn answering(home: &std::path::Path) -> Runtime {
    let script = home.join("answering.py");
    std::fs::write(
        &script,
        r#"import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if message.get("type") == "control_request":
        answer = {"type": "control_response", "response": {"subtype": "success", "request_id": message["request_id"], "response": {}}}
    else:
        answer = {"type": "assistant", "message": {"id": "ok", "content": [{"type": "text", "text": "ok"}]}}
    print(json.dumps(answer), flush=True)
"#,
    )
    .unwrap();
    Arc::new(move |conversation: &Conversation, _: &std::path::Path, _: &[String]| {
        zerod::process::spawn(
            &["python3".into(), script.to_str().unwrap().into()],
            std::path::Path::new(&conversation.cwd),
            &conversation.id,
            None,
        )
    })
}

/// A task from before resumed with no CLI left to read (stopped, offline): it runs on the default, and says so once.
#[tokio::test]
async fn a_task_from_before_resumed_offline_says_it_runs_on_the_default_once() {
    let home = temp_dir("restart-recover-offline");
    let (old, id, _) = on_an_account_from_before(&home).await;
    old.session(&id).unwrap().stop();
    drop(old);
    // Offline long since: no record of a CLI left.
    let _ = std::fs::remove_file(home.join("zerod/sessions").join(&id).join("agent.json"));
    let on_default = |daemon: &Daemon| {
        daemon
            .get(&id)
            .unwrap()
            .items
            .iter()
            .filter(|i| matches!(&i.kind, ItemKind::Notice { text, .. } if text.contains("default account")))
            .count()
    };
    let new = Daemon::open(&home.join("zerod"), answering(&home)).unwrap();
    new.signins.set_secrets(crate::signins::secrets());
    new.take_over();
    assert_eq!(on_default(&new), 0, "nothing said before it runs again");
    let again = |text: &'static str| new.send(&id, zerod::session::Message::text(text), zerod::session::ModelChoice::default());
    again("go on").await.unwrap();
    assert_eq!(on_default(&new), 1, "said as it resumes");
    new.session(&id).unwrap().stop();
    again("and again").await.unwrap();
    assert_eq!(on_default(&new), 1, "once");
}

#[tokio::test]
async fn a_handoff_from_another_zerod_process_isnt_taken_over_by_its_descriptors() {
    // The app starts a zerod when the socket is quiet, as it is mid-restart: that one can win the lock and find the
    // handoff the restarting one wrote. Its descriptor numbers mean nothing in another process (or another pipe
    // entirely): the agent is stopped and resumed to carry on instead.
    let home = temp_dir("restart-handoff-foreign");
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let old = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    let id = old
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    says(&old, &id, "echo 1").await;
    assert_eq!(old.hand_off().await, vec![id.clone()]);
    let file = home.join("zerod/handoff.json");
    let mut handed: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(handed[0]["zerod"], std::process::id(), "says which zerod handed it");
    handed[0]["zerod"] = 1.into();
    std::fs::write(&file, handed.to_string()).unwrap();

    let new = Daemon::open(&home.join("zerod"), echoing(&home, started.clone())).unwrap();
    assert!(new.take_over().is_empty(), "not taken over");
    for _ in 0..500 {
        if started.load(std::sync::atomic::Ordering::SeqCst) == 2 {
            // The agent never echoed "build it" before it was stopped: the model never had it (lifecycle.rs).
            let first = new.get(&id).unwrap().items.into_iter().find(|i| matches!(i.kind, ItemKind::User { .. })).unwrap();
            assert!(matches!(first.kind, ItemKind::User { delivery: Some(Delivery { lost: Some(_), .. }), .. }), "{first:?}");
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never resumed to carry on");
}

#[tokio::test]
async fn stop_on_a_task_that_reads_busy_with_nothing_running_puts_it_back_to_idle() {
    // A task left reading as working with no turn behind it (a provider that went quiet): Stop doesn't refuse with
    // "nothing is running", it sets the task right.
    let home = temp_dir("stop-nothing");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let id = daemon
        .start(Provider::Claude, "hi", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    crate::common::attached(&daemon, &id).await;
    daemon.session(&id).unwrap().change(Change::Status { status: Status::Working, turn: None, error: None });
    tokio::time::timeout(Duration::from_secs(5), daemon.interrupt(&id)).await.unwrap().expect("not refused");
    assert_eq!(daemon.get(&id).unwrap().status, Status::Idle);
}

/// A task started just before a restart, its folder still being kept (its first turn not begun): the restart waits for
/// the turn to begin, then pauses it like any working turn, and the new zerod carries it on.
#[tokio::test(start_paused = true)]
async fn a_task_started_just_before_a_restart_is_carried_on_by_the_new_zerod() {
    let home = temp_dir("restart-first-turn");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let held = zerod::snapshots::hold(&home);
    let id = daemon
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    let pausing = tokio::spawn({
        let daemon = daemon.clone();
        async move { daemon.pause_for_restart().await }
    });
    for _ in 0..20 {
        tokio::task::yield_now().await
    }
    assert!(!pausing.is_finished(), "it waits for the first turn");
    drop(held);
    assert_eq!(pausing.await.unwrap(), std::slice::from_ref(&id), "paused as a working turn");
    let words = std::fs::read_to_string(home.join("zerod/sessions").join(&id).join("pending.json")).unwrap();
    assert!(words.contains(&serde_json::to_string(zerod::daemon::CARRY_ON).unwrap()[1..40]), "told to carry on: {words}");
    drop(daemon);

    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    assert_eq!(again.carry_on(), std::slice::from_ref(&id), "the new zerod carries it on");
}

/// Once a restart is under way, a new task is refused, not started where the restart has already looked.
#[tokio::test]
async fn a_task_started_once_a_restart_is_under_way_is_refused() {
    let home = temp_dir("restart-refuses");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    daemon.hand_off().await;
    let refused = daemon
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap_err();
    assert!(refused.contains("restarting"), "{refused}");
    assert!(daemon.list().is_empty(), "nothing of it kept");
}

/// A task stopped while its folder is still being kept (its first turn not begun): stopped as its turn begins, as one
/// stopped just after its start is, so its conversation exists to resume. It isn't left running.
#[tokio::test(start_paused = true)]
async fn a_task_stopped_before_its_first_turn_begins_stays_stopped() {
    let home = temp_dir("stop-first-turn");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let held = zerod::snapshots::hold(&home);
    let id = daemon
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    daemon.stop(&id).unwrap();
    drop(held);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let session = daemon.session(&id).unwrap();
    assert!(!session.is_attached(), "stopped, not left running");
    assert!(
        session.snapshot().items.iter().any(|i| matches!(&i.kind, ItemKind::User { text, .. } if text == "build it")),
        "its prompt went"
    );
}

/// Its CLI's side, for a task stalled as it starts: the lines zerod writes, and a way to answer.
type CliSide =
    (tokio::io::Lines<tokio::io::BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>, tokio::io::WriteHalf<tokio::io::DuplexStream>);

/// A Claude task with an MCP server, started and stalled where its CLI is given it (claude.rs give_mcp): its id, its
/// CLI's side, the `mcp_set_servers` it was sent, and how many processes were started.
async fn stalled_on_mcp(
    daemon_home: &std::path::Path, cwd: &std::path::Path,
) -> (Arc<Daemon>, String, CliSide, serde_json::Value, Arc<std::sync::atomic::AtomicUsize>) {
    use tokio::io::AsyncBufReadExt;
    let cli = Arc::new(std::sync::Mutex::new(None));
    let starts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (kept, counted) = (cli.clone(), starts.clone());
    let runtime: Runtime = Arc::new(move |_, _, _| {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let (read, write) = tokio::io::split(ours);
        *kept.lock().unwrap() = Some(theirs);
        Ok(zerod::session::Transport::new(read, write))
    });
    let daemon = Daemon::open(daemon_home, runtime).unwrap();
    let server = zerod::mcp_servers::McpServer {
        id: String::new(),
        name: "Tool".into(),
        command: Some("tool-mcp".into()),
        args: vec![],
        url: None,
        env: vec![],
        headers: vec![],
        workspaces: vec![],
        enabled: true,
        lazy: false,
    };
    daemon.mcp_servers.save(server).unwrap();
    let id = daemon
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(cwd.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    let mut theirs = None;
    for _ in 0..500 {
        theirs = cli.lock().unwrap().take();
        if theirs.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (read, write) = tokio::io::split(theirs.expect("its CLI started"));
    let mut lines = tokio::io::BufReader::new(read).lines();
    let set: serde_json::Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(set["request"]["subtype"], "mcp_set_servers");
    (daemon, id, (lines, write), set, starts)
}

fn answered(set: &serde_json::Value) -> String {
    let answer = serde_json::json!({"type": "control_response", "response": {"subtype": "success", "request_id": set["request_id"], "response": {}}});
    format!("{answer}\n")
}

/// The same, stopped while its Claude Code is being given its MCP servers (claude.rs give_mcp): its prompt still goes
/// once they're given, and then it's stopped.
#[tokio::test(start_paused = true)]
async fn a_task_stopped_while_claude_is_given_its_mcp_servers_still_begins_then_stays_stopped() {
    use tokio::io::AsyncWriteExt;
    let home = temp_dir("stop-mcp-first-turn");
    let (daemon, id, (mut lines, mut write), set, _) = stalled_on_mcp(&home.join("zerod"), &home).await;
    daemon.stop(&id).unwrap();
    write.write_all(answered(&set).as_bytes()).await.unwrap();
    let user = tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await;
    let user: serde_json::Value = serde_json::from_str(&user.expect("its prompt went").unwrap().unwrap()).unwrap();
    assert_eq!(user["type"], "user", "its prompt went");
    tokio::time::sleep(Duration::from_secs(1)).await;
    let session = daemon.session(&id).unwrap();
    assert!(!session.is_attached(), "stopped, not left running");
}

/// A message sent before the first turn has begun (its folder being kept, its CLI given its MCP servers) waits for it:
/// it goes after the prompt, to the same process, never one started beside it.
#[tokio::test]
async fn a_message_sent_before_the_first_turn_begins_goes_after_the_prompt_to_the_same_process() {
    use tokio::io::AsyncWriteExt;
    let home = temp_dir("send-before-first-turn");
    let (daemon, id, (mut lines, mut write), set, starts) = stalled_on_mcp(&home.join("zerod"), &home).await;
    let sending = {
        let (daemon, id) = (daemon.clone(), id.clone());
        tokio::spawn(async move {
            let message = zerod::session::Message { text: "and this", ..Default::default() };
            daemon.send(&id, message, Default::default()).await
        })
    };
    let early = tokio::time::timeout(Duration::from_millis(300), lines.next_line()).await;
    assert!(early.is_err(), "nothing before the servers are given: {early:?}");
    write.write_all(answered(&set).as_bytes()).await.unwrap();
    let mut said = vec![];
    for _ in 0..2 {
        let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await.expect("both messages went");
        let line: serde_json::Value = serde_json::from_str(&line.unwrap().unwrap()).unwrap();
        said.push(line["message"]["content"].as_str().unwrap_or_default().to_string());
    }
    assert_eq!(said, ["build it", "and this"]);
    sending.await.unwrap().unwrap();
    assert_eq!(starts.load(std::sync::atomic::Ordering::SeqCst), 1, "one process");
}

/// One whose first turn is slower to begin than a message waits (a server slow to answer, a sign-in rate-limited):
/// the message is queued, never refused, and given after the first turn, to the one process.
#[tokio::test(start_paused = true)]
async fn a_message_sent_while_the_first_turn_is_slow_to_begin_is_queued_and_given_after_it() {
    use tokio::io::AsyncWriteExt;
    let home = temp_dir("send-slow-first-turn");
    let (daemon, id, (mut lines, mut write), set, starts) = stalled_on_mcp(&home.join("zerod"), &home).await;
    let message = zerod::session::Message { text: "and this", ..Default::default() };
    daemon.send(&id, message, Default::default()).await.expect("queued, not refused");
    assert_eq!(daemon.queued(&id).0.len(), 1, "waiting in the queue");
    tokio::time::sleep(Duration::from_secs(10)).await;
    write.write_all(answered(&set).as_bytes()).await.unwrap();
    let line = |text: Option<String>| -> serde_json::Value { serde_json::from_str(&text.unwrap()).unwrap() };
    let prompt = line(tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await.expect("its prompt went").unwrap());
    assert_eq!(prompt["message"]["content"], "build it");
    let early = tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await;
    assert!(early.is_err(), "not during the first turn: {early:?}");
    let ended = serde_json::json!({"type": "result", "subtype": "success", "is_error": false, "result": "done", "session_id": "s"});
    write.write_all(format!("{ended}\n").as_bytes()).await.unwrap();
    let next = line(tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await.expect("the queue drained").unwrap());
    assert_eq!(next["type"], "user");
    assert!(next["message"]["content"].as_str().unwrap_or_default().contains("and this"), "{next}");
    assert_eq!(starts.load(std::sync::atomic::Ordering::SeqCst), 1, "one process");
}

/// A real agent that outlives its input closing and a polite stop, with a command it started still running under
/// it in a process group of its own (job control, as a CLI runs its commands): it says "echo 1", and keeps its pid
/// and its command's in `home`/pids.
fn stubborn(home: &std::path::Path) -> Runtime {
    let script = home.join("stubborn.sh");
    std::fs::write(
        &script,
        r#"trap '' TERM HUP
set -m
sleep 300 &
echo "$$ $!" > "$1/pids"
printf '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"echo 1"}]}}\n'
while :; do sleep 1; done
"#,
    )
    .unwrap();
    let home = home.to_path_buf();
    Arc::new(move |conversation: &Conversation, _: &std::path::Path, _: &[String]| {
        zerod::process::spawn(
            &["/bin/sh".into(), script.to_str().unwrap().into(), home.to_str().unwrap().into()],
            std::path::Path::new(&conversation.cwd),
            &conversation.id,
            None,
        )
    })
}

/// The stubborn agent's pid and its command's.
fn pids(home: &std::path::Path) -> (i32, i32) {
    let kept = std::fs::read_to_string(home.join("pids")).unwrap();
    let mut pids = kept.split_whitespace().map(|p| p.parse().unwrap());
    (pids.next().unwrap(), pids.next().unwrap())
}

/// Whether the process is gone, within five seconds. The agent's command, not the agent: it is no child of this
/// test's, so nothing here has to reap it first.
async fn gone(pid: i32) -> bool {
    for _ in 0..500 {
        // Safety: signal 0 only asks whether the process is there.
        if unsafe { libc::kill(pid, 0) } != 0 {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

async fn started_stubborn(home: &std::path::Path) -> (Arc<Daemon>, String) {
    let daemon = Daemon::open(&home.join("zerod"), stubborn(home)).unwrap();
    let id = daemon
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    says(&daemon, &id, "echo 1").await;
    (daemon, id)
}

#[tokio::test]
async fn a_stopped_daemon_leaves_no_agent_process() {
    // zerod told to end (launchd's bootout, a SIGTERM): its agents end with it, and what they started. An agent
    // whose input closed went on with its turn before, writing in its folder with no zerod to see it.
    let home = temp_dir("stop-agents");
    let (daemon, id) = started_stubborn(&home).await;
    let (_, command) = pids(&home);
    // Another task on its account, its turn ended: the stop wakes nothing for it and starts no agent again.
    let other = daemon
        .start(Provider::Claude, "wait", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    says(&daemon, &other, "echo 1").await;
    daemon.notify(&other, "A schedule came due").unwrap();
    daemon.stop_agents();
    for id in [&id, &other] {
        assert!(!home.join("zerod/sessions").join(id).join("agent.json").exists(), "its record goes with it, at once");
    }
    assert!(gone(command).await, "the agent's command, in a group of its own, ended with the daemon");
    // Its output ends once its processes have gone, and zerod hears it offline then: on a busy machine, well after.
    // Hearing it is where a wake would start an agent again; any such start shows within the moment after.
    for id in [&id, &other] {
        eventually(&format!("{id} heard offline"), || daemon.heard_as(id) == Some(Attention::Offline)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    for id in [&id, &other] {
        assert!(!daemon.session(id).unwrap().is_attached(), "none started again");
    }
}

/// An agent that starts its command again each time it ends, in a group of its own (`set -m`), as a CLI may: each
/// command writes its pid down (sleeps) as it starts, so one started as the agent ends is counted too.
fn looping(home: &std::path::Path) -> Runtime {
    let script = home.join("looping.sh");
    std::fs::write(
        &script,
        r#"trap '' TERM HUP
set -m
printf '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"echo 1"}]}}\n'
while :; do sh -c 'echo $$ >> "$1/sleeps"; exec sleep 300' sh "$1" & wait $!; done
"#,
    )
    .unwrap();
    let home = home.to_path_buf();
    Arc::new(move |conversation: &Conversation, _: &std::path::Path, _: &[String]| {
        zerod::process::spawn(
            &["/bin/sh".into(), script.to_str().unwrap().into(), home.to_str().unwrap().into()],
            std::path::Path::new(&conversation.cwd),
            &conversation.id,
            None,
        )
    })
}

#[tokio::test]
async fn a_stopped_agent_leaves_nothing_it_started_as_it_was_stopped() {
    // Its tree is frozen before it's ended: an agent ended after its command starts that command again, in a group of
    // its own that the end of the agent's group never reaches (a survivor held its output, and the task attached, for
    // as long as it ran: 2026-12-08). Several agents, as each is a race of its own.
    let home = temp_dir("stop-looping");
    let daemon = Daemon::open(&home.join("zerod"), looping(&home)).unwrap();
    let cwd = home.to_str().unwrap();
    let mut ids = vec![];
    for _ in 0..6 {
        let id = daemon.start(Provider::Claude, "loop", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
        says(&daemon, &id, "echo 1").await;
        ids.push(id);
    }
    let sleeps = || std::fs::read_to_string(home.join("sleeps")).unwrap_or_default();
    eventually("each agent's first command", || sleeps().lines().count() >= ids.len()).await;
    daemon.stop_agents();
    // A command started as its agent ended writes itself down in a moment: what's read after it, it misses.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let started: Vec<i32> = sleeps().split_whitespace().map(|p| p.parse().unwrap()).collect();
    let mut left = vec![];
    for pid in started.iter().copied() {
        if !gone(pid).await {
            left.push(pid);
            // Safety: one of this test's own commands, by the pid it wrote.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
    assert!(left.is_empty(), "every command ended, none started again: {left:?} of {started:?} left");
}

#[tokio::test]
async fn a_handed_over_agents_command_runs_on_unfrozen() {
    // A restart's handover carries the agent and what it runs to the new zerod untouched: what ends an agent's tree
    // (freezing it first) is for one stopped, never one handed over.
    let home = temp_dir("handoff-ticking");
    let script = home.join("ticking.sh");
    std::fs::write(
        &script,
        r#"trap '' TERM HUP
set -m
sh -c 'echo $$ > "$1/ticker"; while :; do echo . >> "$1/ticks"; sleep 0.05; done' sh "$1" &
printf '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"echo 1"}]}}\n'
while :; do sleep 1; done
"#,
    )
    .unwrap();
    let runtime = {
        let home = home.clone();
        Arc::new(move |conversation: &Conversation, _: &std::path::Path, _: &[String]| {
            zerod::process::spawn(
                &["/bin/sh".into(), script.to_str().unwrap().into(), home.to_str().unwrap().into()],
                std::path::Path::new(&conversation.cwd),
                &conversation.id,
                None,
            )
        }) as Runtime
    };
    let old = Daemon::open(&home.join("zerod"), runtime.clone()).unwrap();
    let id = old
        .start(Provider::Claude, "tick", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    says(&old, &id, "echo 1").await;
    let ticks = || std::fs::read_to_string(home.join("ticks")).unwrap_or_default().len();
    eventually("its command ticking", || ticks() > 0).await;
    assert_eq!(old.hand_off().await, vec![id.clone()]);
    let new = Daemon::open(&home.join("zerod"), runtime).unwrap();
    assert_eq!(new.take_over(), vec![id.clone()]);
    let then = ticks();
    eventually("its command ticking on under the new zerod", || ticks() > then + 3).await;
    let ticker: i32 = std::fs::read_to_string(home.join("ticker")).unwrap().trim().parse().unwrap();
    new.stop_agents();
    assert!(gone(ticker).await, "and ended with the agent once stopped");
}

#[tokio::test]
async fn a_start_ends_the_agent_an_earlier_zerod_left() {
    // A zerod that ended without stopping its agents (killed, crashed): the next one ends them as it starts, before
    // it resumes anything, so no task ever has two agents.
    let home = temp_dir("start-ends-left");
    let (old, id) = started_stubborn(&home).await;
    let (_, command) = pids(&home);
    let kept = home.join("zerod/sessions").join(&id).join("agent.json");
    assert!(kept.exists(), "its process is kept with the session while it runs");
    std::mem::forget(old);

    let new = Daemon::open(&home.join("zerod"), stubborn(&home)).unwrap();
    assert!(new.take_over().is_empty(), "nothing was handed over");
    assert!(gone(command).await, "ended before anything is resumed");
    assert!(!kept.exists(), "and forgotten");
}

#[tokio::test]
async fn a_pid_another_process_has_since_is_never_ended() {
    // The pid comes from a file: only the very process it was written for is ended (its start time says), never one
    // given the same pid since.
    let home = temp_dir("start-spares-others");
    let (old, id) = started_stubborn(&home).await;
    let (agent, command) = pids(&home);
    let kept = home.join("zerod/sessions").join(&id).join("agent.json");
    let mut record: serde_json::Value = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
    assert_eq!(record["pid"], agent);
    record["start"] = (record["start"].as_u64().unwrap() - 1000).into();
    std::fs::write(&kept, record.to_string()).unwrap();
    std::mem::forget(old);

    let new = Daemon::open(&home.join("zerod"), stubborn(&home)).unwrap();
    new.take_over();
    assert!(!kept.exists(), "forgotten");
    // Safety: signal 0 asks whether it is there; then this test's own agent and its command are ended, by their pids.
    assert_eq!(unsafe { libc::kill(command, 0) }, 0, "not the process the file was written for: left alone");
    unsafe { libc::kill(-agent, libc::SIGKILL) };
    unsafe { libc::kill(command, libc::SIGKILL) };
}

#[tokio::test(start_paused = true)]
async fn a_worker_cut_short_by_a_crash_is_reported_to_its_lead_at_the_next_start() {
    // zerod (or the Mac) went down mid-turn, with no restart to pause or hand it over: the next zerod finds its turn
    // gone, and its lead hears so at once, with what's known, rather than when the user asks (2026-12-07).
    let home = temp_dir("restart-cut-short");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let lead = daemon.start(Provider::Claude, "lead it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    let alone = daemon.start(Provider::Claude, "alone", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    let worker = daemon.spawn(&lead, Provider::Claude, "work", zerod::daemon::Options::default()).unwrap();
    crate::common::attached(&daemon, &worker).await;
    for id in [&lead, &alone] {
        daemon.session(id).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    }
    daemon.session(&alone).unwrap().change(Change::Status { status: Status::Working, turn: Some("a1".into()), error: None });
    let session = daemon.session(&worker).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    session.change(Change::Item {
        item: Item {
            id: "a1".into(),
            turn: None,
            kind: ItemKind::Agent { text: "Regression starting now (about 5-8 min).".into(), final_answer: false },
            status: ItemStatus::Done,
            at: None,
        },
    });
    session.change(command(ItemStatus::Running));
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::mem::forget(daemon);

    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    again.take_over();
    again.carry_on();
    assert_eq!(again.report_cut_short(), std::slice::from_ref(&worker), "reported: the worker, not a task with no lead");
    let waiting = std::fs::read_to_string(home.join("zerod/sessions").join(&lead).join("pending.json")).unwrap_or_default();
    assert!(waiting.contains("stopped mid-turn"), "{waiting}");
    assert!(waiting.contains("Regression starting now"), "its last words: {waiting}");
    assert!(waiting.contains("make test"), "the command it was running: {waiting}");
    // Both carried on, as a restart's pause would have them (2026-12-24: an OOM took five workers, and nothing
    // brought them back): told their turn was cut off, not paused between steps.
    assert!(waiting.contains("Zero is carrying it on"), "{waiting}");
    for id in [&worker, &alone] {
        assert!(told(&home, id).contains(zerod::daemon::CARRY_ON_AFTER_DOWN), "{id}: {}", told(&home, id));
    }
    for id in [&worker, &alone] {
        notes(&again, id, zerod::daemon::WENT_DOWN_CARRIED).await;
        crate::common::attached(&again, id).await;
    }
    assert!(again.report_cut_short().is_empty(), "once");
    // Down again under the turns it carried on, soon after: those may be what brings Zero down, so they stay offline,
    // saying why, and the lead hears that.
    for id in [&worker, &alone] {
        again.session(id).unwrap().change(Change::Status { status: Status::Working, turn: Some("t2".into()), error: None });
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::mem::forget(again);
    let third = Daemon::open(&home.join("zerod"), alive()).unwrap();
    third.take_over();
    assert_eq!(third.report_cut_short(), std::slice::from_ref(&worker), "cut short again");
    assert!(told(&home, &lead).contains("didn't carry it on"), "{}", told(&home, &lead));
    for id in [&worker, &alone] {
        notes(&third, id, zerod::daemon::WENT_DOWN_AGAIN).await;
        assert!(!attached(&third, id), "not resumed: {id}");
    }
}

fn attached(daemon: &Daemon, id: &str) -> bool {
    daemon.session(id).unwrap().is_attached()
}

/// Waits for `id`'s conversation to hold a notice that starts with `words`.
async fn notes(daemon: &Daemon, id: &str, words: &str) {
    for _ in 0..100 {
        if daemon
            .get(id)
            .is_some_and(|c| c.items.iter().any(|i| matches!(&i.kind, ItemKind::Notice { text, .. } if text.starts_with(words))))
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no notice {words}: {:?}", daemon.get(id).map(|c| c.items));
}

#[tokio::test(start_paused = true)]
async fn a_worker_zerod_cant_carry_on_after_going_down_says_so_to_its_lead() {
    // Its CLI won't start again (gone, signed out): the lead, told it's being carried on, hears it wasn't after all.
    let home = temp_dir("restart-cut-refused");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let lead = daemon.start(Provider::Claude, "lead it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    let worker = daemon.spawn(&lead, Provider::Claude, "work", zerod::daemon::Options::default()).unwrap();
    crate::common::attached(&daemon, &worker).await;
    daemon.session(&lead).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    daemon.session(&worker).unwrap().change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::mem::forget(daemon);

    let refused: Runtime = Arc::new(|_, _, _| Err(std::io::Error::other("no such CLI")));
    let again = Daemon::open(&home.join("zerod"), refused).unwrap();
    again.take_over();
    assert_eq!(again.report_cut_short(), std::slice::from_ref(&worker));
    notes(&again, &worker, zerod::daemon::WENT_DOWN_NOT_CARRIED).await;
    eventually("its lead told", || told(&home, &lead).contains("couldn't carry it on")).await;
    assert!(told(&home, &lead).contains("no such CLI"), "{}", told(&home, &lead));
}

#[tokio::test(start_paused = true)]
async fn a_worker_of_a_lead_elsewhere_cut_short_by_a_crash_is_reported_over_the_link() {
    // Its lead on another machine (`zero spawn --on`): told over the link, though zerod wires the link only once it
    // serves, after its start's reports (main.rs).
    let home = temp_dir("restart-cut-elsewhere");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let options =
        zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), reports_to: Some("lead1@abcd".into()), ..Default::default() };
    let worker = daemon.start(Provider::Claude, "work", options).unwrap();
    crate::common::attached(&daemon, &worker).await;
    daemon.session(&worker).unwrap().change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::mem::forget(daemon);

    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    again.take_over();
    again.carry_on();
    assert_eq!(again.report_cut_short(), std::slice::from_ref(&worker));
    let heard = Arc::new(std::sync::Mutex::new(vec![]));
    let into = heard.clone();
    again.know_elsewhere(
        Box::new(|_, _, _| {}),
        Box::new(|_| false),
        Box::new(move |w: &Conversation, said: &str, passed: bool| into.lock().unwrap().push((w.id.clone(), said.to_string(), passed))),
        Box::new(|_| false),
        Box::new(|_, _| {}),
    );
    let heard = heard.lock().unwrap().clone();
    assert_eq!(heard.len(), 1, "{heard:?}");
    let (id, said, passed) = &heard[0];
    assert_eq!(id, &worker);
    assert!(said.contains("stopped mid-turn") && said.contains("Zero is carrying it on"), "{said}");
    assert!(!passed, "a report, not an ask passed up");
}

#[tokio::test(start_paused = true)]
async fn a_worker_whose_turn_zerod_stopped_as_it_ended_is_reported_at_the_next_start() {
    // zerod told to end (the Mac shutting down, a stop): its agents end with it, the end of their turns recorded or
    // not before it's gone. Either way the next zerod tells the lead.
    let home = temp_dir("restart-stopped");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let lead = daemon.start(Provider::Claude, "lead it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    let worker = daemon.spawn(&lead, Provider::Claude, "work", zerod::daemon::Options::default()).unwrap();
    crate::common::attached(&daemon, &worker).await;
    daemon.session(&lead).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    daemon.session(&worker).unwrap().change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    daemon.stop_agents();
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(daemon);

    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    again.take_over();
    again.carry_on();
    assert_eq!(again.report_cut_short(), std::slice::from_ref(&worker));
    assert!(again.report_cut_short().is_empty(), "once");
}

/// A worker of `lead`'s between turns, waiting on a run of its own in the background (`make test`).
async fn waiting_on_a_run(daemon: &Arc<Daemon>, home: &std::path::Path) -> (String, String) {
    let cwd = home.to_str().unwrap();
    let lead = daemon.start(Provider::Claude, "lead it", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    let worker = daemon.spawn(&lead, Provider::Claude, "work", zerod::daemon::Options::default()).unwrap();
    crate::common::attached(daemon, &worker).await;
    daemon.session(&lead).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    let session = daemon.session(&worker).unwrap();
    session.change(command(ItemStatus::Running));
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    (lead, worker)
}

fn told(home: &std::path::Path, lead: &str) -> String {
    std::fs::read_to_string(home.join("zerod/sessions").join(lead).join("pending.json")).unwrap_or_default()
}

#[tokio::test(start_paused = true)]
async fn a_workers_background_run_cut_short_by_a_crash_is_reported_to_its_lead() {
    // Its lead was told it carries on when the run finishes; the run went with zerod, so nothing would wake it.
    let home = temp_dir("restart-cut-run");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let (lead, worker) = waiting_on_a_run(&daemon, &home).await;
    std::mem::forget(daemon);

    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    again.take_over();
    again.carry_on();
    assert_eq!(again.report_cut_short(), std::slice::from_ref(&worker));
    let waiting = told(&home, &lead);
    assert!(waiting.contains("background run was cut short") && waiting.contains("make test"), "{waiting}");
    assert!(!waiting.contains("stopped mid-turn"), "between turns, not mid-turn: {waiting}");
}

#[tokio::test(start_paused = true)]
async fn a_workers_background_run_zerod_stopped_as_it_ended_is_reported_to_its_lead() {
    let home = temp_dir("restart-stopped-run");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let (lead, worker) = waiting_on_a_run(&daemon, &home).await;
    daemon.stop_agents();
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(daemon);

    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    again.take_over();
    again.carry_on();
    assert_eq!(again.report_cut_short(), std::slice::from_ref(&worker));
    assert!(told(&home, &lead).contains("background run was cut short"), "{}", told(&home, &lead));
}

#[tokio::test(start_paused = true)]
async fn runs_whose_process_ended_are_no_longer_running() {
    // A command its agent left in the background goes with the agent's process (a restart, a crash, an account
    // switch): nothing will say it ended, so it isn't said to be waited on after (seen 2026-12-07: a run from before a
    // restart listed beside the real one).
    let home = temp_dir("restart-runs-end");
    let daemon = Daemon::open(&home.join("zerod"), alive()).unwrap();
    let cwd = home.to_str().unwrap();
    let id = daemon.start(Provider::Claude, "work", zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() }).unwrap();
    crate::common::attached(&daemon, &id).await;
    let session = daemon.session(&id).unwrap();
    session.change(command(ItemStatus::Running));
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let running = |daemon: &Daemon| {
        daemon.get(&id).unwrap().items.iter().any(|i| matches!(i.kind, ItemKind::Command { .. }) && i.status == ItemStatus::Running)
    };
    assert!(running(&daemon));
    std::mem::forget(daemon);

    // Crashed under it: the next zerod finds it so.
    let again = Daemon::open(&home.join("zerod"), alive()).unwrap();
    assert!(!running(&again), "gone with the zerod before");
    again.resume(&id).await.unwrap();
    crate::common::attached(&again, &id).await;
    assert!(!running(&again), "and not back once it's resumed");
    let session = again.session(&id).unwrap();
    session.change(command(ItemStatus::Running));
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Its process stopped while zerod runs.
    session.stop();
    for _ in 0..50 {
        if session.summary().status == Status::Offline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!running(&again), "gone with its process");
}

#[tokio::test]
async fn a_run_that_outlives_its_agent_stopped_between_turns_wakes_the_task_when_it_ends() {
    // An account switch (or a change of model, permissions) stops the agent between turns; its run in the background,
    // in a process group of its own, runs on, and the agent started after has no notice of it. Zero watches it, and
    // tells the task once it ends (seen 2026-12-07: a worker idle while its run went on, after a switch).
    let home = temp_dir("runs-outlive");
    // Its run writes where it likes, never the agent's output (as a CLI's run in the background does). Under bash, as
    // /bin/sh is on a Mac: Linux's dash turns `set -m` off without a terminal, and the run stays in the agent's group.
    let script = home.join("detached.sh");
    std::fs::write(
        &script,
        r#"set -m
sleep 300 >/dev/null 2>&1 </dev/null &
echo "$$ $!" > "$1/pids"
printf '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"echo 1"}]}}\n'
exec sleep 600
"#,
    )
    .unwrap();
    let runtime: Runtime = {
        let home = home.clone();
        Arc::new(move |conversation: &Conversation, _: &std::path::Path, _: &[String]| {
            // A look at the processes made just before its run starts, as other tasks' make all the time: Linux keeps
            // one scan of /proc a while, which has no run in it.
            zerod::uses::children(1);
            zerod::process::spawn(
                &["/bin/bash".into(), script.to_str().unwrap().into(), home.to_str().unwrap().into()],
                std::path::Path::new(&conversation.cwd),
                &conversation.id,
                None,
            )
        })
    };
    let daemon = Daemon::open(&home.join("zerod"), runtime).unwrap();
    let id = daemon
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    says(&daemon, &id, "echo 1").await;
    let (_, run_pid) = pids(&home);
    let dot = home.join("dot-claude");
    std::fs::create_dir_all(&dot).unwrap();
    daemon.signins.set_claude_dir(dot);
    let other = daemon
        .signins
        .save(zerod::signins::SignIn {
            id: String::new(),
            cli: Provider::Claude,
            kind: zerod::signins::Kind::ClaudeHome,
            label: "b@example.com".into(),
            plan: None,
            variable: None,
            pending: false,
            at_limit: None,
        })
        .unwrap();
    let session = daemon.session(&id).unwrap();
    let mut run = command(ItemStatus::Running);
    if let Change::Item { item } = &mut run
        && let ItemKind::Command { command, .. } = &mut item.kind
    {
        *command = "sleep 300".into()
    }
    session.change(run);
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    daemon.move_to_account(&id, &other.id).await.unwrap();
    assert!(!session.is_attached());
    assert!(!gone(run_pid).await, "the run outlives its agent");
    let told = || {
        std::fs::read_to_string(home.join("zerod/sessions").join(&id).join("pending.json")).unwrap_or_default()
            + &std::fs::read_to_string(home.join("zerod/sessions").join(&id).join("transcript.jsonl")).unwrap_or_default()
    };
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!told().contains("in the background (`sleep 300`) ended"), "not while it runs");
    unsafe { libc::kill(run_pid, libc::SIGKILL) };
    for _ in 0..100 {
        if told().contains("in the background (`sleep 300`) ended") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(told().contains("in the background (`sleep 300`) ended"), "told once it ended");
    daemon.stop_agents();
}

#[tokio::test]
async fn a_worker_whose_agent_the_oom_killer_takes_is_reported_to_its_lead_elsewhere() {
    // With the unit's OOMPolicy=continue, an OOM kill takes one task's process and zerod lives: its lead, on another
    // machine here, hears its worker stopped, as a lead here would.
    let home = temp_dir("restart-oom-elsewhere");
    let runtime: Runtime = Arc::new(|conversation: &Conversation, _: &std::path::Path, _: &[String]| {
        zerod::process::spawn(&["/bin/sleep".into(), "60".into()], std::path::Path::new(&conversation.cwd), &conversation.id, None)
    });
    let daemon = Daemon::open(&home.join("zerod"), runtime).unwrap();
    let heard = Arc::new(std::sync::Mutex::new(vec![]));
    let into = heard.clone();
    daemon.know_elsewhere(
        Box::new(|_, _, _| {}),
        Box::new(|_| false),
        Box::new(move |w: &Conversation, said: &str, _| into.lock().unwrap().push((w.id.clone(), said.to_string()))),
        Box::new(|_| false),
        Box::new(|_, _| {}),
    );
    let options =
        zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), reports_to: Some("lead1@abcd".into()), ..Default::default() };
    let worker = daemon.start(Provider::Claude, "work", options).unwrap();
    crate::common::attached(&daemon, &worker).await;
    let session = daemon.session(&worker).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    unsafe { libc::kill(-session.pid().unwrap(), libc::SIGKILL) };
    eventually("its lead elsewhere told", || heard.lock().unwrap().iter().any(|(id, said)| id == &worker && said.contains("stopped")))
        .await;
}

/// A run's sudo asking for the password after a restart: its askpass token is carried to the new build (in a file of
/// the user's alone beside the inbox's log, read once), so there it still names its run. Before, it was refused as no
/// running run's.
#[tokio::test]
async fn a_runs_askpass_token_outlives_a_restart() {
    use zerod::ask::{AgentIdentity, Ask, AskKind, AskState};
    let log = temp_dir("restart-askpass-log").join("asks.jsonl");
    let h = crate::server::harness_logged("restart-askpass", Some(log.clone())).await;
    h.inbox.configure(Duration::from_millis(50), 3600);
    h.inbox.askpass_via(env!("CARGO_BIN_EXE_zerod").into(), h.socket.clone());
    let mut run = Ask::new(AskKind::Run, "Admin", AgentIdentity { name: "agent".into(), ..Default::default() }, 3600);
    run.options = vec!["Run".into(), "Decline".into()];
    run.command = Some("printf '%s\\n' \"$ZERO_ASKPASS_TOKEN\"; sleep 30".into());
    run.cwd = Some("/tmp".into());
    let id = h.inbox.create(run, false).id;
    h.inbox.choose(&id, 0);
    let mut token = String::new();
    for _ in 0..3000 {
        token = h.inbox.ask(&id).map(|a| a.output.trim().to_string()).unwrap_or_default();
        if token.len() == 64 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(token.len(), 64, "the run's token");
    const NOT_A_RUNS: &str = "That isn't a running run's askpass token";

    // What the restart does just before its exec; then the new build's inbox opens on the same log.
    h.inbox.keep_askpass_for_restart();
    let file = log.with_file_name("restart-askpass.json");
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600, "the user's alone");
    }
    let again = zerod::inbox::Inbox::open(Some(log.clone()), vec![]);
    let asked = again.askpass(&token, None).await.map(|_| ());
    assert_ne!(asked, Err(NOT_A_RUNS.to_string()), "still its run's");
    assert!(!file.exists(), "read once");
    // And still none for a token no run has.
    assert_eq!(again.askpass("not-a-token", None).await.map(|_| ()), Err(NOT_A_RUNS.to_string()));
    h.inbox.cancel_run(&id);
    again.cancel_run(&id);
    for _ in 0..3000 {
        if h.inbox.ask(&id).is_some_and(|a| a.state == AskState::Answered) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// sudo's askpass helper whose question a restart cut off asks again, of the new build: sudo isn't failed for it.
#[tokio::test]
async fn the_askpass_helper_asks_again_when_a_restart_cuts_it_off() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let socket = temp_dir("restart-askpass-helper").join("zerod.sock");
    let mut listener = zerod::ipc::Listener::bind(&socket).await.unwrap();
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = asked.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else { return };
            let (reader, mut writer) = tokio::io::split(stream);
            let Ok(Some(_)) = BufReader::new(reader).lines().next_line().await else { continue };
            if counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                let _ = writer.write_all(b"{\"id\":1,\"ok\":true,\"result\":{\"answer\":\"typed\"}}\n").await;
            }
        }
    });
    let helper = tokio::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
        .arg("askpass")
        .env("ZERO_ASKPASS_SOCKET", &socket)
        .env("ZERO_ASKPASS_TOKEN", "t")
        .output();
    let out = tokio::time::timeout(Duration::from_secs(20), helper).await.expect("answered").unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "typed\n", "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2, "asked again once");
}

/// A turn whose agent looked ready to hand over, but whose hand-off failed after all (its pipes not duplicated: here
/// descriptors that aren't open), is paused as one that couldn't be handed: neither handed nor paused, it was cut off
/// at the exec.
#[tokio::test(start_paused = true)]
async fn a_turn_a_restart_couldnt_hand_over_after_all_is_paused() {
    let home = temp_dir("restart-hand-off-failed");
    let runtime: Runtime = Arc::new(|_, _, _| {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        std::mem::forget(theirs);
        let child = tokio::process::Command::new("sleep").arg("60").kill_on_drop(true).spawn()?;
        Ok(zerod::session::Transport::new(ours, tokio::io::sink()).with_child(child).with_pipes(-1, -1))
    });
    let daemon = Daemon::open(&home.join("zerod"), runtime).unwrap();
    let options = zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() };
    let id = daemon.start(Provider::Claude, "build it", options).unwrap();
    crate::common::attached(&daemon, &id).await;
    let session = daemon.session(&id).unwrap();
    assert!(session.can_hand_off(), "it looks ready to hand over");
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    let (handed, paused) = tokio::time::timeout(Duration::from_secs(30), daemon.ready_for_restart(false)).await.unwrap();
    assert!(handed.is_empty(), "its pipes couldn't be handed: {handed:?}");
    assert_eq!(paused, vec![id.clone()], "paused instead");
    let words = std::fs::read_to_string(home.join("zerod/sessions").join(&id).join("pending.json")).unwrap();
    assert!(words.contains("carry on"), "kept for the new zerod to give it: {words}");
}

/// A real agent process that keeps every line it reads in read.log, and answers each control request.
fn reading(home: &std::path::Path, started: Arc<std::sync::atomic::AtomicUsize>) -> Runtime {
    let script = home.join("reading.sh");
    let log = home.join("read.log");
    std::fs::write(
        &script,
        format!(
            r#"while IFS= read -r line; do
  printf '%s\n' "$line" >> '{}'
  case "$line" in *'"control_request"'*)
    id=$(printf '%s' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
    printf '{{"type":"control_response","response":{{"subtype":"success","request_id":"%s","response":{{}}}}}}\n' "$id";;
  esac
done
"#,
            log.display()
        ),
    )
    .unwrap();
    Arc::new(move |conversation: &Conversation, _: &std::path::Path, _: &[String]| {
        started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        zerod::process::spawn(
            &["/bin/sh".into(), script.to_str().unwrap().into()],
            std::path::Path::new(&conversation.cwd),
            &conversation.id,
            None,
        )
    })
}

/// An agent handed over attached yet offline (a resume cut short before it was between turns) is taken over between
/// turns, so what waits for it goes: never left unheard and unsaid (seen 2026-12-30: two restarts kept a worker so,
/// its lead's words unheard for hours).
#[tokio::test]
async fn an_agent_handed_over_offline_is_taken_over_between_turns() {
    let home = temp_dir("restart-half-resumed");
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let read = || std::fs::read_to_string(home.join("read.log")).unwrap_or_default();
    let old = Daemon::open(&home.join("zerod"), reading(&home, started.clone())).unwrap();
    let id = old
        .start(Provider::Claude, "build it", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() })
        .unwrap();
    eventually("its first message read", || read().contains("build it")).await;
    old.session(&id).unwrap().change(Change::Status { status: Status::Offline, turn: None, error: None });
    // Stranded: queued, and never given to the agent attached yet offline.
    old.queue(&id, "carry on", &[]).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!read().contains("carry on"), "given before the restart");
    assert_eq!(old.hand_off().await, vec![id.clone()]);

    let new = Daemon::open(&home.join("zerod"), reading(&home, started.clone())).unwrap();
    assert_eq!(new.take_over(), vec![id.clone()]);
    eventually("its words read", || read().contains("carry on")).await;
    assert_eq!(started.load(std::sync::atomic::Ordering::SeqCst), 1, "the same agent, never started again");
}
