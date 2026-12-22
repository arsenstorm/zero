//! Every turn of a task Zero runs ends on Zero's ending, whichever agent runs it: done, completed, blocked, working,
//! or asked (an ask, a command or steps for the user, by its id). One that doesn't, or that ends on a question it
//! never asked, is sent back once, unseen in the conversation, to end properly.

use std::sync::Arc;
use std::time::Duration;

use crate::common::temp_dir;
use zerod::daemon::{Daemon, Runtime};
use zerod::model::*;

/// An agent that stays connected and keeps what it's sent, to read back.
/// Each control request answered with an empty success, as Claude Code answers them (one asks whether it runs).
pub fn listening(sent: Arc<std::sync::Mutex<String>>) -> Runtime {
    Arc::new(move |_, _, _| {
        let (ours, mut theirs) = tokio::io::duplex(1 << 16);
        let (writer, reader) = tokio::io::duplex(1 << 20);
        let sent = sent.clone();
        tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            let mut lines = tokio::io::BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                sent.lock().unwrap().push_str(&format!("{line}\n"));
                let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
                if message["type"] == "control_request" {
                    let answer = serde_json::json!({"type": "control_response",
                        "response": {"subtype": "success", "request_id": message["request_id"], "response": {}}});
                    let _ = theirs.write_all(format!("{answer}\n").as_bytes()).await;
                }
            }
            // Kept open once Zero stops writing: it says nothing more, and isn't gone.
            std::mem::forget(theirs);
        });
        Ok(zerod::session::Transport::new(ours, writer))
    })
}

fn item(id: &str, kind: ItemKind) -> Change {
    Change::Item { item: Item { at: None, id: id.into(), turn: None, kind, status: ItemStatus::Done } }
}

/// A turn: the user's message (or Zero's), the agent's answer, between turns again.
pub async fn turn(session: &zerod::session::Session, n: usize, said: &str, answer: &str) {
    session.change(Change::Status { status: Status::Working, turn: Some(format!("t{n}")), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    session.change(item(&format!("u{n}"), ItemKind::User { text: said.into(), images: vec![], sent: None, delivery: None }));
    session.change(item(&format!("a{n}"), ItemKind::Agent { text: answer.into(), final_answer: true }));
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(300)).await;
}

/// Words Zero gave the task (an event, a report): a turn the user isn't in.
fn zeros(text: &str) -> String {
    zerod::model::from_line("zero", text)
}

/// How many times the agent has been sent back to end its turn properly.
fn sent_back(sent: &Arc<std::sync::Mutex<String>>) -> usize {
    sent.lock().unwrap().matches(zerod::daemon::END_YOUR_TURN_MARK).count()
}

async fn task(home: &std::path::Path, provider: Provider) -> (Arc<Daemon>, String, Arc<std::sync::Mutex<String>>) {
    let sent = Arc::new(std::sync::Mutex::new(String::new()));
    let daemon = Daemon::open(&home.join("zerod"), listening(sent.clone())).unwrap();
    daemon.require_endings();
    let id =
        daemon.start(provider, "hi", zerod::daemon::Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() }).unwrap();
    crate::common::attached(&daemon, &id).await;
    (daemon, id, sent)
}

#[tokio::test]
async fn a_turn_without_an_ending_is_sent_back_once_whichever_agent_runs_it() {
    let home = temp_dir("endings-missing");
    let (daemon, id, sent) = task(&home, Provider::Claude).await;
    let session = daemon.session(&id).unwrap();
    turn(&session, 1, &zeros("1 new event on what you follow"), "Yes, it's merged and deployed.").await;
    assert_eq!(sent_back(&sent), 1, "sent back: {}", sent.lock().unwrap());
}

#[tokio::test]
async fn a_question_it_never_asked_is_sent_back_even_with_an_ending() {
    let home = temp_dir("endings-question");
    let (daemon, id, sent) = task(&home, Provider::Claude).await;
    let session = daemon.session(&id).unwrap();
    turn(
        &session,
        1,
        &zeros("1 new event on what you follow"),
        "The deploy finished.\n\nShould I start the check, or wait for Dana?\n\n[zero: working]",
    )
    .await;
    assert_eq!(sent_back(&sent), 1);
}

