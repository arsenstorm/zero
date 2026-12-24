//! A task whose CLI exits as it starts (2026-12-22: Claude Code refused `--advisor` for its model, four times, and the
//! task sat with "Claude Code isn't running" while its spawner heard nothing): started again where Zero can, else said
//! as failed, with the CLI's own words, to whoever started it.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::{Seen, play, temp_dir};
use serde_json::json;
use zerod::daemon::{Daemon, Options};
use zerod::model::{Attention, Conversation, ItemKind, Provider};
use zerod::session::Transport;

const NO_ADVISOR: &str = "Error: The model \"claude-opus-5-6\" does not support the advisor tool.";
const BROKE: &str = "Error: the stand-in broke as it started";
/// Claude Code's last line on a `--resume` of a conversation it doesn't have (2.1.346).
const NOT_FOUND: &str = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":0,"errors":["No conversation found with session ID: 11111111-2222-4333-8444-555555555555"],"startup_failure_reason":"resume_target_not_found"}"#;

/// Each Claude start: its command line and, for one that lived, what it heard.
type Starts = Arc<Mutex<Vec<(String, Option<Seen>)>>>;

struct World {
    daemon: Arc<Daemon>,
    home: std::path::PathBuf,
    runtime: zerod::daemon::Runtime,
    project: std::path::PathBuf,
    starts: Starts,
}

/// A daemon whose Claude starts each live, or (`dies` says with which line) write that line to the task's stderr.log
/// and exit a moment later without a word, as Claude Code does on an option it refuses (a JSON line: say it on stdout
/// and exit). The line is there before Zero attaches the start: a real process may write it as soon as it runs.
fn world(name: &str, dies: impl Fn(usize, &str) -> Option<&'static str> + Send + Sync + 'static) -> World {
    let home = temp_dir(name);
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let starts: Starts = Arc::default();
    let kept = starts.clone();
    let runtime: zerod::daemon::Runtime = Arc::new(move |_: &Conversation, dir: &Path, argv: &[String]| {
        let argv = argv.join(" ");
        let n = kept.lock().unwrap().len();
        if let Some(line) = dies(n, &argv) {
            kept.lock().unwrap().push((argv, None));
            let (zero_side, runtime_side) = tokio::io::duplex(1 << 16);
            let (read, write) = tokio::io::split(zero_side);
            if !line.starts_with('{') {
                use std::io::Write;
                let mut file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("stderr.log")).unwrap();
                writeln!(file, "{line}").unwrap();
            }
            tokio::spawn(async move {
                let mut runtime_side = runtime_side;
                tokio::time::sleep(Duration::from_millis(50)).await;
                // A JSON line is its last word on stdout, as Claude Code ends a `--resume` it can't make.
                if line.starts_with('{') {
                    use tokio::io::AsyncWriteExt;
                    runtime_side.write_all(format!("{line}\n").as_bytes()).await.unwrap();
                }
            });
            return Ok(Transport::new(read, write));
        }
        let (transport, seen) = play(vec![]);
        kept.lock().unwrap().push((argv, Some(seen)));
        Ok(transport)
    });
    let daemon = Daemon::open(&home, runtime.clone()).unwrap();
    World { daemon, home, runtime, project, starts }
}

impl World {
    fn options(&self) -> Options {
        Options { cwd: Some(self.project.to_str().unwrap().into()), ..Default::default() }
    }

