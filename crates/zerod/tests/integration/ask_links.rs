//! Asks that link to what they're about: the agent's words just before an ask go with it, or a heading it names
//! (`zero ask --about "#bench-plan"`); and the agent's answer to the user's question about an ask stays with that ask.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::{Seen, play, temp_dir};
use serde_json::json;
use zerod::ask::{About, AgentIdentity, Ask, AskKind};
use zerod::daemon::{Daemon, Runtime};
use zerod::inbox::Inbox;
use zerod::model::{Attention, Change, Conversation, Item, ItemKind, ItemStatus, Provider};

struct World {
    daemon: Arc<Daemon>,
    project: PathBuf,
    claude: Arc<Mutex<Vec<Seen>>>,
}

fn world(name: &str) -> World {
    let home = temp_dir(name);
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = Arc::new(Mutex::new(vec![]));
    let seen = claude.clone();
    let runtime: Runtime = Arc::new(move |_: &Conversation, _: &std::path::Path, _: &[String]| {
        let (transport, recorder) = play(vec![]);
        seen.lock().unwrap().push(recorder);
        Ok(transport)
    });
    World { daemon: Daemon::open(&home, runtime).unwrap(), project, claude }
}

/// A Claude session past its first turn, idle; the inbox reaching it, its asks linked.
async fn asking(w: &World) -> (String, Seen, Arc<Inbox>) {
    let options = zerod::daemon::Options { cwd: Some(w.project.to_str().unwrap().into()), ..Default::default() };
    let id = w.daemon.start(Provider::Claude, "hi", options).unwrap();
    let mut seen = None;
    for _ in 0..500 {
        if let Some(found) = w.claude.lock().unwrap().last().cloned() {
            seen = Some(found);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let seen = seen.expect("Claude started");
    seen.said("user", 1).await;
    seen.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok"}));
    until(&w.daemon, &id, |c| c.attention() == Attention::Idle).await;
    let inbox = Inbox::open(None, vec![Arc::new(zerod::daemon::Sessions::of(&w.daemon))]);
    inbox.configure(Duration::from_millis(20), 3600);
    zerod::server::link_asks(&w.daemon, &inbox);
    (id, seen, inbox)
}

async fn until(daemon: &Daemon, session: &str, test: impl Fn(&Conversation) -> bool) -> Conversation {
    for _ in 0..1000 {
        if let Some(now) = daemon.get(session)
            && test(&now)
        {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out: {:#?}", daemon.get(session));
}

fn said(id: &str, kind: ItemKind) -> Change {
    Change::Item { item: Item { at: Some(1_700_000_000_000), id: id.into(), turn: None, kind, status: ItemStatus::Done } }
}

fn user(text: &str) -> ItemKind {
    ItemKind::User { text: text.into(), images: vec![], sent: None, delivery: None }
}

fn agent(text: &str, final_answer: bool) -> ItemKind {
    ItemKind::Agent { text: text.into(), final_answer }
}

fn question(session: &str, title: &str) -> Ask {
    let agent = AgentIdentity {
        name: format!("zerod-{session}"),
        host: "mac".into(),
        runtime: Some("zerod".into()),
        reference: Some(session.into()),
        ..Default::default()
    };
    let mut ask = Ask::new(AskKind::Choice, title, agent, 3600);
    ask.options = vec!["Bench 3".into(), "Bench 5".into()];
    ask.waits = Some(false);
    ask
}

fn about(anchor: &str) -> Option<About> {
    Some(About { anchor: Some(anchor.into()), ..Default::default() })
}

#[tokio::test]
async fn an_ask_is_about_what_its_agent_wrote_just_before_it() {
    let w = world("links-auto");
    let (id, _seen, inbox) = asking(&w).await;
    let session = w.daemon.session(&id).unwrap();
    session.change(said("u2", user("Pick a bench for the migration")));
    session.change(said("a1", agent("## Bench plan\n\nBench 3 has Redis; bench 5 is free.\n\n## Risks\n\nNone.", false)));
    let ask = inbox.create(question(&id, "Which bench?"), false);
    let about = ask.about.expect("about the words before it");
    assert_eq!((about.item.as_str(), about.title.as_str(), about.anchor), ("a1", "Bench plan", None));
    assert!(about.text.contains("Bench 3 has Redis") && about.text.contains("None."), "the whole message: {}", about.text);
    assert_eq!(about.at, Some(1_700_000_000_000));

    // Without a heading, its first words.
    session.change(said("a2", agent("The migration needs a bench with Redis on it, and two of them are free right now.", false)));
    let worded = inbox.create(question(&id, "Which bench?"), false).about.unwrap();
    assert!(worded.title.starts_with("The migration needs a bench") && worded.title.ends_with('…'), "{}", worded.title);
    assert!(worded.title.chars().count() <= 61, "{}", worded.title);

    // A turn with no words of the agent's before its ask is about nothing: an earlier turn's words aren't this one's.
    session.change(said("u3", user("Go on")));
    assert_eq!(inbox.create(question(&id, "Go?"), false).about, None);

    // An agent outside Zero's sessions has no conversation here to point into.
    let mut outside = question(&id, "Elsewhere?");
    outside.agent = AgentIdentity { name: "terminal-agent".into(), host: "mac".into(), ..Default::default() };
    assert_eq!(inbox.create(outside, false).about, None);
}

#[tokio::test]
async fn an_ask_links_to_a_heading_of_its_conversation_by_its_anchor() {
    let w = world("links-anchor");
    let (id, _seen, inbox) = asking(&w).await;
    let session = w.daemon.session(&id).unwrap();
    session.change(said("u2", user("Plan it")));
    session.change(said("a1", agent("## Bench plan\n\nThe old plan.", true)));
    session.change(said("u3", user("Plan it again")));
    let plan = "# Status\n\n## Bench plan\n\nBench 3.\n\n### Why\n\nRedis.\n\n## Risks\n\nNone.\n\n[zero: asked k2m4p6]";
    session.change(said("a2", agent(plan, true)));
    session.change(said("u4", user("And the docs?")));
    session.change(said("a3", agent("Docs are fine.", false)));

    // The latest heading with that anchor, its section alone (to the next heading as high as it), over the automatic.
    let mut ask = question(&id, "Which bench?");
    ask.about = about("#bench-plan");
    let linked = inbox.create(ask, false).about.unwrap();
    assert_eq!((linked.item.as_str(), linked.title.as_str(), linked.anchor.as_deref()), ("a2", "Bench plan", Some("bench-plan")));
    assert!(linked.text.contains("Bench 3.") && linked.text.contains("Redis."), "{}", linked.text);
    assert!(!linked.text.contains("None.") && !linked.text.contains("old plan"), "{}", linked.text);

    // An item's own id is an anchor too: the whole message, Zero's ending left out.
    let mut ask = question(&id, "This one?");
    ask.about = about("a2");
    let whole = inbox.create(ask, false).about.unwrap();
    assert_eq!((whole.item.as_str(), whole.title.as_str()), ("a2", "Status"));
    assert!(whole.text.contains("None.") && !whole.text.contains("[zero:"), "{}", whole.text);

    // An anchor that isn't there is the agent's to fix: told which there are, and no ask is made.
    let mut ask = question(&id, "Which?");
    ask.about = about("#bench-plans");
    let refused = inbox.about(&mut ask).unwrap_err();
    assert!(refused.contains("#bench-plans") && refused.contains("#risks"), "{refused}");
}

#[tokio::test]
async fn the_agents_answer_to_the_users_question_on_an_ask_stays_with_it() {
    let w = world("links-replies");
    let (id, seen, inbox) = asking(&w).await;
    let ask = inbox.create(question(&id, "Which bench?"), false);
    // "Something else…", in the user's words: a question back.
    inbox.answer(&ask.id, 2, "what's on bench 5?");
    seen.said("user", 2).await;
    let reply = "Bench 5 runs the staging Redis, so the migration would share it.\n\n[zero: asked k2m4p7]";
    seen.say(json!({"type": "assistant", "message": {"id": "m2", "content": [{"type": "text", "text": reply}]}}));
    seen.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": reply}));
    let mut replies = vec![];
    for _ in 0..300 {
        replies = inbox.ask(&ask.id).unwrap().replies;
        if !replies.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(replies.len(), 1, "kept with the ask");
    assert_eq!(replies[0].item, "m2:0");
    assert_eq!(replies[0].text, "Bench 5 runs the staging Redis, so the migration would share it.");

    // An option picked is a decision, not a question: what the agent says next isn't the ask's.
    let decided = inbox.create(question(&id, "Merge it?"), false);
    inbox.choose(&decided.id, 0);
    seen.said("user", 3).await;
    seen.say(json!({"type": "assistant", "message": {"id": "m3", "content": [{"type": "text", "text": "Merging."}]}}));
    seen.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": "Merging."}));
    until(&w.daemon, &id, |c| c.items.iter().any(|i| i.id == "m3:0") && c.attention() != Attention::Working).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(inbox.ask(&decided.id).unwrap().replies.is_empty());
    assert_eq!(inbox.ask(&ask.id).unwrap().replies.len(), 1, "nor the earlier ask's");
}

#[tokio::test]
async fn words_written_to_a_task_while_one_ask_is_open_are_about_it_and_so_is_the_answer() {
    // The user asks about the card in the chat, under it, rather than answering it: the ask stays open, and the agent's
    // answer is kept with it. With two open, Zero can't tell which the words are about: neither keeps it.
    let w = world("links-chat");
    let (id, seen, inbox) = asking(&w).await;
    let ask = inbox.create(question(&id, "Which bench?"), false);
    // As the send op gives the user's words to the task.
    let text = inbox.with_open_asks(&id, "is bench 5 shared?".into());
    w.daemon.send(&id, zerod::session::Message::text(&text), Default::default()).await.unwrap();
    seen.said("user", 2).await;
    seen.say(json!({"type": "assistant", "message": {"id": "m2", "content": [{"type": "text", "text": "Yes, with staging."}]}}));
    seen.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": "Yes, with staging."}));
    let mut replies = vec![];
    for _ in 0..300 {
        replies = inbox.ask(&ask.id).unwrap().replies;
        if !replies.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(replies.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["Yes, with staging."]);
    assert_eq!(replies[0].question.as_deref(), Some("is bench 5 shared?"), "the card shows what it answers");
    assert!(!inbox.ask(&ask.id).unwrap().state.is_final(), "still the user's to answer");

    let other = inbox.create(question(&id, "Merge it?"), false);
    let text = inbox.with_open_asks(&id, "and the docs?".into());
    w.daemon.send(&id, zerod::session::Message::text(&text), Default::default()).await.unwrap();
    seen.said("user", 3).await;
    seen.say(json!({"type": "assistant", "message": {"id": "m3", "content": [{"type": "text", "text": "Docs are fine."}]}}));
    seen.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": "Docs are fine."}));
    until(&w.daemon, &id, |c| c.items.iter().any(|i| i.id == "m3:0") && c.attention() != Attention::Working).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(inbox.ask(&ask.id).unwrap().replies.len(), 1);
    assert!(inbox.ask(&other.id).unwrap().replies.is_empty());
}

#[tokio::test]
async fn an_ask_made_mid_turn_is_about_the_answer_its_turn_ends_on() {
    // Asked with --async mid-turn, after a working note, and explained in the answer the turn ends on: that answer is
    // what it's about, once there is one. A heading or item the agent named stays. A later turn's answer isn't it.
    let w = world("links-answer");
    let (id, seen, inbox) = asking(&w).await;
    w.daemon.send(&id, zerod::session::Message::text("is the fix in?"), Default::default()).await.unwrap();
    seen.said("user", 2).await;
    seen.say(json!({"type": "assistant", "message": {"id": "m2", "content": [{"type": "text", "text": "Reading the log…"}]}}));
    until(&w.daemon, &id, |c| c.items.iter().any(|i| i.id == "m2:0")).await;
    let ask = inbox.create(question(&id, "Ship it?"), false);
    assert_eq!(ask.about.as_ref().map(|a| a.item.as_str()), Some("m2:0"), "the words before it, until the turn has its answer");
    let mut named = question(&id, "And this?");
    named.about = about("m2:0");
    let named = inbox.create(named, false);
    let answer = "## Test result\n\nThe login test passed on all three runs.\n\n[zero: asked k2m4p6]";
    seen.say(json!({"type": "assistant", "message": {"id": "m3", "content": [{"type": "text", "text": answer}]}}));
    seen.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": answer}));
    let mut moved = None;
    for _ in 0..300 {
        moved = inbox.ask(&ask.id).unwrap().about.filter(|a| a.item == "m3:0");
        if moved.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let moved = moved.expect("moved to the turn's answer");
    assert_eq!(moved.title, "Test result");
    assert!(moved.text.contains("passed on all three runs") && !moved.text.contains("[zero:"), "{}", moved.text);
    assert_eq!(inbox.ask(&named.id).unwrap().about.unwrap().item, "m2:0", "named by the agent: kept");

    // The next turn's answer (to the user's answer) is that turn's, not the ask's.
    inbox.choose(&ask.id, 0);
    seen.said("user", 3).await;
    seen.say(json!({"type": "assistant", "message": {"id": "m4", "content": [{"type": "text", "text": "Shipping."}]}}));
    seen.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": "Shipping."}));
    until(&w.daemon, &id, |c| c.items.iter().any(|i| i.id == "m4:0") && c.attention() != Attention::Working).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(inbox.ask(&ask.id).unwrap().about.unwrap().item, "m3:0");
}

#[tokio::test]
async fn an_asks_text_under_it_is_two_or_three_sentences_wherever_it_is_asked() {
    // Shown in full on every card, never folded: so it's capped where every ask is made (the CLI, Zero's tools, the
    // socket), with the same words the CLI says.
    let w = world("links-cap");
    let (id, _seen, inbox) = asking(&w).await;
    let mut long = question(&id, "Which bench?");
    long.detail = Some("x".repeat(281));
    let refused = inbox.admit(&mut long).unwrap_err();
    assert!(refused.contains("--body") && refused.contains("280 characters; this is 281"), "{refused}");
    let mut run = Ask::new(AskKind::Run, "Run a command", question(&id, "").agent, 3600);
    run.body = "y".repeat(300);
    assert!(inbox.admit(&mut run).unwrap_err().contains("--why"));
    let mut fine = question(&id, "Which bench?");
    fine.detail = Some("é".repeat(280));
    assert!(inbox.admit(&mut fine).is_ok(), "280 characters, however many bytes");
    // Zero's own asks (a permission's reason in the agent's words) aren't the agent's to shorten.
    let mut permission = Ask::new(AskKind::Permission, "Run cargo test?", question(&id, "").agent, 3600);
    permission.body = "z".repeat(900);
    assert!(inbox.admit(&mut permission).is_ok());
}

#[tokio::test]
async fn a_choice_says_what_each_option_leads_to_why_the_first_and_its_context_folded() {
    // `--option "Label|consequence"`, wherever it's asked: the label alone is the option the user picks and the agent
    // gets back; what it leads to is shown under it. The recommendation's why is a line; the context is longer, folded.
    let w = world("links-consequences");
    let (id, _seen, inbox) = asking(&w).await;
    let mut ask = question(&id, "Which bench?");
    ask.options = vec!["Bench 3|Free now; its data is a day old".into(), "Bench 5".into()];
    ask.why = Some("It's free and the data is close enough".into());
    ask.context = Some("c".repeat(1500));
    inbox.admit(&mut ask).unwrap();
    assert_eq!(ask.options, ["Bench 3", "Bench 5"]);
    assert_eq!(ask.consequences, ["Free now; its data is a day old", ""]);
    let made = inbox.create(ask.clone(), false);
    let kept = inbox.ask(&made.id).unwrap();
    assert_eq!(kept.consequences[0], "Free now; its data is a day old");
    assert_eq!(kept.why.as_deref(), Some("It's free and the data is close enough"));
    // Checked again (the CLI checks, then makes it): the same.
    inbox.admit(&mut ask).unwrap();
    assert_eq!(ask.consequences, ["Free now; its data is a day old", ""]);

    let mut long = question(&id, "Which bench?");
    long.options = vec![format!("Bench 3|{}", "x".repeat(141)), "Bench 5".into()];
    assert!(inbox.admit(&mut long).unwrap_err().contains("140"));
    let mut why = question(&id, "Which bench?");
    why.why = Some("w".repeat(141));
    assert!(inbox.admit(&mut why).unwrap_err().contains("--why"));
    let mut context = question(&id, "Which bench?");
    context.context = Some("c".repeat(1501));
    assert!(inbox.admit(&mut context).unwrap_err().contains("--context"));
}

#[tokio::test]
async fn a_visual_choice_shows_its_pictures_kept_by_zero() {
    // Before and after, or option A and option B, open on the card: copied where Zero keeps attachments, so the card
    // keeps them when the agent's own file (a temporary screenshot) goes.
    let w = world("links-pictures");
    let (id, _seen, inbox) = asking(&w).await;
    let shot = |name: &str| {
        let path = w.project.join(name);
        std::fs::write(&path, b"\x89PNG\r\n\x1a\n").unwrap();
        path.to_str().unwrap().to_string()
    };
    let (before, after) = (shot("before.png"), shot("after.png"));
    let mut ask = question(&id, "Which header?");
    ask.images = vec![zerod::ask::Picture::of(&format!("{before}|Before")), zerod::ask::Picture::of(&after)];
    inbox.admit(&mut ask).unwrap();
    assert_eq!(ask.images[0].caption.as_deref(), Some("Before"));
    assert_eq!(ask.images[1].caption, None);
    for (picture, original) in ask.images.iter().zip([&before, &after]) {
        assert_ne!(&picture.path, original, "a copy of its own");
        assert_eq!(std::fs::read(&picture.path).unwrap(), b"\x89PNG\r\n\x1a\n");
    }
    std::fs::remove_file(&before).unwrap();
    // Checked again (the CLI checks, then makes it): the same copies.
    let copies: Vec<String> = ask.images.iter().map(|p| p.path.clone()).collect();
    inbox.admit(&mut ask).unwrap();
    assert_eq!(ask.images.iter().map(|p| p.path.clone()).collect::<Vec<_>>(), copies);

    let mut missing = question(&id, "Which header?");
    missing.images = vec![zerod::ask::Picture::of("/nowhere/shot.png")];
    assert!(inbox.admit(&mut missing).unwrap_err().contains("/nowhere/shot.png"));
    let mut not_an_image = question(&id, "Which header?");
    not_an_image.images = vec![zerod::ask::Picture::of(&shot("notes.txt"))];
    assert!(inbox.admit(&mut not_an_image).unwrap_err().contains("image"));
    let mut many = question(&id, "Which header?");
    many.images = (0..5).map(|n| zerod::ask::Picture::of(&shot(&format!("{n}.png")))).collect();
    assert!(inbox.admit(&mut many).unwrap_err().contains("4"));
}

/// An About line made of the agent's first words is a phrase the user can read: a URL is dropped before the words
/// are, and a cut never leaves a word or two ("See…").
#[test]
fn an_about_title_is_cut_to_words_worth_reading() {
    let title = |text: &str| {
        let kind = ItemKind::Agent { text: text.into(), final_answer: false };
        let item = Item { id: "i1".into(), turn: None, kind, status: ItemStatus::Done, at: None };
        zerod::about::automatic(&[item]).unwrap().title
    };
    let url = "https://example.com/very/long/path/that/never/breaks/because/it/has/no/spaces";
    // The words around a URL say what it's about: the URL goes first.
    let read = title(&format!("Read {url} and fix the flaky settings test before the release"));
    assert_eq!(read, "Read and fix the flaky settings test before the release");
    // Nothing but a word and a URL: cut in the URL, not down to the word.
    let cut = title(&format!("See {url}"));
    assert!(cut.starts_with("See https://example.com/") && cut.ends_with('…') && cut.chars().count() <= 61, "{cut}");
    // An unbroken name: cut at the length, not at a space that leaves nothing.
    let long = "Refactor_the_PaymentProcessorAdapterFactoryProviderSingletonToUseDependencyInjection";
    assert_eq!(title(long).chars().count(), 61, "{}", title(long));
    // Words: cut at a word, as before.
    assert_eq!(
        title("The migration needs a bench with the October data loaded and a quiet hour to run in"),
        "The migration needs a bench with the October data loaded…"
    );
}

/// A heading the agent wrote earlier in the turn it asks from, its words still streaming in (Claude's pieces, the
/// finished message not yet come, a tool call under way): `--about` finds it.
#[tokio::test]
async fn an_ask_links_to_a_heading_written_earlier_in_its_own_turn() {
    let w = world("links-this-turn");
    let (id, seen, inbox) = asking(&w).await;
    w.daemon.send(&id, zerod::session::Message::text("Plan the migration"), Default::default()).await.unwrap();
    seen.said("user", 2).await;
    let event = |event: serde_json::Value| json!({"type": "stream_event", "api_message_id": "m2", "event": event});
    seen.say(event(json!({"type": "message_start", "message": {"id": "m2"}})));
    seen.say(event(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})));
    seen.say(event(
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "## Bench plan\n\nBench 3."}}),
    ));
    seen.say(event(json!({"type": "content_block_stop", "index": 0})));
    seen.say(event(
        json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "Bash"}}),
    ));
    until(&w.daemon, &id, |c| c.items.iter().any(|i| matches!(&i.kind, ItemKind::Agent { text, .. } if text.contains("Bench 3.")))).await;
    let mut ask = question(&id, "Which bench?");
    ask.about = about("#bench-plan");
    inbox.admit(&mut ask).expect("the heading is this turn's");
    assert_eq!(ask.about.map(|a| a.title), Some("Bench plan".into()));
}