#[tokio::test]
async fn a_proper_ending_passes_and_a_reply_to_being_sent_back_is_taken_as_it_is() {
    let home = temp_dir("endings-fine");
    let (daemon, id, sent) = task(&home, Provider::Claude).await;
    let session = daemon.session(&id).unwrap();
    turn(&session, 1, &zeros("1 new event on what you follow"), "Merged and checked.\n\n[zero: completed]").await;
    turn(&session, 2, &zeros("A worker's report"), "Should I?\n\n[zero: asked k3x9qa]").await;
    assert_eq!(sent_back(&sent), 0, "endings that say it: nothing to send back");
    // Sent back, and its next turn still doesn't end properly: taken as it is, not sent back again.
    turn(&session, 3, &zeros("1 new event on what you follow"), "All done.").await;
    turn(&session, 4, "(sent back)", "Sorry, all done.").await;
    assert_eq!(sent_back(&sent), 1);
}

#[tokio::test]
async fn a_worker_ends_its_turn_as_a_task_does_and_its_lead_hears_once() {
    // A worker's row says where it left its work too: one that ends in prose (a decision it can't make, "say if you
    // want to go that way") is sent back once, told that being stuck on its lead's or the user's decision is blocked;
    // its lead hears the turn as it finally ended, once, not the turn it was sent back from as well.
    let home = temp_dir("endings-worker");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    let worker = daemon.spawn(&lead, Provider::Claude, "check it", Default::default()).unwrap();
    crate::common::attached(&daemon, &worker).await;
    let session = daemon.session(&worker).unwrap();
    turn(&session, 1, "Read the brief and do it.", "I stopped: the dump needs production. Say if you want to go that way.").await;
    assert_eq!(sent_back(&sent), 1, "sent back once");
    assert!(sent.lock().unwrap().contains("You're a worker: your lead hears how you end"), "told a worker's endings");
    // Its lead is mid-turn (it never ends one here), so a report waits in its queue rather than reaching it.
    let reports = || {
        let waiting = std::fs::read_to_string(home.join("zerod/sessions").join(&lead).join("pending.json")).unwrap_or_default();
        waiting.matches(&format!("from: {worker} -->")).count() + sent.lock().unwrap().matches(&format!("from: {worker} -->")).count()
    };
    assert_eq!(reports(), 0, "its lead hears nothing of the turn it was sent back from");
    turn(&session, 2, &zeros("end it"), "Blocked: the dump needs production.\n\n[zero: blocked]").await;
    for _ in 0..50 {
        if reports() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    assert_eq!((reports(), sent_back(&sent)), (1, 1), "then its lead hears once, and it isn't sent back again");
    let told = |text: &str| {
        std::fs::read_to_string(home.join("zerod/sessions").join(&lead).join("pending.json")).unwrap_or_default().contains(text)
            || sent.lock().unwrap().contains(text)
    };
    assert!(told("is blocked: I stopped: the dump needs production."), "with the answer it was sent back from");
    turn(&session, 3, &zeros("carry on"), "All green.\n\n[zero: done]").await;
    assert_eq!(sent_back(&sent), 1, "a worker's proper ending passes");
    for _ in 0..50 {
        if reports() > 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    assert!(told("finished: All green."), "a later report is its own, nothing kept from before");
}

#[tokio::test]
async fn a_turn_stopped_by_the_user_or_a_restart_isnt_sent_back() {
    let home = temp_dir("endings-stopped");
    let (daemon, id, sent) = task(&home, Provider::Claude).await;
    let session = daemon.session(&id).unwrap();
    // An answer without an ending, sent back, and taken as it was the second time.
    turn(&session, 1, &zeros("1 new event on what you follow"), "Yes.").await;
    turn(&session, 2, "(sent back)", "Yes, merged.").await;
    // Then a turn stopped before it answered: the earlier answer isn't this turn's.
    session.change(Change::Status { status: Status::Working, turn: Some("t3".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    session.change(item("u3", ItemKind::User { text: "Fix it".into(), images: vec![], sent: None, delivery: None }));
    session.change(item("a3", ItemKind::Agent { text: "Looking at the logs.".into(), final_answer: false }));
    session.change(item("n3", ItemKind::Notice { text: "Interrupted".into(), error: false }));
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(sent_back(&sent), 1, "it didn't end, it was stopped: {}", sent.lock().unwrap());
}

#[tokio::test]
async fn a_turn_stopped_after_it_said_something_isnt_sent_back_either() {
    let home = temp_dir("endings-stopped-late");
    let (daemon, id, sent) = task(&home, Provider::Claude).await;
    let session = daemon.session(&id).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    session.change(item("u1", ItemKind::User { text: "Fix it".into(), images: vec![], sent: None, delivery: None }));
    session.change(item("a1", ItemKind::Agent { text: "Fixed the CLI too:".into(), final_answer: true }));
    session.change(item("n1", ItemKind::Notice { text: "Interrupted".into(), error: false }));
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(sent_back(&sent), 0, "stopped mid-way, its words so far aren't its answer: {}", sent.lock().unwrap());
}

#[tokio::test]
async fn a_turn_the_users_own_words_started_is_a_conversation_and_isnt_sent_back() {
    // The user is in the chat: a question in the reply is how a conversation goes, not a need left in prose.
    let home = temp_dir("endings-conversation");
    let (daemon, id, sent) = task(&home, Provider::Claude).await;
    let session = daemon.session(&id).unwrap();
    turn(&session, 1, "What's left on the issue?", "Three things are left.\n\nWhich do you want to start with?\n\n[zero: done]").await;
    turn(&session, 2, "The formatters", "Here's what they take.").await;
    assert_eq!(sent_back(&sent), 0, "{}", sent.lock().unwrap());
    // Answered, no ending line: Replied, not Done (which is for work finished end to end).
    assert_eq!(daemon.get(&id).unwrap().attention(), zerod::model::Attention::Answered);
}

#[tokio::test]
async fn a_users_turn_zero_carries_on_is_still_theirs_and_isnt_sent_back() {
    // Their message hit a limit (or the context filled): Zero's carry-on goes on with their turn, it doesn't start one.
    let home = temp_dir("endings-carried");
    let (daemon, id, sent) = task(&home, Provider::Claude).await;
    let session = daemon.session(&id).unwrap();
    let stopped = |n: usize, said: String| {
        let session = session.clone();
        async move {
            session.change(Change::Status { status: Status::Working, turn: Some(format!("s{n}")), error: None });
            tokio::time::sleep(Duration::from_millis(100)).await;
            session.change(item(&format!("s{n}"), ItemKind::User { text: said, images: vec![], sent: None, delivery: None }));
            session.change(Change::Status { status: Status::Idle, turn: None, error: None });
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    };
    stopped(1, "What did I get done yesterday?".into()).await;
    let limit = "Your account reached its usage limit, so Zero carries this task on as another account: carry on with what you were doing.";
    turn(&session, 1, &zeros(limit), "Yesterday you merged two PRs.").await;
    stopped(2, "And the day before?".into()).await;
    turn(&session, 2, &zeros("Your conversation was just compacted. This is Zero's own record."), "Three PRs.").await;
    assert_eq!(sent_back(&sent), 0, "{}", sent.lock().unwrap());
    // An event's turn carried on is still one the user isn't in.
    stopped(3, zeros("1 new event on what you follow: CI passed.")).await;
    turn(&session, 3, &zeros(limit), "CI passed.").await;
    assert_eq!(sent_back(&sent), 1, "{}", sent.lock().unwrap());
    // The user's turn ended where it stood: a recap after it starts a turn of Zero's.
    turn(&session, 4, "Status?", "All green.\n\n[zero: done]").await;
    turn(&session, 5, &zeros("Your conversation was just compacted. This is Zero's own record."), "Carrying on.").await;
    assert_eq!(sent_back(&sent), 2, "{}", sent.lock().unwrap());
}

#[tokio::test]
async fn a_lead_told_of_an_issue_that_leaves_its_row_alone_is_reminded_once() {
    // A worker's report changes where its issue stands: the lead's row for it is what the user reads coming back, so
    // a turn that heard the report and didn't set the row is told, once.
    let home = temp_dir("issue-rows");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    let worker = daemon
        .spawn(&lead, Provider::Claude, "fix ENG-7", zerod::daemon::Options { ticket: Some("ENG-7".into()), ..Default::default() })
        .unwrap();
    crate::common::attached(&daemon, &worker).await;
    let reminded = |sent: &Arc<std::sync::Mutex<String>>| sent.lock().unwrap().matches(zerod::daemon::ISSUE_ROW_MARK).count();
    let session = daemon.session(&lead).unwrap();
    turn(
        &session,
        1,
        &zerod::model::from_line(&worker, "Worker ENG-7 finished: CI green, ready to merge."),
        "ENG-7 is ready to merge.\n\n[zero: done]",
    )
    .await;
    assert_eq!(reminded(&sent), 1, "{}", sent.lock().unwrap());
    // Reminded already, and the row still not set: not again, however many reports come.
    turn(
        &session,
        9,
        &zerod::model::from_line(&worker, "Worker ENG-7 is waiting: CI is still running."),
        "Nothing new on ENG-7.\n\n[zero: waiting]",
    )
    .await;
    assert_eq!(reminded(&sent), 1, "once per ticket until it's set");
    // Set during the turn: nothing to remind.
    session.change(Change::Status { status: Status::Working, turn: Some("t2".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    session.change(item(
        "u2",
        ItemKind::User {
            text: zerod::model::from_line(&worker, "Worker ENG-7 finished: merged."),
            images: vec![],
            sent: None,
            delivery: None,
        },
    ));
    daemon.set_issue(&lead, "ENG-7", zerod::model::IssueState::Done, "merged").unwrap();
    session.change(item("a2", ItemKind::Agent { text: "ENG-7 is merged.\n\n[zero: done]".into(), final_answer: true }));
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reminded(&sent), 1);
    // A turn that failed (out of usage, say) had no chance to set it: nothing to remind.
    session.change(Change::Status { status: Status::Working, turn: Some("t3".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    session.change(item(
        "u3",
        ItemKind::User {
            text: zerod::model::from_line(&worker, "Worker ENG-7 failed: API Error: 500"),
            images: vec![],
            sent: None,
            delivery: None,
        },
    ));
    session.change(Change::Failed { failure: Some(Failure { kind: FailureKind::Other, message: "Something odd".into(), again: None }) });
    session.change(Change::Status { status: Status::Idle, turn: None, error: Some("Something odd".into()) });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reminded(&sent), 1);
}

#[tokio::test]
async fn a_report_that_changes_nothing_needs_no_new_row_while_the_row_is_fresh() {
    // A worker saying it still waits on CI changes nothing for the user: a row set minutes ago still says it all.
    let home = temp_dir("issue-rows-fresh");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    let worker = daemon
        .spawn(&lead, Provider::Claude, "fix ENG-8", zerod::daemon::Options { ticket: Some("ENG-8".into()), ..Default::default() })
        .unwrap();
    crate::common::attached(&daemon, &worker).await;
    daemon.set_issue(&lead, "ENG-8", zerod::model::IssueState::Working, "CI running").unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let session = daemon.session(&lead).unwrap();
    turn(
        &session,
        1,
        &zerod::model::from_line(&worker, "Worker ENG-8 is waiting: CI is still running."),
        "Nothing new on ENG-8.\n\n[zero: waiting]",
    )
    .await;
    let told = sent.lock().unwrap().clone();
    assert_eq!(told.matches(zerod::daemon::ISSUE_ROW_MARK).count(), 0, "{told}");
}

#[tokio::test]
async fn a_done_worker_leaves_once_its_lead_has_its_report() {
    // Done is done-done: the lead has heard all of it, so the worker leaves its tree (kept in the archive, back if
    // something reaches it). One waiting on someone else stays.
    let home = temp_dir("endings-worker-leaves");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    daemon.session(&lead).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    let done = daemon.spawn(&lead, Provider::Claude, "check it", Default::default()).unwrap();
    let waiting = daemon.spawn(&lead, Provider::Claude, "watch CI", Default::default()).unwrap();
    for id in [&done, &waiting] {
        crate::common::attached(&daemon, id).await
    }
    turn(&daemon.session(&waiting).unwrap(), 1, "watch CI", "CI is still running.\n\n[zero: waiting]").await;
    turn(&daemon.session(&done).unwrap(), 1, "check it", "Checked: merged, deployed, all green.\n\n[zero: done]").await;
    for _ in 0..50 {
        if daemon.session(&done).is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await
    }
    assert!(sent.lock().unwrap().contains("merged, deployed, all green"), "the lead had its report first");
    assert!(daemon.session(&done).is_err(), "done: it left the lead's tree");
    assert!(daemon.session(&waiting).is_ok(), "waiting on CI: it stays");
}

#[tokio::test]
async fn a_worker_waiting_on_the_users_answer_is_reported_once() {
    // A worker ending on its ask open to the user waits on the user's answer: said so, once. Turns it ends on the same
    // ask after (woken by its background commands, by a lead's word, by a restart's resume) aren't news.
    let home = temp_dir("endings-worker-asked");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    let worker = daemon.spawn(&lead, Provider::Claude, "port it", Default::default()).unwrap();
    crate::common::attached(&daemon, &worker).await;
    let session = daemon.session(&worker).unwrap();
    let told = || {
        let waiting = std::fs::read_to_string(home.join("zerod/sessions").join(&lead).join("pending.json")).unwrap_or_default();
        waiting + &sent.lock().unwrap()
    };
    let reports = || told().matches(&format!("from: {worker} -->")).count();
    turn(&session, 1, "port it", "Asked the user to check it.\n\n[zero: asked ea5e5k]").await;
    assert_eq!(reports(), 1, "{}", told());
    assert!(told().contains("waiting on the user's answer (ask ea5e5k)"), "{}", told());
    turn(&session, 2, &zeros("One more bug"), "Fixed that too; still waiting on the check.\n\n[zero: asked ea5e5k]").await;
    session.change(Change::Status { status: Status::Starting, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reports(), 1, "nothing changed: {}", told());
    assert!(!told().contains("stopped without an answer"), "{}", told());
    turn(&session, 3, &zeros("The user answered"), "Checked on the phone: all good.\n\n[zero: done]").await;
    assert_eq!(reports(), 2, "its next news is");
}

#[tokio::test]
async fn a_worker_that_only_says_it_waits_doesnt_wake_its_lead() {
    // A turn with nothing but [zero: waiting] (on CI, on a verifier) is no news: its lead isn't woken for it. One that
    // says something is reported as waiting, not blocked; [zero: blocked] still is.
    let home = temp_dir("endings-worker-quiet");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    let worker = daemon.spawn(&lead, Provider::Claude, "fix it", Default::default()).unwrap();
    crate::common::attached(&daemon, &worker).await;
    let session = daemon.session(&worker).unwrap();
    let told = || {
        let waiting = std::fs::read_to_string(home.join("zerod/sessions").join(&lead).join("pending.json")).unwrap_or_default();
        waiting + &sent.lock().unwrap()
    };
    let reports = || told().matches(&format!("from: {worker} -->")).count();
    // Something wakes it (auto_follow.rs has one with nothing to).
    daemon.remind(&worker, Duration::from_secs(3600), "Check CI").unwrap();
    turn(&session, 1, &zeros("CI success"), "[zero: waiting]").await;
    assert_eq!(reports(), 0, "{}", told());
    turn(&session, 2, &zeros("go on"), "Draft PR pushed.\n\n[zero: waiting]").await;
    assert_eq!(reports(), 1, "{}", told());
    assert!(told().contains("is waiting: Draft PR pushed."), "{}", told());
    assert!(!told().contains("is blocked"), "{}", told());
    turn(&session, 3, &zeros("CI success"), "[zero: waiting on its verifier]").await;
    assert_eq!(reports(), 1, "{}", told());
}

#[tokio::test]
async fn a_session_waiting_on_another_is_woken_when_that_one_ends_its_turn() {
    // A verifier sends its fix list to the ticket worker, a sibling, and ends its turn [zero: waiting on <that worker>]:
    // the worker's "fix pushed" goes to its lead, and the verifier is woken with it too, by the worker's id or name.
    let home = temp_dir("endings-waiting-on");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    let fixer = daemon.spawn(&lead, Provider::Claude, "fix it", Default::default()).unwrap();
    let verifier = daemon.spawn(&lead, Provider::Claude, "verify it", Default::default()).unwrap();
    daemon.label(&fixer, Some("STA-1 logo"), None).unwrap();
    for id in [&fixer, &verifier] {
        crate::common::attached(&daemon, id).await
    }
    let told = || {
        let waiting = std::fs::read_to_string(home.join("zerod/sessions").join(&verifier).join("pending.json")).unwrap_or_default();
        waiting + &sent.lock().unwrap()
    };
    let woken = || told().matches("which you wait on").count();
    let (fixing, verifying) = (daemon.session(&fixer).unwrap(), daemon.session(&verifier).unwrap());
    turn(&verifying, 1, "verify it", "Sent the fix list.\n\n[zero: waiting on sta-1 logo]").await;
    turn(&fixing, 1, "fix it", "Draft PR up.\n\n[zero: waiting]").await;
    assert_eq!(woken(), 1, "{}", told());
    assert!(told().contains(&format!("from: {fixer} -->")), "{}", told());
    assert!(told().contains("Draft PR up."), "{}", told());
    // Woken, it ends on something else: the fixer's next turn doesn't wake it.
    turn(&verifying, 2, "(woken)", "Round 2 started.\n\n[zero: working]").await;
    turn(&fixing, 2, &zeros("go on"), "More.\n\n[zero: waiting]").await;
    assert_eq!(woken(), 1, "{}", told());
}

/// A task's (or its worker's) identity in the inbox.
fn agent_of(id: &str) -> zerod::ask::AgentIdentity {
    zerod::ask::AgentIdentity {
        name: format!("zerod-{id}"),
        reference: Some(id.into()),
        runtime: Some("zerod".into()),
        ..Default::default()
    }
}

#[tokio::test]
async fn an_asked_ending_must_name_an_open_ask_of_its_own() {
    // [zero: asked <id>] says the task waits on the user's answer: only so while that ask is open, and its own (or one
    // of its workers'). Otherwise it's sent back once, as a turn without an ending is.
    let home = temp_dir("endings-asked-open");
    let (daemon, id, sent) = task(&home, Provider::Claude).await;
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    zerod::server::know_endings(&daemon, &inbox);
    let session = daemon.session(&id).unwrap();
    let choice = |agent| zerod::ask::Ask::new(zerod::ask::AskKind::Choice, "Which branch?", agent, 3600);
    let own = inbox.create(choice(agent_of(&id)), false);
    turn(&session, 1, &zeros("1 new event on what you follow"), &format!("Asked.\n\n[zero: asked {}]", own.id)).await;
    let worker = daemon.spawn(&id, Provider::Claude, "fix it", Default::default()).unwrap();
    let theirs = inbox.create(choice(agent_of(&worker)), false);
    turn(&session, 2, &zeros("A worker's report"), &format!("The worker asked.\n\n[zero: asked {}]", theirs.id)).await;
    // An id written back in capitals is the same ask.
    turn(&session, 20, &zeros("A worker's report"), &format!("Asked.\n\n[zero: asked {}]", own.id.to_uppercase())).await;
    assert_eq!(sent_back(&sent), 0, "open asks of its own and its worker's: {}", sent.lock().unwrap());
    inbox.withdraw(&own.id, None);
    turn(&session, 3, &zeros("1 new event on what you follow"), &format!("Still asked.\n\n[zero: asked {}]", own.id)).await;
    assert_eq!(sent_back(&sent), 1, "no longer open");
    assert!(sent.lock().unwrap().contains(&format!("{} isn't an open ask of yours", own.id)), "{}", sent.lock().unwrap());
    turn(&session, 4, "(sent back)", &format!("Still asked.\n\n[zero: asked {}]", own.id)).await;
    assert_eq!(sent_back(&sent), 1, "its reply is taken as it is");
    let others = inbox.create(choice(agent_of("someone-else")), false);
    turn(&session, 5, &zeros("1 new event on what you follow"), &format!("Asked.\n\n[zero: asked {}]", others.id)).await;
    turn(&session, 6, "(sent back)", "Fine.\n\n[zero: working]").await;
    turn(&session, 7, &zeros("1 new event on what you follow"), "Asked.\n\n[zero: asked made-up]").await;
    assert_eq!(sent_back(&sent), 3, "another task's ask, or none at all");
}

#[tokio::test]
async fn done_must_be_confirmed_by_zero_done() {
    // [zero: done] counts once `zero done` confirmed it (its token, or the user's Done): a turn ending done without
    // that (an agent taking the user's silence for a yes) is sent back once. Not a turn the user's own words started,
    // and not a worker's, whose done is its lead's to judge.
    let home = temp_dir("endings-done-confirmed");
    let (daemon, id, sent) = task(&home, Provider::Claude).await;
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    zerod::server::know_endings(&daemon, &inbox);
    let session = daemon.session(&id).unwrap();
    turn(&session, 1, &zeros("Your ask expired"), "No answer, so it's done.\n\n[zero: done]").await;
    assert_eq!(sent_back(&sent), 1);
    assert!(sent.lock().unwrap().contains("--ask and end [zero: asked"), "{}", sent.lock().unwrap());
    turn(&session, 2, "(sent back)", "It's done.\n\n[zero: done]").await;
    turn(&session, 3, "Is it shipped?", "Yes.\n\n[zero: done]").await;
    let worker = daemon.spawn(&id, Provider::Claude, "fix it", Default::default()).unwrap();
    crate::common::attached(&daemon, &worker).await;
    turn(&daemon.session(&worker).unwrap(), 1, "fix it", "Fixed and pushed.\n\n[zero: done]").await;
    assert_eq!(sent_back(&sent), 1, "{}", sent.lock().unwrap());
    // Notes are timed in seconds: the done confirmed a second after the user last spoke.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let refused = inbox.done(&agent_of(&id), "Merged and deployed", None).unwrap_err();
    let token = refused.split("--confirm ").nth(1).unwrap().split_whitespace().next().unwrap();
    inbox.done(&agent_of(&id), "Merged and deployed", Some(token.trim_matches(|c: char| !c.is_alphanumeric()))).unwrap();
    // zerod's own note as each turn starts (bridge.rs): a done stands through turns Zero starts, not the user's.
    let new_turn = || {
        let mut note = zerod::ask::Ask::new(zerod::ask::AskKind::Note, "Working", agent_of(&id), 0);
        note.request = Some(zerod::board::ATTENTION.into());
        inbox.create(note, false);
    };
    new_turn();
    turn(&session, 4, &zeros("1 new event on what you follow"), "Merged and deployed.\n\n[zero: done]").await;
    assert_eq!(sent_back(&sent), 1, "confirmed");
    new_turn();
    turn(&session, 5, "The footer broke, look again", "Looking.\n\n[zero: working]").await;
    new_turn();
    turn(&session, 6, &zeros("1 new event on what you follow"), "Fixed.\n\n[zero: done]").await;
    assert_eq!(sent_back(&sent), 2, "the user spoke since it was confirmed: {}", sent.lock().unwrap());
}

#[tokio::test]
async fn a_lead_waiting_on_its_worker_hears_its_turn_end_once() {
    // The lead ends [zero: waiting on <its worker>]: the worker's report is what wakes it, not a second wake as well.
    let home = temp_dir("endings-lead-waits-on-worker");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    let worker = daemon.spawn(&lead, Provider::Claude, "fix it", Default::default()).unwrap();
    daemon.label(&worker, Some("STA-2 fix"), None).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let told = || {
        let waiting = std::fs::read_to_string(home.join("zerod/sessions").join(&lead).join("pending.json")).unwrap_or_default();
        waiting + &sent.lock().unwrap()
    };
    turn(&daemon.session(&lead).unwrap(), 1, "hi", "Spawned the fixer.\n\n[zero: waiting on sta-2 fix]").await;
    turn(&daemon.session(&worker).unwrap(), 1, "fix it", "Fixed and pushed.\n\n[zero: waiting]").await;
    assert_eq!(told().matches(&format!("from: {worker} -->")).count(), 1, "{}", told());
    assert_eq!(told().matches("which you wait on").count(), 0, "{}", told());
}

#[tokio::test]
async fn a_worker_that_looks_stuck_reaches_its_lead_once() {
    // Stuck mid-turn is news for its lead, once: the reason's minutes counting up isn't news again.
    let home = temp_dir("endings-worker-stuck");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    let worker = daemon.spawn(&lead, Provider::Claude, "fix it", Default::default()).unwrap();
    crate::common::attached(&daemon, &worker).await;
    let told = || {
        let waiting = std::fs::read_to_string(home.join("zerod/sessions").join(&lead).join("pending.json")).unwrap_or_default();
        waiting + &sent.lock().unwrap()
    };
    let session = daemon.session(&worker).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    for minutes in [9, 10] {
        let reason = format!("Running `make test` for {minutes} min (usually 40 s) · looks stuck");
        session.change(Change::Stalled { reason: Some(reason), command: None });
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(told().matches(&format!("from: {worker} -->")).count(), 1, "{}", told());
    assert!(told().contains("looks stuck: Running `make test` for 9 min"), "{}", told());
}

#[tokio::test]
async fn a_waiter_mid_turn_hears_at_its_turn_end() {
    // The verifier waits on the fixer, then is at work on something else when the fixer ends its turn: it hears of it
    // once its own turn ends. Its wait may be over by then, so the words say what happened, not "which you wait on".
    let home = temp_dir("endings-waiter-mid-turn");
    let (daemon, lead, sent) = task(&home, Provider::Claude).await;
    let fixer = daemon.spawn(&lead, Provider::Claude, "fix it", Default::default()).unwrap();
    let verifier = daemon.spawn(&lead, Provider::Claude, "verify it", Default::default()).unwrap();
    daemon.label(&fixer, Some("STA-3 fix"), None).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let pending = || std::fs::read_to_string(home.join("zerod/sessions").join(&verifier).join("pending.json")).unwrap_or_default();
    let (fixing, verifying) = (daemon.session(&fixer).unwrap(), daemon.session(&verifier).unwrap());
    turn(&verifying, 1, "verify it", "Sent the fix list.\n\n[zero: waiting on sta-3 fix]").await;
    verifying.change(Change::Status { status: Status::Working, turn: Some("t2".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    turn(&fixing, 1, "fix it", "Draft PR up.\n\n[zero: waiting]").await;
    assert_eq!(pending().matches("STA-3 fix ended its turn: Draft PR up.").count(), 1, "kept for its turn's end: {}", pending());
    assert!(!pending().contains("which you wait on"), "{}", pending());
    turn(&verifying, 2, "(the user)", "Checked the logs.\n\n[zero: working]").await;
    assert!(!pending().contains("Draft PR up."), "given at its turn's end: {}", pending());
    assert_eq!(sent.lock().unwrap().matches("STA-3 fix ended its turn: Draft PR up.").count(), 1, "{}", sent.lock().unwrap());
}
