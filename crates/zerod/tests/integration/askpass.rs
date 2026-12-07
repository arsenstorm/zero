//! A run's `sudo` asks the user for its password on the run's card (Inbox::askpass): the answer goes to sudo's helper
//! alone, never into its ask, its output, the inbox's log or the runs folder. Only zerod's helper program, started by
//! sudo under that run, is answered: a run's own command calling the helper, or asking with its token, gets nothing.
//! No test can run sudo, so xargs stands in for it here (Inbox::stand_in_for_sudo): a program that starts the helper
//! and reads its answer, as sudo does.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;
use zerod::ask::{AgentIdentity, Ask, AskKind, AskState};

use crate::common::temp_dir;
use crate::server::{Client, Harness, harness_logged};

const SECRET: &str = "hunter2-not-for-logs";

/// The helper started as sudo starts it, by the stand-in.
const AS_SUDO: &str = "printf 'Password:\\n' | /usr/bin/xargs \"$SUDO_ASKPASS\"";

/// Waits up to thirty seconds: a run starts through the login shell, slow on a busy machine.
async fn until(h: &Harness, id: &str, test: impl Fn(&Ask) -> bool) -> Ask {
    for _ in 0..3000 {
        if let Some(ask) = h.inbox.ask(id)
            && test(&ask)
        {
            return ask;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out: {:#?}", h.inbox.ask(id));
}

/// `command` run as the user picked Run, with zerod's own askpass helper; the inbox logs to `log`.
async fn running(name: &str, command: &str) -> (Harness, Client, String, PathBuf) {
    let log = temp_dir(&format!("{name}-log")).join("asks.jsonl");
    let h = harness_logged(name, Some(log.clone())).await;
    h.inbox.configure(Duration::from_millis(50), 3600);
    h.inbox.askpass_via(env!("CARGO_BIN_EXE_zerod").into(), h.socket.clone());
    h.inbox.stand_in_for_sudo("/usr/bin/xargs".into(), false);
    let agent = AgentIdentity { name: "agent".into(), ..Default::default() };
    let mut run = Ask::new(AskKind::Run, "Admin", agent, 3600);
    run.options = vec!["Run".into(), "Decline".into()];
    run.command = Some(command.into());
    run.cwd = Some("/tmp".into());
    let id = h.inbox.create(run, false).id;
    h.inbox.choose(&id, 0);
    let client = Client::connect(&h.socket).await;
    (h, client, id, log)
}

/// Every file under `dir`, read as text.
fn all_text(dir: &Path) -> String {
    let mut text = String::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            text += &all_text(&path);
        } else {
            text += &String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default());
        }
    }
    text
}

#[tokio::test]
async fn sudo_gets_the_password_typed_on_its_card_and_nothing_keeps_it() {
    // The secret is never in the command either: the run compares it reversed.
    let reversed: String = SECRET.chars().rev().collect();
    let command = format!("command -v sudo; pw=$({AS_SUDO}) && [ \"$(printf %s \"$pw\" | rev)\" = '{reversed}' ] && echo matched");
    let (h, mut client, id, log) = running("askpass-answer", &command).await;
    // In zerod's own words, never sudo's prompt (which a command sets); this build has no hardened runtime, and says so.
    let asking = until(&h, &id, |a| a.askpass.is_some()).await.askpass.unwrap();
    assert!(asking.starts_with("sudo on ") && !asking.contains("Password:"), "{asking}");
    assert!(asking.contains("runs as an administrator, and could keep the password."), "{asking}");
    assert!(asking.contains("hardened runtime"), "{asking}");
    let given = client.call(json!({"op": "runPassword", "ask": id, "text": SECRET})).await;
    assert_eq!(given["ok"], true, "{given}");

    let ended = until(&h, &id, |a| a.state == AskState::Answered).await;
    assert_eq!(ended.exit_code, Some(0), "{}", ended.output);
    assert!(ended.output.contains("matched"), "{}", ended.output);
    // `sudo` is the wrapper that asks through the helper (sudo -A), not /usr/bin/sudo straight.
    let sudo = ended.output.lines().next().unwrap_or("");
    assert!(sudo.ends_with("/sudo") && sudo != "/usr/bin/sudo", "{sudo}");
    assert_eq!(ended.askpass, None);
    assert!(!serde_json::to_string(&ended).unwrap().contains(SECRET));
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(!logged.contains(SECRET) && logged.contains(&id));
    assert!(!all_text(&log.with_file_name("runs")).contains(SECRET));
}

#[tokio::test]
async fn the_helper_called_by_the_runs_own_command_is_refused() {
    // Its parent is the run's shell, not sudo: no field, and the helper gets nothing.
    let (h, _client, id, _) = running("askpass-not-sudo", "\"$SUDO_ASKPASS\" 'Password:'; echo \"helper exited $?\"").await;
    let ended = until(&h, &id, |a| a.state == AskState::Answered).await;
    assert!(ended.output.contains("helper exited 1"), "{}", ended.output);
    assert!(ended.output.contains("only sudo"), "{}", ended.output);
    assert_eq!(ended.askpass, None);
}

#[tokio::test]
async fn cancelling_the_password_fails_the_helper() {
    let (h, mut client, id, _) = running("askpass-cancel", &format!("{AS_SUDO}; echo \"helper exited $?\"")).await;
    until(&h, &id, |a| a.askpass.is_some()).await;
    let cancelled = client.call(json!({"op": "runPassword", "ask": id})).await;
    assert_eq!(cancelled["ok"], true, "{cancelled}");
    let ended = until(&h, &id, |a| a.state == AskState::Answered).await;
    assert!(ended.output.contains("The user cancelled") && !ended.output.contains("helper exited 0"), "{}", ended.output);
    assert_eq!(ended.askpass, None);
}

#[tokio::test]
async fn a_stopped_run_takes_its_password_field_away() {
    let (h, _client, id, _) = running("askpass-stopped", &format!("{AS_SUDO}; sleep 30")).await;
    until(&h, &id, |a| a.askpass.is_some()).await;
    h.inbox.cancel_run(&id);
    let ended = until(&h, &id, |a| a.state == AskState::Answered).await;
    assert_eq!(ended.askpass, None);
    assert_eq!(ended.status.as_deref(), Some("stopped"));
}

#[tokio::test]
async fn the_token_alone_gets_nothing_and_none_once_its_run_ends() {
    // Whoever reads the run's environment has its token; asking with it isn't being sudo's helper.
    let (h, mut client, id, _) = running("askpass-token", "printf '%s\\n' \"$ZERO_ASKPASS_TOKEN\"; sleep 30").await;
    let token = until(&h, &id, |a| a.output.trim().len() == 64).await.output.trim().to_string();
    let refused = client.call(json!({"op": "askpass", "args": {"token": token}})).await;
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(h.inbox.ask(&id).unwrap().askpass, None);
    h.inbox.cancel_run(&id);
    until(&h, &id, |a| a.state == AskState::Answered).await;
    for token in [token.as_str(), "not-a-token"] {
        let refused = client.call(json!({"op": "askpass", "args": {"token": token}})).await;
        assert_eq!(refused["ok"], false, "{refused}");
    }
}
