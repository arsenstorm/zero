//! Whether the model has a message of the user's, as its CLI says: written to the CLI, received (the provider's own
//! word, with the time), or lost (the process ended first). Each an observation, never an inference; a process that
//! says nothing of it (an older CLI, one started before this zerod) gives its messages no state at all.

use std::path::Path;

use crate::common::{fixture, play, temp_dir};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use zerod::core::Core;
use zerod::model::{Change, Conversation, Delivery, ItemKind, Provider};
use zerod::session::{Session, replay_entry};

/// Each message of the user's: its words and what's known of its delivery.
fn users(conversation: &Conversation) -> Vec<(String, Option<Delivery>)> {
    conversation
        .items
        .iter()
        .filter_map(|i| match &i.kind {
            ItemKind::User { text, delivery, .. } => Some((text.clone(), delivery.clone())),
            _ => None,
        })
        .collect()
}

fn core(provider: Provider, entries: &[Value]) -> Core {
    let mut core = Core::new(Conversation::new("s1", provider, "/work/project"));
    for entry in entries {
        replay_entry(&mut core, entry)
    }
    core
}

fn said(uuid: &str, text: &str, at: i64) -> Value {
    json!({"out": {"type": "user", "uuid": uuid, "message": {"role": "user", "content": text}}, "at": at})
}

fn echo(uuid: &str, text: &str, at: i64) -> Value {
    json!({"in": {"type": "user", "isReplay": true, "uuid": uuid, "parent_tool_use_id": null, "message": {"role": "user", "content": text}}, "at": at})
}

const ECHOES: fn(i64) -> Value = |at| json!({"echoes": true, "at": at});

fn written(at: i64) -> Option<Delivery> {
    Some(Delivery { written: at, received: None, lost: None })
}

/// A transcript kept in `dir` for a Claude task, as zerod would have written it.
fn kept(dir: &Path, entries: &[Value]) {
    let (events, _) = broadcast::channel(16);
    drop(Session::new(Conversation::new("s1", Provider::Claude, "/work/project"), Some(dir.into()), events).unwrap());
    let lines: String = entries.iter().map(|e| format!("{e}\n")).collect();
    std::fs::write(dir.join("transcript.jsonl"), lines).unwrap();
}

fn loaded(dir: &Path) -> Conversation {
    let (events, _) = broadcast::channel(16);
    Session::load(dir, events).unwrap().snapshot()
}

#[test]
fn claude_is_started_to_echo_each_message_and_every_line_zero_writes_carries_its_own_id() {
    let conversation = Conversation::new("s1", Provider::Claude, "/work/project");
    let command = zerod::claude::command(&conversation, false, None, None, false).join(" ");
    assert!(command.contains("--replay-user-messages"), "{command}");
    let (one, two) = (zerod::claude::user_message("hi", &[]), zerod::claude::user_message("hi", &[]));
    let id = one["uuid"].as_str().expect("an id on the line");
    assert_eq!(id.len(), 36);
    assert_ne!(one["uuid"], two["uuid"], "a fresh one each time, never reused");
}

#[test]
fn a_message_sent_mid_command_is_received_when_claude_echoes_it_and_the_echo_adds_nothing() {
    // Recorded from Claude Code 2.1.330 on Haiku with --replay-user-messages: "Also say the word PEAR." written 5 s into
    // an 8-second command, echoed with the command's result. Hook lines left out, the init cut to what Zero reads.
    let mut entries = vec![ECHOES(1795695006700)];
    entries.extend(fixture("claude-replay"));
    let core = core(Provider::Claude, &entries);
    let messages = users(core.conversation());
    assert_eq!(messages.len(), 2, "the echoes are no messages of their own: {messages:?}");
    assert_eq!(messages[0].1, Some(Delivery { written: 1795695006748, received: Some(1795695008249), lost: None }));
    assert_eq!(messages[1].0, "Also say the word PEAR.");
    assert_eq!(messages[1].1, Some(Delivery { written: 1795695011753, received: Some(1795695016839), lost: None }));
}