    /// The nth Claude start, once it has happened.
    async fn start(&self, n: usize) -> (String, Option<Seen>) {
        for _ in 0..1000 {
            if let Some(start) = self.starts.lock().unwrap().get(n).cloned() {
                return start;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("start {n} never came: {:?}", self.starts.lock().unwrap().iter().map(|(argv, _)| argv.clone()).collect::<Vec<_>>());
    }

    async fn until(&self, id: &str, test: impl Fn(&Conversation) -> bool) -> Conversation {
        for _ in 0..1000 {
            if let Some(now) = self.daemon.get(id)
                && test(&now)
            {
                return now;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("timed out: {:#?}", self.daemon.get(id));
    }

    /// A Claude task that lives, its first turn ended.
    async fn idle_task(&self, n: usize, prompt: &str) -> (String, Seen) {
        let id = self.daemon.start(Provider::Claude, prompt, self.options()).unwrap();
        let seen = self.start(n).await.1.unwrap();
        seen.said("user", 1).await;
        seen.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok"}));
        self.until(&id, |c| c.attention() == Attention::Idle).await;
        (id, seen)
    }
}

/// Claude Code that refuses `--advisor`, and (its first start having died) has no conversation to resume.
fn refuses_or_forgot(_: usize, argv: &str) -> Option<&'static str> {
    if argv.contains("--advisor") {
        return Some(NO_ADVISOR);
    }
    argv.contains("--resume").then_some(NOT_FOUND)
}

fn notices(conversation: &Conversation) -> Vec<String> {
    (conversation.items.iter())
        .filter_map(|i| match &i.kind {
            ItemKind::Notice { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The words Zero wrote to a live start, message by message.
fn heard(seen: &Seen) -> Vec<String> {
    (seen.all().into_iter().filter(|m| m["type"] == "user"))
        .map(|m| m["message"]["content"].as_str().unwrap_or_default().to_string())
        .collect()
}

async fn hears(seen: &Seen, words: &str) -> String {
    for _ in 0..1000 {
        if let Some(found) = heard(seen).into_iter().find(|m| m.contains(words)) {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it never heard {words:?}: {:?}", heard(seen));
}

#[tokio::test]
async fn a_claude_task_whose_model_takes_no_advisor_starts_again_without_one() {
    let w = world("exits-advisor", refuses_or_forgot);
    let options = Options { model: Some("claude-opus-5-6".into()), advisor: Some("claude-fable-5-2".into()), ..w.options() };
    let id = w.daemon.start(Provider::Claude, "fix the bug", options).unwrap();
    assert!(w.start(0).await.0.contains("--advisor"));
    let (argv, seen) = w.start(2).await;
    assert!(!argv.contains("--advisor"), "{argv}");
    assert!(!argv.contains("You have an advisor"), "its instructions still speak of one: {argv}");
    assert!(argv.contains("claude-opus-5-6"), "not on its model: {argv}");
    assert_eq!(hears(&seen.unwrap(), "fix the bug").await, "fix the bug");
    let now = w.until(&id, |c| c.advisor.is_none() && c.failure.is_none() && c.attention() != Attention::Offline).await;
    let said: Vec<String> = notices(&now).into_iter().filter(|n| n.contains("advisor")).collect();
    assert_eq!(said, ["claude-opus-5-6 has no advisor: Zero runs this task without one."]);
    let prompts = now.items.iter().filter(|i| matches!(&i.kind, ItemKind::User { text, .. } if text == "fix the bug")).count();
    assert_eq!(prompts, 1, "its prompt shows twice: {:#?}", now.items);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(w.starts.lock().unwrap().len(), 3, "started fresh more than once");
}

/// `zero spawn --lead` starts a task of its own: nothing reports its turns to its spawner, but one that never gets to
/// its first is news for it.
#[tokio::test]
async fn a_task_of_its_own_that_dies_as_it_starts_tells_its_spawner_why() {
    let w = world("exits-own", |n, _| (n == 1).then_some(BROKE));
    let (lead, led) = w.idle_task(0, "lead the work").await;
    let options = Options { label: Some("T-1".into()), ..w.options() };
    let task = w.daemon.spawn_as(&lead, Provider::Claude, "fix it", options, true).unwrap();
    let told = hears(&led, "failed").await;
    assert!(told.contains(&format!("T-1 failed: {BROKE}")), "{told}");
    assert!(told.contains(&task), "{told}");
    let row = w.until(&task, |c| c.attention() == Attention::Failed).await;
    assert_eq!(row.failure.unwrap().message, BROKE);
}

#[tokio::test]
async fn a_worker_that_dies_as_it_starts_tells_its_lead_why() {
    let w = world("exits-worker", |n, _| (n == 1).then_some(BROKE));
    let (lead, led) = w.idle_task(0, "lead the work").await;
    let options = Options { label: Some("Fix".into()), ..w.options() };
    let worker = w.daemon.spawn(&lead, Provider::Claude, "fix it", options).unwrap();
    let told = hears(&led, "failed").await;
    assert!(told.contains(&format!("Fix failed: {BROKE}")), "{told}");
    assert_eq!(w.until(&worker, |c| c.attention() == Attention::Failed).await.failure.unwrap().message, BROKE);
}

/// Another task's words for a parked task start it again; one that can't start says so (`zero send` exits non-zero
/// with why), its words kept for when it can.
#[tokio::test]
async fn words_for_a_parked_task_that_cant_start_say_why() {
    let can_start = Arc::new(Mutex::new(false));
    let can = can_start.clone();
    let w = world("exits-send", move |n, _| (n > 0 && !*can.lock().unwrap()).then_some(BROKE));
    let (id, _) = w.idle_task(0, "do the work").await;
    w.daemon.stop(&id).unwrap();
    w.until(&id, |c| c.attention() == Attention::Offline).await;
    let refused = w.daemon.notify_and_start(&id, "zero", "carry on").await;
    let why = refused.expect_err("it said the words went");
    assert!(why.contains(BROKE), "{why}");
    *can_start.lock().unwrap() = true;
    let sent = w.daemon.notify_and_start(&id, "zero", "and this").await;
    assert_eq!(sent, Ok(None));
    let seen = w.starts.lock().unwrap().last().and_then(|(_, seen)| seen.clone()).expect("the start that took them");
    let words = hears(&seen, "and this").await;
    assert!(words.contains("carry on"), "the words it couldn't take then were lost: {words}");
}

/// A task from before Zero knew its model takes no advisor (2026-12-22's), parked: another task's words start it again
/// without one, and it hears them. On several threads, where Zero's two ways back could race.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn words_for_a_parked_task_whose_model_takes_no_advisor_start_it_without_one() {
    let refuses = Arc::new(Mutex::new(false));
    let refusing = refuses.clone();
    let w = world("exits-send-advisor", move |_, argv| (*refusing.lock().unwrap() && argv.contains("--advisor")).then_some(NO_ADVISOR));
    let options = Options { model: Some("claude-opus-5-6".into()), advisor: Some("claude-fable-5-2".into()), ..w.options() };
    let id = w.daemon.start(Provider::Claude, "do the work", options).unwrap();
    let first = w.start(0).await.1.unwrap();
    first.said("user", 1).await;
    first.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok"}));
    w.until(&id, |c| c.attention() == Attention::Idle).await;
    w.daemon.stop(&id).unwrap();
    w.until(&id, |c| c.attention() == Attention::Offline).await;
    *refuses.lock().unwrap() = true;
    assert_eq!(w.daemon.notify_and_start(&id, "zero", "carry on").await, Ok(None));
    let seen = w.starts.lock().unwrap().last().and_then(|(argv, seen)| seen.clone().filter(|_| !argv.contains("--advisor")));
    hears(&seen.expect("started again without the advisor"), "carry on").await;
    let now = w.until(&id, |c| c.advisor.is_none() && c.failure.is_none()).await;
    assert_eq!(notices(&now).iter().filter(|n| n.contains("has no advisor")).count(), 1, "{:?}", notices(&now));
}

/// Claude Code said a model takes no advisor: kept, by model, across restarts. A later task on it starts without one
/// at once, no failed start first, and the models zerod lists say so (`advisor: false`) for the page to grey it out.
#[tokio::test]
async fn a_model_that_took_no_advisor_starts_its_later_tasks_without_one() {
    let w = world("exits-advisor-kept", refuses_or_forgot);
    let options = || Options { model: Some("claude-opus-5-6".into()), advisor: Some("claude-fable-5-2".into()), ..w.options() };
    let first = w.daemon.start(Provider::Claude, "fix the bug", options()).unwrap();
    w.start(2).await;
    w.until(&first, |c| c.advisor.is_none() && c.failure.is_none()).await;
    let listed = w.daemon.with_advisor(json!([{"value": "claude-opus-5-6"}, {"value": "claude-opus-5-5"}]));
    assert_eq!(listed, json!([{"value": "claude-opus-5-6", "advisor": false}, {"value": "claude-opus-5-5"}]));
    // The user's own models (Settings › Models) by their id, as Opus 5.6 came.
    let own = w.daemon.with_advisor(json!([{"cli": "claude", "id": "claude-opus-5-6", "name": "Opus 5.6"}]));
    assert_eq!(own[0]["advisor"], false);
    let again = Daemon::open(&w.home, w.runtime.clone()).unwrap();
    let second = again.start(Provider::Claude, "and this", options()).unwrap();
    let (argv, seen) = w.start(3).await;
    assert!(!argv.contains("--advisor"), "{argv}");
    hears(&seen.expect("it started"), "and this").await;
    assert_eq!(again.get(&second).unwrap().advisor, None);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(w.starts.lock().unwrap().len(), 4, "a failed start first");
}

/// The task of 2026-12-22 itself: its first start died before Claude Code kept anything of it, so there is no
/// conversation to resume (`--resume` of it fails). Words for it start it fresh, its first message again, then theirs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn words_for_a_task_whose_first_start_died_start_it_fresh() {
    let can_start = Arc::new(Mutex::new(false));
    let can = can_start.clone();
    let w = world("exits-never-begun", move |_, argv| match *can.lock().unwrap() {
        false => Some(BROKE),
        true => argv.contains("--resume").then_some(NOT_FOUND),
    });
    let id = w.daemon.start(Provider::Claude, "do the work", w.options()).unwrap();
    w.until(&id, |c| c.attention() == Attention::Failed).await;
    *can_start.lock().unwrap() = true;
    assert_eq!(w.daemon.notify_and_start(&id, "zero", "carry on").await, Ok(None));
    let (argv, seen) = w.starts.lock().unwrap().last().cloned().unwrap();
    assert!(!argv.contains("--resume"), "resumed a conversation Claude Code never had: {argv}");
    let seen = seen.unwrap();
    assert_eq!(hears(&seen, "do the work").await, "do the work");
    seen.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok"}));
    hears(&seen, "carry on").await;
    let now = w
        .until(&id, |c| {
            c.failure.is_none() && c.items.iter().any(|i| matches!(&i.kind, ItemKind::User { text, .. } if text.contains("carry on")))
        })
        .await;
    let prompts = now.items.iter().filter(|i| matches!(&i.kind, ItemKind::User { text, .. } if text == "do the work")).count();
    assert_eq!(prompts, 1, "{:#?}", now.items);
}

/// `zero send` to a parked task its words already started: it waits on that start, which may yet fail (here a
/// `--resume` of a conversation Claude Code never had, which then starts fresh), rather than taking a process that is
/// only starting as one that took the words (CI, 2026-12-23: it said they went while the start was still failing).
#[tokio::test]
async fn words_for_a_task_already_starting_wait_on_that_start() {
    let can_start = Arc::new(Mutex::new(false));
    let can = can_start.clone();
    let w = world("exits-already-starting", move |_, argv| match *can.lock().unwrap() {
        false => Some(BROKE),
        true => argv.contains("--resume").then_some(NOT_FOUND),
    });
    let id = w.daemon.start(Provider::Claude, "do the work", w.options()).unwrap();
    w.until(&id, |c| c.attention() == Attention::Failed).await;
    *can_start.lock().unwrap() = true;
    w.daemon.notify_from(&id, "lead", "first").unwrap();
    // Its `--resume`, attached, its answer yet to come.
    assert!(w.start(1).await.0.contains("--resume"));
    assert_eq!(w.daemon.notify_and_start(&id, "zero", "carry on").await, Ok(None));
    let (argv, seen) = w.starts.lock().unwrap().last().cloned().unwrap();
    assert!(!argv.contains("--resume"), "it said the words went while its start was failing: {argv}");
    assert_eq!(hears(&seen.expect("the fresh start"), "do the work").await, "do the work");
}

/// The incident's whole shape: a task its lead or spawner started, on a model that takes no advisor. Its way back
/// (refused, then a `--resume` Claude Code can't make, then a fresh start) says nothing to them on the way; only that
/// fresh start's own end, once, if it too dies.
async fn started_by_another(own: bool, fresh_dies: bool) {
    let w =
        world(
            &format!("exits-incident-{own}-{fresh_dies}"),
            move |n, argv| if n == 3 && fresh_dies { Some(BROKE) } else { refuses_or_forgot(n, argv) },
        );
    let (lead, led) = w.idle_task(0, "lead the work").await;
    let options = Options {
        label: Some("T-1".into()),
        model: Some("claude-opus-5-6".into()),
        advisor: Some("claude-fable-5-2".into()),
        ..w.options()
    };
    let task = match own {
        true => w.daemon.spawn_as(&lead, Provider::Claude, "fix it", options, true),
        false => w.daemon.spawn(&lead, Provider::Claude, "fix it", options),
    }
    .unwrap();
    let (argv, seen) = w.start(3).await;
    assert!(!argv.contains("--advisor") && !argv.contains("--resume"), "{argv}");
    let told = || heard(&led).into_iter().filter(|m| m.contains("T-1")).collect::<Vec<_>>();
    if fresh_dies {
        hears(&led, BROKE).await;
        w.until(&task, |c| c.attention() == Attention::Failed).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        // One text for its failure, whichever of Zero's paths saw the end first (CI, 618eab5f).
        assert_eq!(w.daemon.get(&task).unwrap().failure.unwrap().message, BROKE);
        let told = told();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains(&format!("T-1 failed: {BROKE}")), "{told:?}");
        return;
    }
    hears(&seen.unwrap(), "fix it").await;
    let now = w.until(&task, |c| c.failure.is_none() && c.attention() != Attention::Offline).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(told(), Vec::<String>::new());
    assert!(!notices(&now).iter().any(|n| n.contains("No conversation found")), "{:?}", notices(&now));
    assert_eq!(now.error, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_of_its_own_on_a_model_without_an_advisor_starts_and_its_spawner_hears_nothing() {
    started_by_another(true, false).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_of_its_own_whose_fresh_start_dies_too_tells_its_spawner_once() {
    started_by_another(true, true).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_worker_on_a_model_without_an_advisor_starts_and_its_lead_hears_nothing() {
    started_by_another(false, false).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_worker_whose_fresh_start_dies_too_tells_its_lead_once() {
    started_by_another(false, true).await
}
