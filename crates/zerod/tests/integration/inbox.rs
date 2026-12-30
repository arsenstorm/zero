//! The inbox: asks from agents, their answers, runs on the user's machine, and delivery to agents that didn't wait. Ported
//! from the Swift app's StoreTests, which this replaces, plus the log it shares with the app.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zerod::ask::{AgentIdentity, Ask, AskKind, AskState, Delivery, Time};
use zerod::inbox::{Fut, Inbox, InboxEvent, Review, Runtime};

fn agent(name: &str) -> AgentIdentity {
    AgentIdentity { name: name.into(), host: "mac".into(), ..Default::default() }
}

fn ask(kind: AskKind, title: &str, options: &[&str]) -> Ask {
    let mut ask = Ask::new(kind, title, agent("test"), 3600);
    ask.options = options.iter().map(|o| o.to_string()).collect();
    ask
}

/// A runtime that reaches every agent: what it was sent, which agents it says are gone, and which it stopped.
#[derive(Default)]
struct Fake {
    sent: Mutex<Vec<(String, String)>>,
    gone: Mutex<HashSet<String>>,
    stopped: Mutex<Vec<String>>,
}

impl Runtime for Fake {
    fn name(&self) -> &str {
        "fake"
    }
    fn can_reach(&self, agent: &AgentIdentity) -> bool {
        agent.name != "unreachable"
    }
    fn send<'a>(&'a self, text: &'a str, agent: &'a AgentIdentity) -> Fut<'a, Result<(), String>> {
        Box::pin(async move {
            self.sent.lock().unwrap().push((agent.name.clone(), text.to_string()));
            Ok(())
        })
    }
    fn gone<'a>(&'a self, agents: &'a [AgentIdentity]) -> Fut<'a, HashSet<String>> {
        Box::pin(async move { agents.iter().map(|a| a.name.clone()).filter(|n| self.gone.lock().unwrap().contains(n)).collect() })
    }
    fn stop<'a>(&'a self, agent: &'a AgentIdentity) -> Fut<'a, ()> {
        Box::pin(async move { self.stopped.lock().unwrap().push(agent.name.clone()) })
    }
}

fn inbox() -> Arc<Inbox> {
    inbox_with(vec![])
}

fn inbox_with(runtimes: Vec<Arc<dyn Runtime>>) -> Arc<Inbox> {
    let inbox = Inbox::open(None, runtimes);
    inbox.configure(Duration::from_millis(50), 3600);
    inbox
}

