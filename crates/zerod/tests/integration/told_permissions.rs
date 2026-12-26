//! Each agent is told the permissions its task runs at, so it neither asks for what it can do itself nor tries what its
//! sandbox refuses: a Full access lead once sent the user commands its Unrestricted workers' sandbox refused (the user's
//! session services), though its own shell had no sandbox.

use std::sync::{Arc, Mutex};

use crate::common::{Seen, fixture, play, temp_dir};
use zerod::adapter::{HEAVY, INSTRUCTIONS, instructions, permissions_note};
use zerod::daemon::{Daemon, Options, Runtime};
use zerod::model::{Conversation, Permissions, Provider};

const LINUX: bool = cfg!(target_os = "linux");

#[test]
fn each_mode_says_what_the_agent_may_run_itself_and_where_the_rest_goes() {
    let full = permissions_note(Permissions::Full, false, LINUX);
    assert!(full.contains("Full access") && full.contains("no sandbox") && full.contains("yourself"), "{full}");
    assert!(full.contains("worker's sandbox refuses"), "a lead runs what its workers can't: {full}");

    let linux = permissions_note(Permissions::Unrestricted, true, true);
    assert!(linux.contains("without asking") && linux.contains("systemd --user") && linux.contains("session bus"), "{linux}");
    assert!(linux.contains("your lead") && linux.contains("zero run"), "where such a command goes: {linux}");
    let mac = permissions_note(Permissions::Unrestricted, true, false);
    assert!(mac.contains("launchctl") && !mac.contains("systemd"), "{mac}");
    // Off the standalone no profile is armed: Unrestricted then runs as the user, as Full does.
    let bare = permissions_note(Permissions::Unrestricted, false, LINUX);
    assert!(bare.contains("no sandbox") && bare.contains("yourself") && !bare.contains("hides"), "{bare}");

    let auto = permissions_note(Permissions::Auto, false, LINUX);
    assert!(auto.contains("Auto") && auto.contains("judges unsafe") && !auto.contains("no sandbox"), "{auto}");
    let held = permissions_note(Permissions::Auto, true, true);
    assert!(held.contains("writes only where") && held.contains("systemd --user") && held.contains("your lead"), "{held}");

    for permissions in [Permissions::Auto, Permissions::Unrestricted, Permissions::Full] {
        for (sandboxed, linux) in [(false, false), (false, true), (true, false), (true, true)] {
            let note = permissions_note(permissions, sandboxed, linux);
            assert!(note.split_whitespace().count() < 60, "every agent's prompt carries it: {note}");
            assert!(!note.contains("Arsen") && !note.contains("compute"), "no one's specifics: {note}");
        }
    }
}

type Started = Arc<Mutex<Vec<(Vec<String>, Seen)>>>;

fn runtime(started: Started) -> Runtime {
    Arc::new(move |conversation: &Conversation, _: &std::path::Path, argv: &[String]| {
        let script = if conversation.provider == Provider::Codex { fixture("codex-command") } else { vec![] };
        let (transport, seen) = play(script);
        started.lock().unwrap().push((argv.to_vec(), seen));
        Ok(transport)
    })
}

#[tokio::test]
async fn claude_and_codex_are_told_their_tasks_permissions() {
    let home = temp_dir("told-permissions");
    let started: Started = Default::default();
    let daemon = Daemon::open(&home, runtime(started.clone())).unwrap();
    std::fs::write(home.join("settings.json"), r#"{"plainAnswers": false}"#).unwrap();
    let start = |provider: Provider| {
        let options = Options { cwd: Some(home.to_str().unwrap().into()), permissions: Some(Permissions::Full), ..Default::default() };
        daemon.start(provider, "hi", options).unwrap();
        started.lock().unwrap().last().cloned().unwrap()
    };
    let told = format!("{INSTRUCTIONS} {HEAVY}{}", permissions_note(Permissions::Full, false, LINUX));
    assert_eq!(HEAVY.contains("`zero heavy -- command`"), zerod::own::STANDALONE, "only the standalone's zero has heavy");
    assert_eq!(HEAVY.contains("`zero server start NAME -- command`"), zerod::own::STANDALONE, "and zero server");
    assert_eq!(instructions(false, Permissions::Full), told);

    let (argv, _) = start(Provider::Claude);
    let at = argv.iter().position(|a| a == "--append-system-prompt").unwrap();
    assert_eq!(argv[at + 1], told, "Claude's appended system prompt");

    let (_, seen) = start(Provider::Codex);
    let thread = seen.said("thread/start", 1).await.remove(0);
    assert_eq!(thread["params"]["developerInstructions"], told.as_str(), "Codex's developer instructions");
}