#[test]
fn a_process_that_doesnt_echo_gives_its_messages_no_state_not_in_queue_for_good_nor_lost() {
    // Started before this zerod (carried over a restart) or by an older CLI: no marker in the transcript.
    let mut core = core(Provider::Claude, &[said("u1", "build it", 100)]);
    assert_eq!(users(core.conversation())[0].1, None);
    core.offline();
    assert_eq!(users(core.conversation())[0].1, None, "never lost");
}

#[test]
fn the_echo_of_zeros_own_hidden_line_marks_nothing() {
    let carry_on = zerod::daemon::CARRY_ON;
    let core =
        core(Provider::Claude, &[ECHOES(1), said("hidden", carry_on, 10), said("mine", "and tests", 20), echo("hidden", carry_on, 30)]);
    assert_eq!(users(core.conversation()), vec![("and tests".to_string(), written(20))], "no item for Zero's line, nor received for it");
}

#[test]
fn a_message_written_but_not_received_when_the_process_ends_is_lost() {
    // An account switched at its limit: its process taken offline, then Zero's own changes for the switch.
    let dir = temp_dir("lifecycle-switch");
    kept(
        &dir,
        &[
            ECHOES(1),
            said("u1", "build it", 10),
            echo("u1", "build it", 11),
            said("u2", "and tests", 20),
            json!({"offline": true, "at": 30}),
            json!({"change": {"type": "signedIn", "signin": "other"}, "at": 31}),
            json!({"change": {"type": "status", "status": "offline", "turn": null, "error": null}, "at": 31}),
        ],
    );
    let messages = users(&loaded(&dir));
    assert_eq!(messages[0].1, Some(Delivery { written: 10, received: Some(11), lost: None }), "received stays received");
    assert_eq!(messages[1].1, Some(Delivery { written: 20, received: None, lost: Some(30) }), "kept across a reload");
}

#[test]
fn a_provider_hand_off_leaves_a_waiting_message_lost() {
    let core = core(
        Provider::Claude,
        &[
            ECHOES(1),
            said("u1", "build it", 10),
            json!({"offline": true, "at": 30}),
            json!({"change": {"type": "switched", "provider": "codex", "model": null, "effort": null}, "at": 31}),
        ],
    );
    assert_eq!(users(core.conversation())[0].1, Some(Delivery { written: 10, received: None, lost: Some(30) }));
}

#[test]
fn a_restart_whose_hand_over_succeeds_keeps_the_message_waiting_until_its_echo() {
    // The new zerod replays the transcript with the process still running (Session::adopt): nothing ended.
    let mut core = core(Provider::Claude, &[ECHOES(1), said("u1", "build it", 10)]);
    assert_eq!(users(core.conversation())[0].1, written(10));
    replay_entry(&mut core, &echo("u1", "build it", 40));
    assert_eq!(users(core.conversation())[0].1, Some(Delivery { written: 10, received: Some(40), lost: None }));
}

#[test]
fn a_restart_whose_hand_over_fails_loses_the_waiting_message_and_says_so_after_the_next_process() {
    // The process was stopped without an offline line (the new zerod couldn't take it over): lost on load, and still
    // lost once a new process has written to the same transcript.
    let dir = temp_dir("lifecycle-failed-handover");
    let first = [ECHOES(1), said("u1", "build it", 10)];
    kept(&dir, &first);
    assert_eq!(users(&loaded(&dir))[0].1.as_ref().and_then(|d| d.lost), Some(10));
    let mut both = first.to_vec();
    both.extend([ECHOES(50), said("u2", "carry on, please", 60), echo("u2", "carry on, please", 61)]);
    kept(&dir, &both);
    let messages = users(&loaded(&dir));
    assert_eq!(messages[0].1, Some(Delivery { written: 10, received: None, lost: Some(50) }));
    assert_eq!(messages[1].1, Some(Delivery { written: 60, received: Some(61), lost: None }));
}