/// Waits up to twenty seconds: a run starts through the login shell, slow on a busy machine.
async fn until(inbox: &Inbox, id: &str, test: impl Fn(&Ask) -> bool) -> Ask {
    for _ in 0..2000 {
        if let Some(ask) = inbox.ask(id)
            && test(&ask)
        {
            return ask;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out: {:#?}", inbox.ask(id));
}

/// A run's limit set to `limit` (each stop signal 1 s apart) once it has printed `seen`, under a long one till then: its
/// login shell's start, slow on a busy machine and silent, never counts against a short limit.
async fn started(inbox: &Inbox, id: &str, seen: &str, limit: Duration) {
    until(inbox, id, |a| a.output.contains(seen)).await;
    inbox.limit_runs(limit, Duration::from_secs(1));
}

#[tokio::test]
async fn a_choice_can_be_taken_back_and_then_answered() {
    let s = inbox();
    let a = s.create(ask(AskKind::Choice, "Pick", &["Yes", "No"]), false);
    s.choose(&a.id, 0);
    assert_eq!(s.ask(&a.id).unwrap().state, AskState::Pending);
    assert!(s.take_back(&a.id));
    assert_eq!(s.ask(&a.id).unwrap().state, AskState::Waiting);
    s.choose(&a.id, 1);
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!((done.answer.as_deref(), done.choice), (Some("No"), Some(1)));
}

#[tokio::test]
async fn the_options_after_the_first_decline_an_approval() {
    let s = inbox();
    let a = s.create(ask(AskKind::Approve, "Go?", &["Yes", "No", "No, and say why…"]), false);
    s.choose(&a.id, 1);
    until(&s, &a.id, |a| a.state == AskState::Declined).await;
    let b = s.create(ask(AskKind::Approve, "Go?", &["Yes", "No", "No, and say why…"]), false);
    s.answer(&b.id, 2, "use pnpm");
    let declined = until(&s, &b.id, |a| a.state == AskState::Declined).await;
    assert_eq!(declined.answer.as_deref(), Some("No, and say why: use pnpm"));
    let permission = s.create(ask(AskKind::Permission, "Run", &["Allow", "Always allow", "Deny"]), false);
    s.choose(&permission.id, 1);
    assert_eq!(until(&s, &permission.id, |a| a.state.is_final()).await.state, AskState::Answered, "a permission declines only with Deny");
}

/// An ask's id as an agent writes it back (its turn's ending, `zero withdraw`) matches whatever its case.
#[tokio::test]
async fn an_asks_id_matches_without_case() {
    let s = inbox();
    let a = s.create(ask(AskKind::Choice, "Pick", &["Yes", "No"]), false);
    let upper = a.id.to_uppercase();
    assert_eq!(s.ask(&upper).map(|found| found.id), Some(a.id.clone()), "{upper}");
    let b = s.create(ask(AskKind::Question, "Which?", &[]), false);
    s.withdraw(&b.id.to_uppercase(), None);
    assert!(s.ask(&b.id).unwrap().state.is_final(), "withdrawn by its id in capitals");
}

#[tokio::test]
async fn a_typed_reply_answers() {
    let s = inbox();
    let a = s.create(ask(AskKind::Question, "Which?", &[]), false);
    s.reply(&a.id, "the second one");
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!(done.answer.as_deref(), Some("the second one"));
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_ask_expires() {
    let s = inbox();
    let mut slow = ask(AskKind::Question, "Slow", &[]);
    slow.expires_at = Time(slow.created_at.0 + 60);
    let a = s.create(slow, false);
    tokio::time::sleep(Duration::from_secs(59)).await;
    assert_eq!(s.ask(&a.id).unwrap().state, AskState::Waiting);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(s.ask(&a.id).unwrap().state, AskState::Expired);
}

#[tokio::test]
async fn a_run_streams_its_output_and_ends_with_its_exit_code() {
    let s = inbox();
    let mut events = s.subscribe();
    let mut run = ask(AskKind::Run, "Run", &["Run", "Decline"]);
    run.command = Some("printf hi; exit 3".into());
    run.cwd = Some("/tmp".into());
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!(done.exit_code, Some(3));
    assert!(done.output.contains("hi"));
    let mut streamed = String::new();
    while let Ok(event) = events.try_recv() {
        if let InboxEvent::Output { chunk, .. } = event {
            streamed += &chunk
        }
    }
    assert!(streamed.contains("hi"));
}

#[tokio::test]
async fn done_takes_a_second_word_with_its_token() {
    // Asked to be done, it isn't yet: told what done means, and given a token to confirm it with. A wrong or used token
    // is refused; the right one marks it done, confirmed.
    let s = inbox();
    let agent = ask(AskKind::Note, "x", &[]).agent;
    let refused = s.done(&agent, "Merged and deployed", None).unwrap_err();
    assert!(refused.contains("end to end") && refused.contains("--confirm "), "{refused}");
    let token = refused
        .split("--confirm ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string();
    assert!(s.done(&agent, "Merged and deployed", Some("nope")).is_err(), "a wrong token");
    assert!(s.done(&agent, "Merged and deployed", Some(&token)).is_ok());
    assert!(
        s.asks()
            .iter()
            .any(|a| a.kind == AskKind::Note && a.confirmed && a.status.as_deref() == Some("done") && a.body == "Merged and deployed")
    );
    assert!(s.done(&agent, "Merged and deployed", Some(&token)).is_err(), "a token is good once");
}

#[tokio::test]
async fn blocked_takes_a_second_word_with_its_token() {
    // As done: told what blocked means (can't go on at all; waiting on a review or CI isn't it) and given a token.
    let s = inbox();
    let agent = ask(AskKind::Note, "x", &[]).agent;
    let refused = s.blocked(&agent, "The vendor's API is down", None).unwrap_err();
    assert!(refused.contains("--waiting") && refused.contains("--confirm "), "{refused}");
    let token = refused
        .split("--confirm ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string();
    assert!(s.done(&agent, "x", Some(&token)).is_err(), "a blocked token doesn't confirm done");
    assert!(s.blocked(&agent, "The vendor's API is down", Some(&token)).is_ok());
    assert!(s.asks().iter().any(|a| a.kind == AskKind::Note && a.confirmed && a.status.as_deref() == Some("blocked")));
    assert!(s.blocked(&agent, "The vendor's API is down", Some(&token)).is_err(), "a token is good once");
}

#[tokio::test]
async fn done_can_be_the_users_word() {
    // Unsure: the user is asked, and their Done marks it done, confirmed; Not yet doesn't.
    let s = inbox();
    let agent = ask(AskKind::Note, "x", &[]).agent;
    let question = s.ask_done(&agent, "PR open, CI green");
    s.choose(&question.id, 0);
    until(&s, &question.id, |a| a.state == AskState::Answered).await;
    assert!(s.asks().iter().any(|a| a.kind == AskKind::Note && a.confirmed && a.status.as_deref() == Some("done")));
    let other = s.ask_done(&agent, "PR open");
    let notes = s.asks().iter().filter(|a| a.confirmed).count();
    s.choose(&other.id, 1);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(s.asks().iter().filter(|a| a.confirmed).count(), notes, "not yet: nothing confirmed");
}

#[tokio::test]
async fn a_run_withdrawn_while_it_runs_is_stopped() {
    // The agent took it back (it was taking too long): nothing else would stop it, and with its ask closed the user
    // had no way to. It stops, and its ask stays withdrawn when it ends, not answered.
    let s = inbox();
    let marker = crate::common::temp::root().join("withdrawn-run");
    let _ = std::fs::remove_file(&marker);
    let mut run = ask(AskKind::Run, "Slow", &["Run", "Decline"]);
    // Slow enough that stopping it is sure to beat it, on a busy CI runner too (a second wasn't).
    run.command = Some(format!("sleep 3; touch {}", marker.display()));
    run.cwd = Some("/tmp".into());
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    until(&s, &a.id, |a| a.state == AskState::Running && a.run.is_some()).await;
    s.withdraw(&a.id, Some("taking too long"));
    tokio::time::sleep(Duration::from_millis(4000)).await;
    assert!(!marker.exists(), "the command was stopped before it got further");
    let after = s.ask(&a.id).unwrap();
    assert!(after.state == AskState::Expired && after.status.as_deref() == Some("withdrawn"), "{:?} {:?}", after.state, after.status);
    assert!(after.output.contains("Stopped"), "the card says so: {}", after.output);
}

#[tokio::test]
async fn a_run_the_user_stops_ends_stopped_and_its_agent_is_told_so() {
    // The user's Stop on a running command: it ends, and reads as stopped by the user, never as lost by Zero (which
    // tells the agent its outcome is unknown); what it printed stays.
    let s = inbox();
    let marker = crate::common::temp::root().join("stopped-run");
    let _ = std::fs::remove_file(&marker);
    let mut run = ask(AskKind::Run, "Slow", &["Run", "Decline"]);
    run.command = Some(format!("echo started; sleep 3; touch {}", marker.display()));
    run.cwd = Some("/tmp".into());
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    until(&s, &a.id, |a| a.state == AskState::Running && a.run.is_some() && a.output.contains("started")).await;
    s.cancel_run(&a.id);
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(!marker.exists(), "the command was stopped");
    assert_eq!(done.status.as_deref(), Some("stopped"));
    assert!(done.output.contains("started"), "{}", done.output);
    let told = Inbox::delivery_text(&done);
    assert!(told.contains("The user stopped your command") && told.contains("started"), "{told}");
    assert!(!told.contains("lost track") && !told.contains("succeeded"), "{told}");
}

#[tokio::test]
async fn a_stop_after_a_run_ended_keeps_its_real_end() {
    // Stop pressed as the run ended by itself (or on its finished card): it ran, with its own exit code, never stopped.
    let s = inbox();
    let mut run = ask(AskKind::Run, "Quick", &["Run", "Decline"]);
    run.command = Some("exit 3".into());
    run.cwd = Some("/tmp".into());
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    until(&s, &a.id, |a| a.state == AskState::Answered).await;
    s.cancel_run(&a.id);
    let after = s.ask(&a.id).unwrap();
    assert_eq!(after.status, None);
    assert_eq!(after.exit_code, Some(3));
    assert!(Inbox::delivery_text(&after).contains("FAILED with exit 3"));
}

#[tokio::test]
async fn a_run_that_prints_megabytes_keeps_only_its_end() {
    let s = inbox();
    let mut run = ask(AskKind::Run, "Big", &["Run", "Decline"]);
    run.command = Some("head -c 3000000 /dev/zero | tr '\\0' x; echo; echo THE-END".into());
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    // The end kept (256 KiB) and what came since the last cut, at most 64 KiB (inbox.rs append_output): on a busy
    // machine the output comes in bigger chunks, so where the last cut falls varies.
    assert!(done.output.len() <= 320 * 1024 + 100, "{} bytes kept", done.output.len());
    assert!(done.output.trim_end().ends_with("THE-END"));
    assert!(done.output.starts_with("(Zero kept only the end"), "{}", &done.output[..80]);
    // Every byte it printed counted once, the last after the last cut too: 3,000,000 x's, a newline, THE-END and one.
    assert!(done.output.starts_with("(Zero kept only the end of the output, 3000009 bytes in all)\n"), "{}", &done.output[..80]);
}

#[tokio::test]
async fn async_answers_are_delivered_and_show_when_they_cannot_be() {
    let fake = Arc::new(Fake::default());
    let s = inbox_with(vec![fake.clone()]);
    let mut unwaited = ask(AskKind::Choice, "Pick", &["Yes", "No"]);
    unwaited.waits = Some(false);
    let a = s.create(unwaited.clone(), false);
    s.choose(&a.id, 0);
    let delivered = until(&s, &a.id, |a| a.delivery == Some(Delivery::Delivered)).await;
    assert_eq!(delivered.state, AskState::Answered);
    let sent = fake.sent.lock().unwrap().clone();
    assert_eq!(sent[0].1, format!("The user answered your ask {} (\"Pick\"): Yes", a.id));
    let mut lost = unwaited.clone();
    lost.agent = agent("unreachable");
    let b = s.create(lost, false);
    s.choose(&b.id, 0);
    assert_eq!(until(&s, &b.id, |a| a.delivery.is_some() && a.delivery != Some(Delivery::Sending)).await.delivery, Some(Delivery::Failed));
    let c = s.create(ask(AskKind::Choice, "Pick", &["Yes", "No"]), false);
    s.choose(&c.id, 0);
    assert_eq!(until(&s, &c.id, |a| a.state == AskState::Answered).await.delivery, None, "a waiting agent reads its own answer");
}

#[tokio::test]
async fn agents_closed_in_their_runtime_leave_and_removed_ones_stop() {
    let fake = Arc::new(Fake::default());
    let s = inbox_with(vec![fake.clone()]);
    for name in ["a", "b"] {
        let mut note = Ask::new(AskKind::Note, "Hi", agent(name), 3600);
        note.status = None;
        s.create(note, false);
    }
    fake.gone.lock().unwrap().insert("a".into());
    s.refresh_liveness().await;
    assert!(s.is_closed("a") && !s.is_closed("b"));
    assert!(fake.stopped.lock().unwrap().is_empty(), "already gone: nothing to stop");
    s.close_agent("b", true);
    for _ in 0..50 {
        if !fake.stopped.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    assert_eq!(*fake.stopped.lock().unwrap(), ["b"]);
}

#[tokio::test]
async fn removing_an_agent_withdraws_its_open_asks() {
    let s = inbox();
    let a = s.create(ask(AskKind::Question, "Merge?", &[]), false);
    s.close_agent("test", true);
    assert_eq!(s.ask(&a.id).unwrap().state, AskState::Expired);
    assert!(s.is_closed("test"));
    assert!(!s.can_stop("test"), "no runtime reaches it");
}

#[test]
fn agents_that_did_not_wait_are_told_what_happened() {
    let mut run = ask(AskKind::Run, "Count", &[]);
    run.command = Some("sh count.sh".into());
    run.state = AskState::Answered;
    run.exit_code = Some(1);
    run.output = "count.sh: line 3: psql: command not found\n".into();
    let text = Inbox::delivery_text(&run);
    assert!(text.contains("FAILED with exit 1") && text.contains("psql: command not found") && text.contains("sh count.sh"), "{text}");
    run.state = AskState::Declined;
    run.answer = Some("use the replica".into());
    assert_eq!(Inbox::delivery_text(&run), format!("The user rejected your command {} (`sh count.sh`): use the replica", run.id));
    let mut expired = ask(AskKind::Question, "Merge?", &[]);
    expired.state = AskState::Expired;
    assert!(Inbox::delivery_text(&expired).contains("expired without an answer"));
    // What an expired ask means is written down: the recommendation, said so; never something others would see.
    assert!(Inbox::delivery_text(&expired).contains("recommended") && Inbox::delivery_text(&expired).contains("others will see"));
}

#[tokio::test]
async fn open_asks_survive_a_relaunch() {
    let log = crate::common::temp::root().join("inbox.jsonl");
    let _ = std::fs::remove_file(&log);
    let first = Inbox::open(Some(log.clone()), vec![]);
    first.configure(Duration::from_secs(60), 3600);
    let open = first.create(ask(AskKind::Question, "Merge?", &[]), false);
    let staged = first.create(ask(AskKind::Choice, "Pick", &["Yes", "No"]), false);
    first.choose(&staged.id, 0);
    let again = Inbox::open(Some(log.clone()), vec![]);
    assert_eq!(again.ask(&open.id).unwrap().state, AskState::Waiting);
    let back = again.ask(&staged.id).unwrap();
    assert_eq!((back.state, back.answer), (AskState::Waiting, None), "an answer still being staged waits again");
    let _ = std::fs::remove_file(&log);
}

#[tokio::test]
async fn words_typed_in_the_terminal_withdraw_open_questions_but_not_runs() {
    let s = inbox();
    let question = s.create(ask(AskKind::Choice, "Merge?", &["Yes", "No"]), false);
    let mut run = ask(AskKind::Run, "Count", &[]);
    run.command = Some("sh c.sh".into());
    let run = s.create(run, false);
    // Steps for the user to run themselves, then say how it went: open while they run it, whatever else they type.
    let mut steps = ask(AskKind::Choice, "Run the query, then tell me", &["Ran it", "Not now"]);
    steps.command = Some("SELECT 1".into());
    let steps = s.create(steps, false);
    assert_eq!(s.prompted(&agent("test"), "go ahead and merge it"), "human");
    let withdrawn = s.ask(&question.id).unwrap();
    assert_eq!((withdrawn.state, withdrawn.status.as_deref()), (AskState::Expired, Some("withdrawn")));
    assert_eq!(s.ask(&run.id).unwrap().state, AskState::Waiting);
    assert_eq!(s.ask(&steps.id).unwrap().state, AskState::Waiting);
}

#[tokio::test]
async fn saying_where_it_is_again_rewrites_the_last_note() {
    let s = inbox();
    let mut first = Ask::new(AskKind::Note, "Update", agent("test"), 3600);
    first.body = "Running specs".into();
    let first = s.create(first, false);
    let mut second = Ask::new(AskKind::Note, "Update", agent("test"), 3600);
    second.body = "Still running specs".into();
    second.needs = Some("review the plan".into());
    let second = s.create(second, false);
    assert_eq!(first.id, second.id);
    let rewritten = s.ask(&first.id).unwrap();
    assert_eq!((rewritten.body.as_str(), rewritten.needs.as_deref()), ("Still running specs", Some("review the plan")));
    let mut done = Ask::new(AskKind::Note, "Update", agent("test"), 3600);
    done.status = Some("done".into());
    assert_ne!(s.create(done, false).id, first.id);
}

#[tokio::test]
async fn identical_runs_share_one_card_and_its_outcome() {
    let s = inbox();
    let mut run = ask(AskKind::Run, "Renew", &["Run", "Reject"]);
    run.command = Some("bin/renew".into());
    run.cwd = Some("/tmp".into());
    let a = s.create(run.clone(), false);
    let b = s.create(run.clone(), false);
    assert_eq!(b.same_as.as_deref(), Some(a.id.as_str()));
    // Another task asking the very same gets a card and a run of its own: no task is given the output of a run
    // approved on another's card. Nor by saying so itself: which ask it is the same as is never a client's to say.
    run.agent = agent("other");
    let theirs = s.create(run.clone(), false);
    assert_eq!(theirs.same_as, None, "folded into another task's card");
    let mut claims = ask(AskKind::Choice, "Mine too?", &["Yes", "No"]);
    (claims.agent, claims.same_as) = (agent("other"), Some(a.id.clone()));
    let claimed = s.create(claims, false);
    assert_eq!(claimed.same_as, None, "a client named the ask it shares the outcome of");
    s.choose(&a.id, 1);
    until(&s, &a.id, |a| a.state == AskState::Declined).await;
    assert_eq!(until(&s, &b.id, |a| a.state.is_final()).await.state, AskState::Declined);
    for id in [&theirs.id, &claimed.id] {
        assert_eq!(s.ask(id).unwrap().state, AskState::Waiting, "another task's ask ended with it");
    }
}

/// The agent's own `--allow PREFIX` grants nothing: each run is asked, or run without a card only by the user's rules or
/// Zero's reviewer (Inbox::review). This replaced "a kind of run is asked each time" (2026-12-03) on the user's word
/// (2026-12-09, build-dev/web/proposal-auto-approve.md): a run need not be a card, but only zerod decides it isn't.
#[tokio::test]
async fn an_agents_allow_grants_nothing_and_only_zerods_review_runs_without_a_card() {
    let s = inbox();
    let task = AgentIdentity { session: Some("01a1task".into()), ..agent("lead") };
    let run = |command: &str| {
        let mut run = Ask::new(AskKind::Run, "Read", task.clone(), 3600);
        run.options = ["Run", "Reject", "Something else…"].map(String::from).to_vec();
        run.command = Some(command.into());
        run
    };
    // What a client says of its own review is never taken: not its kind allowed, nor run by a rule.
    let mut claims = run("echo one");
    (claims.allow, claims.approved_by, claims.review) = (Some("echo".into()), Some("rule".into()), Some("fine".into()));
    let first = s.create(claims.clone(), false);
    assert_eq!((first.allow.clone(), first.approved_by.clone(), first.review.clone()), (None, None, None));
    assert_eq!(first.options, vec!["Run".to_string(), "Reject".into(), "Something else…".into()]);
    s.choose(&first.id, 0);
    until(&s, &first.id, |a| a.state == AskState::Answered).await;
    let second = s.create(claims, false);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.ask(&second.id).unwrap().state, AskState::Waiting, "the next of its kind is asked too");
    // No reviewer given: a card, as before.
    assert_eq!(s.review(&run("echo two")).await, Review::None);
    // zerod's review: run now, its record saying by what, and its task told Zero ran it, not the user.
    let root = crate::common::temp::root().join("inbox-reviewed-folder");
    std::fs::create_dir_all(root.join("task/sub")).unwrap();
    std::fs::create_dir_all(root.join("elsewhere")).unwrap();
    let canonical = |p: std::path::PathBuf| std::fs::canonicalize(p).unwrap().to_string_lossy().to_string();
    let (task_dir, real_sub, elsewhere) =
        (canonical(root.join("task")), canonical(root.join("task/sub")), canonical(root.join("elsewhere")));
    let hook = (real_sub.clone(), elsewhere.clone(), task_dir);
    let decided = std::sync::Arc::new(Mutex::new(vec![]));
    let seen = decided.clone();
    s.review_runs(Arc::new(move |ask: Ask| {
        seen.lock().unwrap().push(ask.command.clone().unwrap_or_default());
        let review = match ask.command.as_deref() {
            Some("echo ran" | "git config core.hooksPath") => {
                Review::Ran { by: "rule".into(), line: "Ran by your rule".into(), folder: None, git: None }
            }
            Some("git rev-parse --git-dir") => Review::Ran {
                by: "reviewer".into(),
                line: "Approved".into(),
                folder: Some((hook.0.clone(), hook.2.clone())),
                git: Some(zerod::model::GitStart::None),
            },
            Some("pwd") => {
                Review::Ran { by: "reviewer".into(), line: "Approved".into(), folder: Some((hook.0.clone(), hook.2.clone())), git: None }
            }
            Some("pwd -P") => {
                Review::Ran { by: "reviewer".into(), line: "Approved".into(), folder: Some((hook.1.clone(), hook.2.clone())), git: None }
            }
            _ => Review::Card("Zero's reviewer: reads secrets".into()),
        };
        Box::pin(async move { review })
    }));
    let asked = run("echo ran");
    let review = s.review(&asked).await;
    let ran = s.create_reviewed(asked, review);
    assert_eq!(decided.lock().unwrap()[0], "echo ran", "judged on the very command made");
    assert_ne!(ran.state, AskState::Waiting, "no card");
    let ran = until(&s, &ran.id, |a| a.state == AskState::Answered).await;
    assert_eq!((ran.approved_by.as_deref(), ran.answer.as_deref()), (Some("rule"), Some("Ran by your rule")));
    assert!(ran.output.contains("ran"), "{ran:?}");
    let told = Inbox::delivery_text(&ran);
    assert!(told.starts_with(&format!("Zero ran your command {} (`echo ran`) without a card (Ran by your rule).", ran.id)), "{told}");
    // Git run without a card runs with a repository's hooks and helpers off (run_rules::safe_prefix); the record keeps
    // the command as judged.
    let asked = run("git config core.hooksPath");
    let review = s.review(&asked).await;
    let git = until(&s, &s.create_reviewed(asked, review).id, |a| a.state == AskState::Answered).await;
    assert!(git.output.contains("/dev/null"), "{git:?}");
    assert_eq!(git.command.as_deref(), Some("git config core.hooksPath"));
    // Approved by the reviewer: git pinned to the repository the task started in, here none, so a `.git` made in its
    // folder is never read (C1).
    std::fs::create_dir_all(std::path::Path::new(&real_sub).join(".git")).unwrap();
    let asked = run("git rev-parse --git-dir");
    let review = s.review(&asked).await;
    let pinned = until(&s, &s.create_reviewed(asked, review).id, |a| a.state.is_final()).await;
    assert!(pinned.output.contains("/dev/null/none") && pinned.exit_code != Some(0), "{pinned:?}");
    // And its agent is told why git failed, and what to do.
    let told = Inbox::delivery_text(&pinned);
    assert!(told.contains("git was off in it") && told.contains("zero run --card"), "{told}");
    // Approved by the reviewer: run in the folder it judged, links followed, checked again as it starts (B2).
    let asked = run("pwd");
    let review = s.review(&asked).await;
    let here = until(&s, &s.create_reviewed(asked, review).id, |a| a.state == AskState::Answered).await;
    assert_eq!(here.cwd.as_deref(), Some(real_sub.as_str()));
    assert!(here.output.contains(&real_sub), "{here:?}");
    let asked = run("pwd -P");
    let review = s.review(&asked).await;
    let moved = until(&s, &s.create_reviewed(asked, review).id, |a| a.state.is_final()).await;
    assert!(!moved.output.contains(&elsewhere) && moved.output.contains("Zero didn't run it"), "{moved:?}");
    assert!(Inbox::delivery_text(&moved).starts_with("Zero didn't run your command"), "never the user's rejection");
    let asked = run("cat ~/.ssh/id_ed25519");
    let review = s.review(&asked).await;
    let card = s.create_reviewed(asked, review);
    assert_eq!(
        (card.state, card.review.as_deref(), card.approved_by.clone()),
        (AskState::Waiting, Some("Zero's reviewer: reads secrets"), None)
    );
    // Only a run is reviewed.
    assert_eq!(s.review(&ask(AskKind::Choice, "Which?", &["A", "B"])).await, Review::None);
}

#[test]
fn a_prompts_gist_is_its_first_five_words() {
    assert_eq!(Inbox::gist("fix the flaky checkout spec, then open a PR\nmore detail").as_deref(), Some("Fix the flaky checkout spec…"));
    assert_eq!(Inbox::gist("add dark mode").as_deref(), Some("Add dark mode"));
    assert_eq!(Inbox::gist("hi"), None);
}

/// Every field the Swift app writes, read and written back as the same JSON.
#[test]
fn the_log_reads_and_writes_as_the_app_wrote_it() {
    let line = r#"{"id":"nds8sn","kind":"permission","title":"Write notes.md","body":"why","options":["Allow","Deny"],"command":"notes.md",
        "cwd":"/w","agent":{"name":"zerod-01a1","host":"mac","cwd":"/w","ticket":"WEB-1","label":"L",
        "session":"s","account":"a@b","runtime":"zerod","ref":"01a1","launch":["claude","-p"]},"createdAt":"2026-10-26T12:44:00Z",
        "expiresAt":"2026-10-27T12:44:00Z","state":"answered","answer":"Allow","output":"","exitCode":0,"answeredAt":"2026-10-26T12:44:34Z",
        "status":"withdrawn","choice":0,"waits":false,"delivery":"delivered","detail":"d","script":"echo","sameAs":"abc123","request":"r1"}"#;
    let ask: Ask = serde_json::from_str(line).unwrap();
    assert_eq!(serde_json::to_value(&ask).unwrap(), serde_json::from_str::<serde_json::Value>(line).unwrap());
    // And the real log, where there is one: every line reads, and reads the same once zerod has written it back.
    let real = std::path::Path::new(&std::env::var("HOME").unwrap_or_default()).join(".zero/asks.jsonl");
    if let Ok(text) = std::fs::read_to_string(real) {
        for line in text.lines() {
            let ask: Ask = serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
            let written = serde_json::to_string(&ask).unwrap();
            assert_eq!(serde_json::to_value(serde_json::from_str::<Ask>(&written).unwrap()).unwrap(), serde_json::to_value(&ask).unwrap());
        }
    }
}

#[tokio::test]
async fn a_run_outlives_zerod_and_ends_with_its_real_outcome() {
    // The user's command (a production deploy, say) runs where zerod's restart can't reach it: the zerod after picks
    // up its output and its exit code, never a guess.
    let log = crate::common::temp::root().join("inbox-runs.jsonl");
    let _ = std::fs::remove_file(&log);
    let first = Inbox::open(Some(log.clone()), vec![]);
    first.configure(Duration::from_millis(10), 3600);
    let mut run = ask(AskKind::Run, "Deploy", &["Run", "Reject"]);
    run.command = Some("echo started; sleep 1; echo finished; exit 3".into());
    let a = first.create(run, false);
    first.choose(&a.id, 0);
    until(&first, &a.id, |a| a.state == AskState::Running && a.output.contains("started")).await;
    drop(first); // zerod restarting mid-run
    let again = Inbox::open(Some(log.clone()), vec![]);
    assert_eq!(again.ask(&a.id).unwrap().state, AskState::Running, "still running, not expired");
    let done = until(&again, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!(done.exit_code, Some(3));
    assert!(done.output.contains("started") && done.output.contains("finished"), "{}", done.output);
    let _ = std::fs::remove_file(&log);
}

#[test]
fn a_run_zero_lost_track_of_says_so_never_success_or_expiry() {
    // Cut off with nothing to tell how it ended: the agent must check before running it again, not read "it never ran".
    let log = crate::common::temp::root().join("inbox-lost.jsonl");
    let mut run = ask(AskKind::Run, "Deploy", &["Run", "Reject"]);
    run.command = Some("bin/deploy production".into());
    run.state = AskState::Running;
    run.output = "deploying\n".into();
    std::fs::write(&log, serde_json::to_string(&run).unwrap() + "\n").unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let lost = rt.block_on(async { Inbox::open(Some(log.clone()), vec![]).ask(&run.id).unwrap() });
    assert_eq!((lost.state, lost.exit_code, lost.status.as_deref()), (AskState::Answered, None, Some("lost")));
    // Its output is only what the command printed: the card's pill and line say it was lost, not the output.
    assert_eq!(lost.output, "deploying\n");
    let told = Inbox::delivery_text(&lost);
    assert!(told.contains("lost track") && told.contains("before running it again"), "{told}");
    assert!(!told.contains("succeeded") && !told.contains("expired"), "{told}");
    let _ = std::fs::remove_file(&log);
}

#[test]
fn a_terminals_output_reads_as_plain_text_even_cut_mid_sequence() {
    use zerod::runs::plain;
    let mut carry = vec![];
    // Colours and a title go; CRLF is a newline; a sequence and a character cut at a read's end wait for the rest.
    let first = plain(&mut carry, b"\x1b]0;deploy\x07\x1b[32mok\x1b[0m\r\nmigrating \xe2\x9c");
    let second = plain(&mut carry, b"\x93 done\x1b[");
    let third = plain(&mut carry, b"1mbold\x1b[0m\r\n");
    assert_eq!(first + &second + &third, "ok\nmigrating \u{2713} donebold\n");
    assert!(carry.is_empty());
}

#[tokio::test]
async fn every_ask_with_options_lets_the_user_answer_in_their_own_words() {
    // The options are the agent's guesses: "Something else…" is always there, so the user is never boxed in. One the
    // agent already gave words to isn't doubled, and asks that aren't choices are left alone.
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    let agent = zerod::ask::AgentIdentity { name: "zerod-s1".into(), host: "mac".into(), ..Default::default() };
    let mut choice = zerod::ask::Ask::new(zerod::ask::AskKind::Choice, "Ship it?", agent.clone(), 3600);
    choice.options = vec!["Yes".into(), "No".into()];
    assert_eq!(inbox.create(choice, false).options, ["Yes", "No", "Something else…"]);
    let mut worded = zerod::ask::Ask::new(zerod::ask::AskKind::Choice, "Which?", agent.clone(), 3600);
    worded.options = vec!["A".into(), "Other…".into()];
    assert_eq!(inbox.create(worded, false).options, ["A", "Other…"]);
    let question = zerod::ask::Ask::new(zerod::ask::AskKind::Question, "Why?", agent, 3600);
    assert!(inbox.create(question, false).options.is_empty(), "a question is answered in words already");
}

#[tokio::test]
async fn a_workers_done_is_for_its_lead_not_the_user() {
    // Done in two, and the user asked when unsure, is a lead's word to the user. A worker's done goes to its lead with
    // its report: taken at its word, the user never asked.
    let s = inbox();
    s.know_workers(Box::new(|agent| agent.name == "worker"));
    let worker = agent("worker");
    assert!(s.done(&worker, "Built and reviewed", None).is_ok(), "no token for a worker");
    assert!(s.asks().iter().any(|a| a.agent.name == "worker" && a.confirmed && a.status.as_deref() == Some("done")));
    assert!(s.is_worker(&worker) && !s.is_worker(&agent("lead")));
    assert!(s.done(&agent("lead"), "Merged", None).is_err(), "a lead's done still takes its token");
}

#[tokio::test]
async fn a_closed_agent_from_days_ago_is_not_kept_but_another_agents_latest_is() {
    // An archived task's "Closed" note is the latest it ever said, so it was kept for good: hundreds of them, a third
    // of what every client is sent. Closed long ago, there's no dot to bring back.
    let log = crate::common::temp::root().join("inbox-closed.jsonl");
    let days_ago = Time(Time::now().0 - 3 * 86400);
    let old = |name: &str, title: &str, status: Option<&str>| {
        let mut note = Ask::new(AskKind::Note, title, agent(name), 3600);
        (note.state, note.created_at, note.answered_at, note.status) =
            (AskState::Answered, days_ago, Some(days_ago), status.map(String::from));
        serde_json::to_string(&note).unwrap()
    };
    let lines = [old("archived", "Done", None), old("archived", "Closed", Some("closed")), old("quiet", "Waiting on CI", None)];
    std::fs::write(&log, lines.join("\n") + "\n").unwrap();
    let inbox = Inbox::open(Some(log), vec![]);
    let kept: Vec<String> = inbox.asks().into_iter().map(|a| a.agent.name).collect();
    assert_eq!(kept, ["quiet"]);
}

#[tokio::test]
async fn while_zerod_runs_the_inbox_keeps_the_window_it_starts_with_and_clients_drop_the_rest() {
    // Kept as loaded only at start: an inbox up for days held every note since, and so did every app following it.
    let inbox = Inbox::open(None, vec![]);
    inbox.configure(Duration::from_millis(10), 3600);
    let note = |name: &str, title: &str| {
        let mut note = Ask::new(AskKind::Note, title, agent(name), 3600);
        if title == "Closed" {
            note.status = Some("closed".into())
        }
        inbox.create(note, false).id
    };
    let mut question = Ask::new(AskKind::Choice, "Which branch?", agent("worker"), 3600);
    question.options = vec!["main".into(), "next".into()];
    let older = inbox.create(question, false).id;
    inbox.choose(&older, 0);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let latest = note("worker", "Done");
    let closed = (note("archived", "Shipped"), note("archived", "Closed"));
    let waiting = inbox.create(ask(AskKind::Choice, "Deploy?", &["Yes", "No"]), false).id;
    let mut events = inbox.subscribe();
    inbox.trim(Time(Time::now().0 + 2 * 86400));
    let kept: HashSet<String> = inbox.asks().into_iter().map(|a| a.id).collect();
    assert_eq!(kept, HashSet::from([latest, waiting]), "what's waiting, and each open agent's latest for its dot");
    let mut removed = HashSet::new();
    while let Ok(event) = events.try_recv() {
        if let InboxEvent::Removed(id) = event {
            removed.insert(id);
        }
    }
    assert_eq!(removed, HashSet::from([older, closed.0, closed.1]), "clients told, so they drop them too");
    inbox.trim(Time::now());
    assert_eq!(inbox.asks().len(), 2, "within the day nothing goes");
}

#[tokio::test]
async fn many_asks_leaving_the_window_at_once_are_one_event_not_one_each() {
    // The first trim after an upgrade lets go of hundreds: one event each was a redraw each in every app.
    let inbox = Inbox::open(None, vec![]);
    for n in 0..30 {
        let mut closed = Ask::new(AskKind::Note, "Closed", agent(&format!("agent-{n}")), 3600);
        closed.status = Some("closed".into());
        inbox.create(closed, false);
    }
    let mut events = inbox.subscribe();
    inbox.trim(Time(Time::now().0 + 2 * 86400));
    let (mut removed, mut trimmed) = (0, 0);
    while let Ok(event) = events.try_recv() {
        match event {
            InboxEvent::Removed(_) => removed += 1,
            InboxEvent::Trimmed => trimmed += 1,
            _ => {}
        }
    }
    assert_eq!((removed, trimmed), (0, 1));
    assert!(inbox.asks().is_empty());
}

#[tokio::test]
async fn a_waiting_ask_after_a_relaunch_is_delivered_unless_its_cli_waits_again() {
    // The zerod before held the waiting `zero ask` connections: none is on the line now. A CLI still alive waits
    // again (Inbox::on_the_line); the rest get the answer as --async asks do.
    let log = crate::common::temp::root().join("inbox-unwaited.jsonl");
    let _ = std::fs::remove_file(&log);
    let first = Inbox::open(Some(log.clone()), vec![]);
    first.configure(Duration::from_millis(50), 3600);
    let open = first.create(ask(AskKind::Question, "Which?", &[]), false);
    assert_eq!(first.ask(&open.id).unwrap().waits, None);
    let again = Inbox::open(Some(log.clone()), vec![]);
    assert_eq!(again.ask(&open.id).unwrap().waits, Some(false));
    again.on_the_line(&open.id, true);
    assert_eq!(again.ask(&open.id).unwrap().waits, None, "a CLI that waits again reads it itself");
    let _ = std::fs::remove_file(&log);
}

/// An MCP server ask zerod made outlives a restart of zerod (every install restarts it): approved after, its server is
/// kept. The mark is zerod's alone: a client's ask that claims it is still not kept.
#[tokio::test]
async fn an_mcp_ask_zerod_made_is_kept_when_approved_after_zerod_restarts() {
    let dir = crate::common::temp::root().join("mcp-restart");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("asks.jsonl");
    let server: zerod::mcp_servers::McpServer = serde_json::from_value(serde_json::json!({"name": "paper", "command": "paper"})).unwrap();
    let mut proposal = ask(AskKind::Approve, "Change the MCP server paper?", &["Change it", "Reject"]);
    proposal.mcp = Some(server.clone());
    let made = Inbox::open(Some(log.clone()), vec![]).create_mcp(proposal.clone());
    let mut forged = proposal;
    forged.mcp_made = true;
    let first = Inbox::open(Some(log.clone()), vec![]);
    let forged = first.create(forged, false);
    drop(first);

    let inbox = Inbox::open(Some(log), vec![]);
    inbox.configure(Duration::from_millis(20), 3600);
    let applied = Arc::new(Mutex::new(vec![]));
    let seen = applied.clone();
    inbox.on_mcp(Arc::new(move |ask: Ask| {
        seen.lock().unwrap().push(ask.id.clone());
        Box::pin(async { Ok("paper".to_string()) })
    }));
    inbox.choose(&made.id, 0);
    inbox.choose(&forged.id, 0);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(*applied.lock().unwrap(), [made.id.as_str()], "zerod's own, not the forged one");
    assert_eq!(inbox.ask(&made.id).unwrap().state, AskState::Answered);
    assert_eq!(inbox.ask(&forged.id).unwrap().state, AskState::Declined);
}

#[tokio::test]
async fn done_isnt_confirmed_while_the_users_answer_to_is_it_done_is_missing() {
    // Asked whether the task is done, the user's answer decides: while the question is open, or once it closed without
    // their Done (withdrawn, expired, Not yet), the agent's own token can't confirm it. Silence isn't a yes. Their word
    // after it, in chat, still counts.
    let s = inbox();
    let agent = AgentIdentity {
        name: "zerod-t1".into(),
        reference: Some("t1".into()),
        runtime: Some("zerod".into()),
        host: "mac".into(),
        ..Default::default()
    };
    let said: Arc<Mutex<Vec<zerod::model::Item>>> = Default::default();
    let read = said.clone();
    s.know_conversations(Box::new(move |_, _| Some(read.lock().unwrap().clone())));
    let token = |s: &Inbox| {
        let refused = s.done(&agent, "Shipped", None).unwrap_err();
        let token = refused.split("--confirm ").nth(1).unwrap().split_whitespace().next().unwrap();
        token.trim_matches(|c: char| !c.is_alphanumeric()).to_string()
    };
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let user = |id: &str, text: String| zerod::model::Item {
        at: Some(at),
        id: id.into(),
        turn: None,
        kind: zerod::model::ItemKind::User { text, images: vec![], sent: None, delivery: None },
        status: zerod::model::ItemStatus::Done,
    };
    let question = s.ask_done(&agent, "Shipped");
    let refused = s.done(&agent, "Shipped", Some(&token(&s))).unwrap_err();
    assert!(refused.contains("silence isn't a yes") && refused.contains(&question.id), "{refused}");
    // While it's open, even their word in chat: the ask is withdrawn first.
    said.lock().unwrap().push(user("u0", "Looks done to me".into()));
    assert!(s.done(&agent, "Shipped", Some(&token(&s))).unwrap_err().contains("zero withdraw"), "still open");
    said.lock().unwrap().clear();
    let mut expired = s.ask(&question.id).unwrap();
    s.withdraw(&question.id, None);
    assert!(s.done(&agent, "Shipped", Some(&token(&s))).is_err(), "closed without their Done");
    let not_yet = s.ask_done(&agent, "Shipped");
    s.choose(&not_yet.id, 1);
    until(&s, &not_yet.id, |a| a.state == AskState::Answered).await;
    assert!(s.done(&agent, "Shipped", Some(&token(&s))).is_err(), "Not yet");
    assert!(!s.asks().iter().any(|a| a.confirmed), "nothing confirmed");
    // Zero's words to it aren't the user's: what it's told as an ask expires, as its answer comes.
    expired.state = AskState::Expired;
    said.lock().unwrap().push(user("u1", zerod::model::from_line("zero", &Inbox::delivery_text(&expired))));
    let answered = s.ask(&not_yet.id).unwrap();
    said.lock().unwrap().push(user("u2", zerod::model::from_line("zero", &Inbox::delivery_text(&answered))));
    assert!(s.done(&agent, "Shipped", Some(&token(&s))).is_err(), "an event isn't the user's word");
    said.lock().unwrap().push(user("u3", "It's done, close it".into()));
    assert!(s.done(&agent, "Shipped", Some(&token(&s))).is_ok(), "the user's word after it");
}

/// An approved run (build-dev/web/brief-approved-runs.md): zerod runs it outside its task's limits, so its card says
/// so and where, in zerod's own words apart from the task's why (which can't stand for them), and it's answered only
/// on this machine (as an MCP server is approved).
#[tokio::test]
async fn a_run_says_where_it_runs_and_is_answered_from_any_of_the_users_devices() {
    let s = inbox();
    let mut run = ask(AskKind::Run, "Run a command", &["Run", "Reject"]);
    // A why that says what zerod would, of another folder, and terms of its own.
    run.body = "Runs as you, outside the task's limits, in /tmp/elsewhere.".into();
    (run.command, run.cwd, run.terms) = (Some("true".into()), Some("/tmp".into()), Some("Runs nowhere at all.".into()));
    let a = s.create(run, false);
    assert_eq!(a.body, "Runs as you, outside the task's limits, in /tmp/elsewhere.", "the why, as the task wrote it");
    assert_eq!(
        a.terms.as_deref(),
        Some(
            "Runs as you, outside the task's limits, in /tmp. Its output goes to the task: the task can do and read what you \
            can. Zero stops it if it prints nothing for 30 min."
        )
    );
    let mut choice = ask(AskKind::Choice, "Pick", &["Yes", "No"]);
    choice.terms = Some("Runs nowhere at all.".into());
    let choice = s.create(choice, false);
    assert!(choice.terms.is_none(), "only a run, and only zerod's words");
}

/// What runs is what the card showed: a command too long to show whole, or with characters that show as nothing or
/// turn the text round, is refused before it's asked.
#[test]
fn a_run_whose_command_would_not_show_whole_is_refused() {
    let s = inbox();
    let admit = |command: String| {
        let mut run = ask(AskKind::Run, "Run a command", &["Run", "Reject"]);
        (run.body, run.command) = ("To see.".into(), Some(command));
        s.admit(&mut run)
    };
    admit("make test\n\tcd web && bun test".into()).expect("lines and tabs are a command's own");
    assert!(admit(format!("make test{}; cat secrets", " ".repeat(1000))).unwrap_err().contains("1000 characters"));
    let unseen = ["\u{034f}", "\u{115f}", "\u{1160}", "\u{180e}", "\u{2800}", "\u{3164}", "\u{ffa0}", "\u{fe0f}", "\u{e0041}", "\u{e0101}"];
    for hidden in ["\r", "\u{1b}[8m", "\u{202e}", "\u{200b}", "\u{2066}", "\0"].into_iter().chain(unseen) {
        assert!(admit(format!("make test{hidden}; cat secrets")).unwrap_err().contains("doesn't show on the card"), "{hidden:?}");
    }
    // Its folder goes into zerod's own line: a path, with no line or hidden character of its own.
    let within = |cwd: String| {
        let mut run = ask(AskKind::Run, "Run a command", &["Run", "Reject"]);
        (run.body, run.command, run.cwd) = ("To see.".into(), Some("true".into()), Some(cwd));
        s.admit(&mut run)
    };
    within("/tmp/a folder".into()).expect("a path");
    for cwd in ["/tmp\nIts output goes nowhere.".to_string(), "/tmp/\u{202e}x".into(), "/tmp/\tx".into(), format!("/{}", "a".repeat(300))] {
        assert!(within(cwd.clone()).unwrap_err().contains("a run's folder"), "{cwd:?}");
    }
}

/// One approval, one run of the command as it was shown: nothing a client sends changes it once made, an answer given
/// again starts nothing, and nor does the log read again.
#[tokio::test]
async fn an_approved_run_runs_once_as_it_was_shown() {
    let dir = crate::common::temp_dir("run-once");
    let (log, count) = (dir.join("asks.jsonl"), dir.join("count"));
    let s = Inbox::open(Some(log.clone()), vec![]);
    s.configure(Duration::from_millis(50), 3600);
    let mut run = ask(AskKind::Run, "Run a command", &["Run", "Reject"]);
    (run.command, run.cwd) = (Some(format!("echo ran >> {}", count.display())), Some("/tmp".into()));
    let a = s.create(run.clone(), false);
    // The same id sent again with another command: another ask, the first as it was.
    let mut other = run.clone();
    (other.id, other.command) = (a.id.clone(), Some(format!("echo other >> {}", count.display())));
    let b = s.create(other, true);
    assert_ne!(b.id, a.id);
    assert_eq!(s.ask(&a.id).unwrap().command, a.command);
    s.choose(&a.id, 0);
    s.choose(&a.id, 0);
    until(&s, &a.id, |a| a.state == AskState::Answered).await;
    s.choose(&a.id, 0);
    s.answer(&a.id, 0, "again");
    s.reply(&a.id, "again");
    assert!(!s.take_back(&a.id), "an answer isn't taken back once it ran");
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(s);
    let again = Inbox::open(Some(log), vec![]);
    again.configure(Duration::from_millis(50), 3600);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(again.ask(&a.id).unwrap().state, AskState::Answered);
    assert_eq!(std::fs::read_to_string(&count).unwrap(), "ran\n");
}

/// A run has a time limit, counted from its last output: past it Zero stops it, and its agent is told so, never that
/// it succeeded or was lost.
#[tokio::test]
async fn a_run_past_its_time_is_stopped_and_its_agent_is_told_so() {
    let s = inbox();
    s.limit_runs(Duration::from_millis(1500), Duration::from_secs(1));
    let marker = crate::common::temp::root().join("timed-run");
    let _ = std::fs::remove_file(&marker);
    let mut run = ask(AskKind::Run, "Slow", &["Run", "Decline"]);
    (run.command, run.cwd) = (Some(format!("echo started; sleep 5; touch {}", marker.display())), Some("/tmp".into()));
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!(done.status.as_deref(), Some("timeout"));
    tokio::time::sleep(Duration::from_millis(5500)).await;
    assert!(!marker.exists(), "the command was stopped");
    let told = Inbox::delivery_text(&done);
    assert!(told.contains("Zero stopped your command") && told.contains("started"), "{told}");
    assert!(!told.contains("lost track") && !told.contains("succeeded"), "{told}");
}

/// A run that keeps printing is never stopped at its limit: the limit counts the time since its last output (a
/// deploy stopped halfway, still printing, left its lock behind).
#[tokio::test]
async fn a_run_that_keeps_printing_runs_past_its_limit() {
    let s = inbox();
    let mut run = ask(AskKind::Run, "Long", &["Run", "Decline"]);
    (run.command, run.cwd) = (Some("for i in 1 2 3 4 5 6 7 8 9 10 11 12; do echo tick $i; sleep 0.5; done".into()), Some("/tmp".into()));
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    started(&s, &a.id, "tick 1", Duration::from_millis(1500)).await;
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!((done.status.as_deref(), done.exit_code), (None, Some(0)), "{}", done.output);
    assert!(done.output.contains("tick 12"), "{}", done.output);
}

/// `--expect` raises a run's limit, and its card and the agent are told the limit as the run is asked for.
#[tokio::test]
async fn a_run_says_its_limit_and_expect_raises_it() {
    let s = inbox();
    let mut run = ask(AskKind::Run, "Quiet", &["Run", "Decline"]);
    (run.command, run.cwd) = (Some("true".into()), Some("/tmp".into()));
    let plain = s.create(run.clone(), false);
    assert!(plain.terms.as_deref().unwrap_or_default().contains("30 min"), "{:?}", plain.terms);
    assert!(s.hint(&plain).unwrap_or_default().contains("30 min"), "{:?}", s.hint(&plain));
    run.expect = Some(45 * 60);
    let raised = s.create(run.clone(), false);
    assert!(raised.terms.as_deref().unwrap_or_default().contains("45 min"), "{:?}", raised.terms);
    assert!(s.hint(&raised).unwrap_or_default().contains("45 min"), "{:?}", s.hint(&raised));
    // Never below Zero's own limit, nor past a day.
    run.expect = Some(60);
    assert!(s.create(run.clone(), false).terms.unwrap_or_default().contains("30 min"));
    run.expect = Some(30 * 86400);
    assert!(s.create(run.clone(), false).terms.unwrap_or_default().contains("24 h"));
    // One without a card, which no one approved: never past 4 hours.
    (run.command, run.expect) = (Some("sleep 0".into()), Some(10 * 3600));
    let unseen = Review::Ran { by: "rule".into(), line: "Ran by your rule".into(), folder: None, git: None };
    let ran = s.create_reviewed(run, unseen);
    assert!(s.hint(&ran).unwrap_or_default().contains("4 h"), "{:?}", s.hint(&ran));

    let s = inbox();
    let mut quiet = ask(AskKind::Run, "Quiet", &["Run", "Decline"]);
    (quiet.command, quiet.cwd, quiet.expect) = (Some("echo up; sleep 2.5; echo woke".into()), Some("/tmp".into()), Some(6));
    let a = s.create(quiet, false);
    s.choose(&a.id, 0);
    started(&s, &a.id, "up", Duration::from_secs(1)).await;
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!((done.status.as_deref(), done.exit_code), (None, Some(0)), "{}", done.output);
}

/// A run Zero stops at its limit is asked to stop first (SIGINT), so a script can let go of what it holds, then told
/// to (SIGTERM), then made to; the agent is told the limit, how long it ran and which signals it took.
#[tokio::test]
async fn a_run_stopped_at_its_limit_is_asked_politely_first() {
    let s = inbox();
    let marker = crate::common::temp::root().join("trapped-run");
    let _ = std::fs::remove_file(&marker);
    let mut run = ask(AskKind::Run, "Deploy", &["Run", "Decline"]);
    let command = format!("trap 'echo released > {}; exit 3' INT; echo started; sleep 30", marker.display());
    (run.command, run.cwd) = (Some(command), Some("/tmp".into()));
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    started(&s, &a.id, "started", Duration::from_millis(1500)).await;
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!(done.status.as_deref(), Some("timeout"));
    assert_eq!(std::fs::read_to_string(&marker).unwrap_or_default(), "released\n", "{}", done.output);
    assert_eq!(done.exit_code, Some(3), "its exit code was written, as its trap ended it");
    let told = Inbox::delivery_text(&done);
    assert!(told.contains("SIGINT") && !told.contains("SIGTERM") && told.contains("printed nothing for 1 s"), "{told}");
    assert!(told.contains("--expect"), "{told}");

    // One that ignores SIGINT is told SIGTERM next.
    let mut deaf = ask(AskKind::Run, "Deaf", &["Run", "Decline"]);
    (deaf.command, deaf.cwd) = (Some("trap '' INT; echo started; sleep 30".into()), Some("/tmp".into()));
    s.limit_runs(Duration::from_secs(60), Duration::from_secs(1));
    let b = s.create(deaf, false);
    s.choose(&b.id, 0);
    started(&s, &b.id, "started", Duration::from_millis(1500)).await;
    let done = until(&s, &b.id, |a| a.state == AskState::Answered).await;
    assert_eq!(done.status.as_deref(), Some("timeout"));
    let told = Inbox::delivery_text(&done);
    assert!(told.contains("SIGINT, then SIGTERM"), "{told}");
}

/// A run taken over by the zerod after keeps its quiet time (its output file's time): stopped as soon as the new
/// zerod sees it has been quiet past its limit, not after a limit counted again from the restart.
#[tokio::test]
async fn a_runs_quiet_time_outlives_a_restart() {
    let log = crate::common::temp::root().join("inbox-quiet-restart.jsonl");
    let _ = std::fs::remove_file(&log);
    let first = Inbox::open(Some(log.clone()), vec![]);
    first.configure(Duration::from_millis(10), 3600);
    let mut run = ask(AskKind::Run, "Deploy", &["Run", "Reject"]);
    run.command = Some("echo started; sleep 30".into());
    let a = first.create(run, false);
    first.choose(&a.id, 0);
    until(&first, &a.id, |a| a.state == AskState::Running && a.output.contains("started")).await;
    drop(first);
    tokio::time::sleep(Duration::from_secs(3)).await;
    let again = Inbox::open(Some(log.clone()), vec![]);
    again.limit_runs(Duration::from_secs(4), Duration::from_secs(1));
    let restarted = std::time::Instant::now();
    let done = until(&again, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!(done.status.as_deref(), Some("timeout"));
    assert!(restarted.elapsed() < Duration::from_secs(3), "its quiet time counted again from the restart: {:?}", restarted.elapsed());
    let _ = std::fs::remove_file(&log);
}

/// What a run stopped at its limit left in the background goes with it too, though the run ended at its SIGINT.
#[tokio::test]
async fn a_run_stopped_at_its_limit_takes_what_it_started_with_it() {
    let s = inbox();
    let marker = crate::common::temp::root().join("limit-children");
    let _ = std::fs::remove_file(&marker);
    let mut run = ask(AskKind::Run, "Slow", &["Run", "Decline"]);
    run.command = Some(format!("/bin/sh -c '(sleep 3; touch {}) &'; echo started; sleep 20", marker.display()));
    run.cwd = Some("/tmp".into());
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    started(&s, &a.id, "started", Duration::from_millis(500)).await;
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!(done.status.as_deref(), Some("timeout"));
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!marker.exists(), "what it left in the background was stopped");
}

/// What a stopped run left behind goes with it: a command it put in the background, which nothing under it names
/// any more, is in its process group.
#[tokio::test]
async fn a_stopped_run_takes_what_it_started_with_it() {
    let s = inbox();
    let marker = crate::common::temp::root().join("stopped-children");
    let _ = std::fs::remove_file(&marker);
    let mut run = ask(AskKind::Run, "Slow", &["Run", "Decline"]);
    run.command = Some(format!("/bin/sh -c '(sleep 2; touch {}) &'; echo started; sleep 20", marker.display()));
    run.cwd = Some("/tmp".into());
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    until(&s, &a.id, |a| a.state == AskState::Running && a.run.is_some() && a.output.contains("started")).await;
    s.cancel_run(&a.id);
    until(&s, &a.id, |a| a.state == AskState::Answered).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(!marker.exists(), "what the command left in the background was stopped");
}

/// A run is in a session of its own, with no terminal: where zerod has one (started by hand in a terminal), the run's
/// interactive shell would otherwise take it for its own, turn job control on and put each command in a process
/// group of its own, which Stop's group kill then misses (seen 2026-12-03: `zsh: suspended (signal) sleep 3`).
#[tokio::test]
async fn a_run_is_in_a_session_of_its_own_whatever_terminal_zerod_has() {
    let s = inbox();
    let mut run = ask(AskKind::Run, "Slow", &["Run", "Decline"]);
    (run.command, run.cwd) = (Some("echo pid $$ started; sleep 20".into()), Some("/tmp".into()));
    let a = s.create(run, false);
    s.choose(&a.id, 0);
    let running = until(&s, &a.id, |a| a.state == AskState::Running && a.output.contains("started")).await;
    let pid: i32 = running.output.split_whitespace().skip_while(|word| *word != "pid").nth(1).unwrap().parse().unwrap();
    // Safety: these only read a process's session and group ids.
    let (its, ours, group, our_group) = unsafe { (libc::getsid(pid), libc::getsid(0), libc::getpgid(pid), libc::getpgid(0)) };
    s.cancel_run(&a.id);
    until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert!(its > 0 && its != ours, "the run's shell is in zerod's own session ({its}), so on its terminal");
    // And in a process group of its own, the session's: what Zero's stop signals (`kill(-group)`) is never zerod's.
    assert!(group == its && group != our_group, "its group {group}, its session {its}, ours {our_group}");
}

/// A run starts in the folder its card named, or not at all: never somewhere else instead.
#[tokio::test]
async fn a_run_whose_folder_is_gone_does_not_start() {
    let s = inbox();
    let marker = crate::common::temp::root().join("run-no-folder");
    let _ = std::fs::remove_file(&marker);
    let mut run = ask(AskKind::Run, "Run a command", &["Run", "Reject"]);
    (run.command, run.cwd) = (Some(format!("touch {}", marker.display())), Some("/nowhere/at/all".into()));
    let a = s.create(run.clone(), false);
    s.choose(&a.id, 0);
    let done = until(&s, &a.id, |a| a.state == AskState::Answered).await;
    assert_eq!(done.exit_code, Some(127));
    assert!(done.output.contains("Its folder isn't there: /nowhere/at/all"), "{}", done.output);
    assert!(!marker.exists());
}

#[test]
fn a_move_the_user_approved_that_did_not_run_tells_its_agent_why() {
    // Seen 2026-12-11: the agent heard only "answered: Move it", and took the task for moved.
    let mut card = ask(AskKind::Approve, "Move Plan to compute?", &["Move it", "Not now"]);
    card.moving = Some(serde_json::json!({"task": "t1", "to": "compute"}));
    card.state = AskState::Answered;
    card.answer = Some("Move it".into());
    card.output = "Not moved: compute isn't a machine paired zerod to zerod".into();
    let text = Inbox::delivery_text(&card);
    assert!(text.contains("Not moved: compute isn't a machine paired zerod to zerod"), "{text}");
}