/// An agent that asks the user without having written them a word this turn is told so with its ask: a hint, the ask
/// made all the same (2026-12-15: the user asked through a card's "Something else", and saw only thinking and a card).
#[tokio::test]
async fn an_ask_with_no_words_to_the_user_this_turn_carries_a_hint() {
    let w = world("links-unsaid");
    let (id, seen, inbox) = asking(&w).await;
    let card = inbox.create(question(&id, "Which bench?"), false);
    inbox.answer(&card.id, 2, "what's on bench 5?");
    seen.said("user", 2).await;
    // Claude thinks its answer out and asks again: a thinking block and a tool call, no text.
    let call = json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "zero ask \"Bench 3 or 5?\" --async"}});
    let thinking = json!({"type": "thinking", "thinking": "Bench 5 runs the staging Redis."});
    seen.say(json!({"type": "assistant", "message": {"id": "m2", "content": [thinking, call]}}));
    until(&w.daemon, &id, |c| c.items.iter().any(|i| matches!(i.kind, ItemKind::Reasoning { .. }))).await;
    let asked = inbox.create(question(&id, "Bench 3 or 5?"), false);
    let hint = inbox.unsaid(&asked).expect("a hint");
    assert!(hint.contains("nothing this turn") && hint.contains(&format!("[zero: asked {}]", asked.id)), "{hint}");
    assert!(inbox.ask(&asked.id).is_some_and(|a| !a.state.is_final()), "asked all the same");

    // A bare ending isn't words to the user.
    let session = w.daemon.session(&id).unwrap();
    session.change(said("a1", agent("[zero: asked k2m4p6]", true)));
    assert!(inbox.unsaid(&inbox.create(question(&id, "Go?"), false)).is_some());
    // Codex's commentary is: words the user reads above the card.
    session.change(said("a2", agent("Bench 5 runs the staging Redis, so the migration would share it.", false)));
    assert_eq!(inbox.unsaid(&inbox.create(question(&id, "Go?"), false)), None);
    // A new message starts a new turn: the words before it were the last turn's.
    session.change(said("u3", user("Go on")));
    session.change(said("r1", ItemKind::Reasoning { text: "Picking bench 3.".into() }));
    assert!(inbox.unsaid(&inbox.create(question(&id, "Go?"), false)).is_some());

    // Only a question or choice that ends the turn on its card: an ask waited on, a run, an outside agent's, none.
    let mut waited = question(&id, "Waited?");
    waited.waits = None;
    assert_eq!(inbox.unsaid(&inbox.create(waited, false)), None);
    let mut run = question(&id, "Run a command");
    (run.kind, run.command) = (AskKind::Run, Some("make".into()));
    assert_eq!(inbox.unsaid(&inbox.create(run, false)), None);
    let mut outside = question(&id, "Elsewhere?");
    outside.agent = AgentIdentity { name: "terminal-agent".into(), host: "mac".into(), ..Default::default() };
    assert_eq!(inbox.unsaid(&inbox.create(outside, false)), None);
}