#[tokio::test]
async fn a_claude_process_zero_starts_is_marked_as_echoing_and_its_first_message_waits_for_the_echo() {
    let dir = temp_dir("lifecycle-live");
    let (events, _) = broadcast::channel(64);
    let session = Session::new(Conversation::new("s1", Provider::Claude, "/work/project"), Some(dir.clone()), events).unwrap();
    let (transport, seen) = play(vec![]);
    session.start(transport, zerod::session::Message::text("build it"), Default::default()).await.unwrap();
    let line = &seen.said("user", 1).await[0];
    let delivery = users(&session.snapshot())[0].1.clone().expect("written to an echoing process");
    assert_eq!((delivery.received, delivery.lost), (None, None));
    seen.say(json!({"type": "user", "isReplay": true, "uuid": line["uuid"], "message": {"role": "user", "content": "build it"}}));
    for _ in 0..200 {
        if users(&session.snapshot())[0].1.as_ref().is_some_and(|d| d.received.is_some()) {
            assert_eq!(users(&session.snapshot()).len(), 1);
            let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap();
            let lines: Vec<Value> = transcript.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
            assert!(lines.iter().any(|l| l["echoes"] == true), "the marker, for a reload and the next zerod");
            let kept = lines.iter().find(|l| l["in"]["isReplay"] == true).unwrap();
            assert_eq!(
                kept["in"],
                json!({"type": "user", "isReplay": true, "uuid": line["uuid"]}),
                "the echo's id, not its copy of the words"
            );
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("never received: {:?}", users(&session.snapshot()));
}

#[test]
fn codex_names_the_message_it_gives_the_model_by_the_id_zero_sent_it_with() {
    let steer = |id: &str| json!({"out": {"id": 7, "method": "turn/steer", "params": {"threadId": "t", "expectedTurnId": "r", "clientUserMessageId": id, "input": []}}, "at": 10});
    let item = |method: &str, client: Value, at: i64| json!({"in": {"method": method, "params": {"threadId": "t", "turnId": "r", "item": {"type": "userMessage", "id": "i1", "clientId": client, "content": [{"type": "text", "text": "and tests"}]}}}, "at": at});
    let core = core(Provider::Codex, &[steer("c1"), item("item/started", json!("c1"), 36), item("item/completed", json!("c1"), 37)]);
    assert_eq!(users(core.conversation()), vec![("and tests".into(), Some(Delivery { written: 10, received: Some(36), lost: None }))]);
    // An older Codex gives no id back: no state.
    let core = self::core(Provider::Codex, &[steer("c1"), item("item/started", Value::Null, 36)]);
    assert_eq!(users(core.conversation())[0].1, None);
}

/// A Codex process whose first turn's message came back with the id Zero gave it: it names each message it receives.
fn codex_echoing() -> Vec<Value> {
    vec![
        json!({"out": {"id": 1, "method": "turn/start", "params": {"threadId": "t", "clientUserMessageId": "c0", "input": [{"type": "text", "text": "build it", "text_elements": []}]}}, "at": 1}),
        json!({"in": {"method": "turn/started", "params": {"threadId": "t", "turn": {"id": "r"}}}, "at": 2}),
        json!({"in": {"method": "item/started", "params": {"threadId": "t", "turnId": "r", "item": {"type": "userMessage", "id": "i0", "clientId": "c0", "content": [{"type": "text", "text": "build it"}]}}}, "at": 3}),
        json!({"out": {"id": 2, "method": "turn/steer", "params": {"threadId": "t", "expectedTurnId": "r", "clientUserMessageId": "c1", "input": [{"type": "text", "text": "and tests", "text_elements": []}]}}, "at": 10}),
    ]
}

#[test]
fn a_steer_waits_in_codex_where_it_was_written_and_its_item_is_the_same_message_when_it_arrives() {
    let mut entries = codex_echoing();
    let steer_text = |at: i64, method: &str| json!({"in": {"method": method, "params": {"threadId": "t", "turnId": "r", "item": {"type": "userMessage", "id": "i1", "clientId": "c1", "content": [{"type": "text", "text": "and tests"}]}}}, "at": at});
    let waiting = core(Provider::Codex, &entries);
    assert_eq!(users(waiting.conversation())[1], ("and tests".into(), written(10)), "in Codex's queue");
    entries.extend([steer_text(36, "item/started"), steer_text(37, "item/completed")]);
    let core = core(Provider::Codex, &entries);
    let messages = users(core.conversation());
    assert_eq!(messages.len(), 2, "one item for the steer: {messages:?}");
    assert_eq!(messages[1].1, Some(Delivery { written: 10, received: Some(36), lost: None }));
}

#[test]
fn a_steer_codex_refuses_is_lost_at_once_and_waits_for_nothing() {
    // The turn ended between Zero reading it and writing the steer, say: Codex's error is its word it didn't take it.
    let mut entries = codex_echoing();
    entries.push(json!({"in": {"id": 2, "error": {"code": -32600, "message": "no active turn"}}, "at": 11}));
    let core = core(Provider::Codex, &entries);
    assert_eq!(users(core.conversation())[1].1, Some(Delivery { written: 10, received: None, lost: Some(11) }));
}

fn interrupted(turn: &str) -> Value {
    json!({"method": "turn/completed", "params": {"threadId": "t", "turn": {"id": turn, "status": "interrupted"}}})
}

fn steered(client: &str, text: &str, at: i64) -> Value {
    json!({"out": {"id": at, "method": "turn/steer", "params": {"threadId": "t", "expectedTurnId": "r", "clientUserMessageId": client, "input": [{"type": "text", "text": text, "text_elements": []}]}}, "at": at})
}

fn given(client: &str, text: &str, turn: &str) -> Value {
    json!({"method": "item/started", "params": {"threadId": "t", "turnId": turn, "item": {"type": "userMessage", "id": format!("i-{client}"), "clientId": client, "content": [{"type": "text", "text": text}]}}})
}

#[test]
fn a_steer_waiting_when_codex_is_stopped_starts_the_next_turn_as_the_same_message() {
    // Probed on Codex 0.160.1: an interrupt drops a steer still waiting (codex_intr.py); a turn/start under the steer's
    // own id then gives the model it, its userMessage item naming that id (codex_again.py). Claude Code does as much.
    let mut core = core(Provider::Codex, &codex_echoing());
    core.at(20);
    let effects = core.receive(&interrupted("r"));
    assert_eq!(users(core.conversation())[1].1, written(10), "still waiting, not lost");
    assert!(core.conversation().users_message_waiting(), "what the app says at Stop: it starts the next turn");
    let [again] = effects.replies.as_slice() else { panic!("one line back: {:?}", effects.replies) };
    assert_eq!(again["method"], "turn/start");
    assert_eq!((&again["params"]["threadId"], &again["params"]["clientUserMessageId"]), (&json!("t"), &json!("c1")));
    assert_eq!(again["params"]["input"][0]["text"], "and tests");
    core.at(21);
    core.sent(again);
    core.at(22);
    core.receive(&json!({"method": "turn/started", "params": {"threadId": "t", "turn": {"id": "r2"}}}));
    core.at(23);
    core.receive(&given("c1", "and tests", "r2"));
    let messages = users(core.conversation());
    assert_eq!(messages.len(), 2, "the same message, not a second one: {messages:?}");
    assert_eq!(messages[1].1, Some(Delivery { written: 10, received: Some(23), lost: None }));
    assert!(!core.conversation().users_message_waiting());
}

#[test]
fn two_steers_waiting_at_a_stop_start_the_next_turn_and_steer_it_in_order() {
    let mut entries = codex_echoing();
    entries.push(steered("c2", "and docs", 11));
    let mut core = core(Provider::Codex, &entries);
    core.at(20);
    let effects = core.receive(&interrupted("r"));
    let ids: Vec<_> = effects.replies.iter().map(|r| (r["method"].clone(), r["params"]["clientUserMessageId"].clone())).collect();
    assert_eq!(ids, vec![(json!("turn/start"), json!("c1"))], "one turn at a time");
    core.sent(&effects.replies[0]);
    let effects = core.receive(&json!({"method": "turn/started", "params": {"threadId": "t", "turn": {"id": "r2"}}}));
    let [steer] = effects.replies.as_slice() else { panic!("the second steers the new turn: {:?}", effects.replies) };
    assert_eq!(
        (&steer["method"], &steer["params"]["expectedTurnId"], &steer["params"]["clientUserMessageId"]),
        (&json!("turn/steer"), &json!("r2"), &json!("c2"))
    );
    core.sent(steer);
    assert_eq!(users(core.conversation()).len(), 3, "no item made again for it");
    core.at(30);
    core.receive(&given("c1", "and tests", "r2"));
    core.receive(&given("c2", "and docs", "r2"));
    let messages = users(core.conversation());
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert_eq!(messages[2].1, Some(Delivery { written: 11, received: Some(30), lost: None }));
}

#[test]
fn a_steer_codex_refuses_to_start_again_is_lost() {
    let mut core = core(Provider::Codex, &codex_echoing());
    core.at(20);
    let effects = core.receive(&interrupted("r"));
    core.sent(&effects.replies[0]);
    core.at(21);
    core.receive(&json!({"id": effects.replies[0]["id"], "error": {"code": -32600, "message": "no"}}));
    assert_eq!(users(core.conversation())[1].1, Some(Delivery { written: 10, received: None, lost: Some(21) }));
}

#[test]
fn a_steer_lost_is_never_given_again_at_a_later_stop() {
    // Refused as it was written: a stop afterwards gives nothing again.
    let mut entries = codex_echoing();
    entries.push(json!({"in": {"id": 2, "error": {"code": -32600, "message": "no active turn"}}, "at": 11}));
    let mut core = core(Provider::Codex, &entries);
    assert!(core.receive(&interrupted("r")).replies.is_empty(), "lost stays lost");
    // Refused when given again: the next stop gives nothing again either.
    let mut core = self::core(Provider::Codex, &codex_echoing());
    let again = core.receive(&interrupted("r")).replies.remove(0);
    core.sent(&again);
    core.receive(&json!({"id": again["id"], "error": {"code": -32600, "message": "no"}}));
    core.receive(&json!({"method": "turn/started", "params": {"threadId": "t", "turn": {"id": "r3"}}}));
    assert!(core.receive(&interrupted("r3")).replies.is_empty(), "lost stays lost");
}

#[test]
fn a_transcript_replays_a_stopped_steer_given_again_as_one_received_message() {
    // What zerod kept: the interrupt's line in, the turn/start it wrote back, and Codex's item for it.
    let mut core = core(Provider::Codex, &codex_echoing());
    core.at(20);
    let again = core.receive(&interrupted("r")).replies.remove(0);
    let mut entries = codex_echoing();
    entries.extend([
        json!({"in": interrupted("r"), "at": 20}),
        json!({"out": again, "at": 21}),
        json!({"in": given("c1", "and tests", "r2"), "at": 23}),
    ]);
    let messages = users(self::core(Provider::Codex, &entries).conversation());
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert_eq!(messages[1].1, Some(Delivery { written: 10, received: Some(23), lost: None }));
}

#[test]
fn codex_is_sent_an_id_with_every_message() {
    let steered = zerod::codex::with_id(json!({"threadId": "t", "input": []}));
    assert_eq!(steered["clientUserMessageId"].as_str().map(str::len), Some(36));
}

#[test]
fn opencode_receives_a_message_as_it_is_written() {
    let prompt = json!({"out": {"jsonrpc": "2.0", "id": 3, "method": "session/prompt", "params": {"sessionId": "s", "prompt": [{"type": "text", "text": "build it"}]}}, "at": 10});
    let core = core(Provider::Opencode, &[prompt]);
    assert_eq!(users(core.conversation())[0].1, Some(Delivery { written: 10, received: Some(10), lost: None }));
}

#[test]
fn a_transcript_from_before_delivery_was_kept_still_reads() {
    let item: zerod::model::Item =
        serde_json::from_value(json!({"id": "u", "turn": null, "status": "done", "kind": {"type": "user", "text": "hi"}})).unwrap();
    assert!(matches!(item.kind, ItemKind::User { delivery: None, .. }));
    let change = Change::Item { item };
    assert!(!serde_json::to_string(&change).unwrap().contains("delivery"), "nothing written when nothing is known");
}
