//! The board: one row per task Zero runs, across every agent at once. A lead's workers fold into its row; the row says
//! where it runs, its state, where the agent is now (its latest note) and what it needs from the user.

use zerod::ask::{AgentIdentity, Ask, AskKind, AskState};
use zerod::board::{State, Waiting, board};
use zerod::model::*;

fn session(id: &str, cwd: &str, status: Status) -> Conversation {
    let mut conversation = Conversation::new(id, Provider::Claude, cwd);
    conversation.status = status;
    conversation
}

fn agent(session: &str) -> AgentIdentity {
    AgentIdentity {
        name: format!("zerod-{session}"),
        host: "mac".into(),
        runtime: Some("zerod".into()),
        reference: Some(session.into()),
        ..Default::default()
    }
}

fn note(session: &str, body: &str, status: Option<&str>, needs: Option<&str>) -> Ask {
    let mut note = Ask::new(AskKind::Note, "Update", agent(session), 0);
    note.body = body.into();
    note.status = status.map(String::from);
    note.needs = needs.map(String::from);
    note
}

/// A done note confirmed (`zero done`'s token, or the user's word): the only done a row shows.
fn confirmed(mut note: Ask) -> Ask {
    note.confirmed = true;
    note
}

/// What zerod posts itself as a session's attention changes.
fn dot(body: &str, status: Option<&str>) -> Ask {
    let mut dot = note("a", body, status, None);
    dot.request = Some(zerod::board::ATTENTION.into());
    dot
}

#[test]
fn a_leads_workers_fold_into_its_row() {
    let mut lead = session("lead", "/work/app", Status::Idle);
    lead.label = Some("Save & end double mail".into());
    lead.ticket = Some("ENG-9759".into());
    let mut worker = session("worker", "/work/app", Status::Working);
    worker.parent = Some("lead".into());
    let rows = board(&[lead, worker], &[]);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!((row.session.as_str(), row.task.as_str(), row.ticket.as_deref()), ("lead", "Save & end double mail", Some("ENG-9759")));
    assert_eq!((row.state, row.workers), (State::Working, 1), "a lead idle while its worker works is working");
}

#[test]
fn the_agents_own_note_says_where_it_is_and_what_it_needs() {
    let lead = session("a", "/work/app", Status::Idle);
    let asks = [
        note("a", "Three rounds done; rare races remain", Some("done"), Some("ship as is or one more round")),
        dot("Answered", Some("done")),
    ];
    let row = &board(std::slice::from_ref(&lead), &asks)[0];
    assert_eq!(row.now.as_deref(), Some("Three rounds done; rare races remain"), "zerod's own dots aren't the agent's words");
    // Done, with a step only the user can take: over to them. Not blocked, not a decision: a to-do.
    assert_eq!((row.state, row.needs.as_deref()), (State::Handed, Some("ship as is or one more round")));

    let later = [asks[0].clone(), confirmed(note("a", "Round 4 pushed", Some("done"), None))];
    let row = &board(std::slice::from_ref(&lead), &later)[0];
    assert_eq!(
        (row.state, row.needs.as_deref(), row.now.as_deref()),
        (State::Done, None, Some("Round 4 pushed")),
        "a later note without needs clears them"
    );
    // Done is the work finished; merged is it shipped.
    let shipped = [confirmed(note("a", "Merged #13336", Some("merged"), None))];
    assert_eq!(board(std::slice::from_ref(&lead), &shipped)[0].state, State::Done, "merged, as agents said it before: done");
    assert_eq!(
        board(&[lead], &[confirmed(note("a", "Shipped and checked", Some("completed"), None))])[0].state,
        State::Done,
        "completed, as agents said it before: done"
    );
}

#[test]
fn a_new_turn_clears_what_the_last_note_said() {
    let lead = session("a", "/work/app", Status::Idle);
    let asks =
        [note("a", "Waits for ENG-9759", Some("waiting"), Some("agree the periodic job")), dot("Working", None), dot("Done", Some("done"))];
    let row = &board(&[lead], &asks)[0];
    assert_eq!((row.state, row.needs.as_deref(), row.now.as_deref()), (State::Idle, None, None));
}

#[test]
fn done_or_merged_stands_through_turns_zero_started_until_the_user_speaks() {
    // Merged, then told of a QA write-up it follows: that turn changes nothing, and Merged stands.
    let mut lead = session("a", "/work/app", Status::Idle);
    let mut merged = confirmed(note("a", "Merged #6714", Some("merged"), None));
    merged.created_at = zerod::ask::Time(1_000);
    let said = |text: &str, at: i64| Item {
        at: Some(at * 1000),
        id: format!("u{at}"),
        turn: None,
        kind: ItemKind::User { text: text.into(), images: vec![], sent: None, delivery: None },
        status: ItemStatus::Done,
    };
    lead.items.push(said(&from_line("zero", "1 new event on what you follow"), 1_100));
    let asks = [merged.clone(), dot("Working", None), dot("Done", Some("done"))];
    assert_eq!(board(&[lead.clone()], &asks)[0].state, State::Done);
    // The user's own word after it: whatever it was is theirs to settle again.
    lead.items.push(said("Can you also bump the base image?", 1_200));
    assert_ne!(board(&[lead], &asks)[0].state, State::Done);
}

#[test]
fn without_a_note_it_shows_the_agents_last_answer() {
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.items.push(Item {
        at: None,
        id: "1".into(),
        turn: None,
        kind: ItemKind::Agent { text: "PR #13336 is open.\n\nDetails follow.".into(), final_answer: true },
        status: ItemStatus::Done,
    });
    assert_eq!(board(&[lead.clone()], &[])[0].now.as_deref(), Some("PR #13336 is open."));
    lead.items[0].kind =
        ItemKind::Agent { text: "## Status\n\n| Issue | PR |\n|---|---|\n\nAll four are in PR created.".into(), final_answer: true };
    assert_eq!(board(&[lead], &[])[0].now.as_deref(), Some("All four are in PR created."), "its first line of prose");
}

#[test]
fn an_open_ask_of_a_worker_needs_the_user() {
    let lead = session("lead", "/work/app", Status::Working);
    let mut worker = session("worker", "/work/app", Status::Working);
    worker.parent = Some("lead".into());
    let ask = Ask::new(AskKind::Approve, "Merge it?", agent("worker"), 600);
    let answered = {
        let mut a = Ask::new(AskKind::Approve, "Earlier", agent("worker"), 600);
        a.state = zerod::ask::AskState::Answered;
        a
    };
    let row = &board(&[lead, worker], &[answered, ask.clone()])[0];
    assert_eq!(
        (row.state, row.asks.clone()),
        (State::NeedsYou, vec![Waiting { id: ask.id, title: "Merge it?".into(), kind: AskKind::Approve, command: None }])
    );
}

#[test]
fn a_waiting_run_on_the_board_carries_its_commands_first_line() {
    let lead = session("lead", "/work/app", Status::Working);
    let mut run = Ask::new(AskKind::Run, "Run a command", agent("lead"), 600);
    run.command = Some("gh pr checks 151\necho done".into());
    let row = &board(&[lead], &[run.clone()])[0];
    assert_eq!(
        row.asks,
        vec![Waiting { id: run.id, title: "Run a command".into(), kind: AskKind::Run, command: Some("gh pr checks 151".into()) }],
        "so the app names it by its command, as the Inbox does"
    );
}

#[test]
fn states_come_from_the_session_and_the_note_most_urgent_first() {
    let waits = session("waits", "/w/a", Status::Idle);
    let failing = session("failing", "/w/b", Status::Working);
    let mut stuck = session("stuck", "/w/c", Status::Working);
    stuck.stalled = Some("No word for 20 minutes".into());
    let working = session("working", "/w/d", Status::Working);
    let done = session("done", "/w/e", Status::Idle);
    let asks =
        [note("waits", "Waits for ENG-9759", Some("waiting"), None), note("failing", "One test shard failing", Some("blocked"), None)];
    let rows = board(&[done, working, waits, stuck, failing], &asks);
    let states: Vec<(&str, State)> = rows.iter().map(|r| (r.session.as_str(), r.state)).collect();
    // An agent that says it's blocked (or waits on something) is blocked on something the user can't fix: below what's
    // under way. One stuck or failing on its own is in trouble.
    assert_eq!(
        states,
        [
            ("stuck", State::Trouble),
            ("working", State::Working),
            ("waits", State::Waiting),
            ("failing", State::Waiting),
            ("done", State::Idle)
        ],
        "blocked elsewhere asks nothing of the user: it sorts below the work"
    );
    let trouble: Vec<Option<&str>> = rows.iter().map(|r| r.trouble.as_deref()).collect();
    assert_eq!(trouble, [Some("No word for 20 minutes"), None, None, None, None], "why it's in trouble, for its notification");
}

#[test]
fn every_task_is_on_the_board_the_offline_ones_last() {
    // Offline is only not running: a task taken in from elsewhere, or one zerod's restart stopped, is still work.
    let gone = session("gone", "/w/a", Status::Offline);
    let handed_off = session("handed", "/w/b", Status::Offline);
    let working = session("busy", "/w/c", Status::Working);
    let rows = board(&[gone, handed_off, working], &[note("handed", "Live", Some("done"), Some("your Self QA"))]);
    let states: Vec<(&str, bool, State)> = rows.iter().map(|r| (r.session.as_str(), r.online, r.state)).collect();
    // Offline, a row keeps the state it was last known in: what its note said, else idle between turns.
    assert_eq!(
        states,
        [("busy", true, State::Working), ("handed", false, State::Handed), ("gone", false, State::Idle)],
        "most urgent first, online or not"
    );
    let closed = [note("handed", "Live", Some("done"), Some("your Self QA")), note("handed", "Closed by the user", Some("closed"), None)];
    assert_eq!(board(&[session("handed", "/w/b", Status::Offline)], &closed)[0].needs, None, "closing it takes what it handed over");
    let mut offline = dot("Offline", Some("closed"));
    offline.agent = agent("handed");
    let restarted = [note("handed", "Live", Some("done"), Some("your Self QA")), offline];
    assert_eq!(
        board(&[session("handed", "/w/b", Status::Offline)], &restarted)[0].needs.as_deref(),
        Some("your Self QA"),
        "going offline (zerod restarting, say) isn't closing it"
    );
}

#[test]
fn where_is_the_shortest_part_of_the_folder_that_tells_rows_apart() {
    let rows = board(
        &[
            session("a", "/wt/app/teal-yak/app", Status::Working),
            session("b", "/wt/app/blue-fox/app", Status::Working),
            session("c", "/wt/app/blue-fox/app", Status::Working),
            session("d", "/src/zero", Status::Working),
        ],
        &[],
    );
    let places: Vec<&str> = rows.iter().map(|r| r.place.as_str()).collect();
    assert_eq!(places, ["teal-yak/app", "blue-fox/app", "blue-fox/app", "zero"]);
}

#[test]
fn where_is_the_tasks_own_place_then_the_places_command_then_its_folder() {
    let mut own = session("a", "/wt", Status::Idle);
    own.place = Some("green-elk".into());
    own.ticket = Some("ENG-1".into());
    let mut listed = session("b", "/wt", Status::Idle);
    listed.ticket = Some("WEB-2".into());
    let plain = session("c", "/wt/lab/blue-fox", Status::Idle);
    let places = zerod::board::parse_places(
        r#"[{"ticket": "WEB-2", "place": "pink-cod"}, {"ticket": "ENG-1", "place": "other"}, {"ticket": "WEB-2", "place": "gold-bee"}]"#,
    )
    .unwrap();
    let rows = zerod::board::board_with(&[own, listed, plain], &[], &places);
    let wheres: Vec<(&str, &str)> = rows.iter().map(|r| (r.session.as_str(), r.place.as_str())).collect();
    assert_eq!(wheres, [("a", "green-elk"), ("b", "pink-cod, gold-bee"), ("c", "blue-fox")]);
    assert!(zerod::board::parse_places("not json").unwrap_err().starts_with("The places command printed"));
}

#[test]
fn how_the_agent_ended_its_turn_is_the_rows_state() {
    let ended = |text: &str| {
        let mut lead = session("a", "/work/app", Status::Idle);
        lead.items.push(Item {
            id: "1".into(),
            turn: None,
            kind: ItemKind::Agent { text: text.into(), final_answer: true },
            status: ItemStatus::Done,
            at: None,
        });
        board(&[lead], &[])[0].state
    };
    // Saying it isn't enough: done is confirmed (zero done, its token), and said alone it's a reply to read.
    assert_eq!(ended("Merged, deployed and checked; the PM moves the issue on.\n\n[zero: done]"), State::Answered, "said, not confirmed");
    assert_eq!(
        ended("Pushed all four commits; nothing left.\n\n[zero: completed]"),
        State::Answered,
        "completed, as agents said it before: done, so the same"
    );
    assert_eq!(
        ended("Deploying; QA checks after.\n[zero: waiting]"),
        State::Waiting,
        "the next move is someone else's, not the user's: they'd be asked"
    );
    assert_eq!(ended("Can't reach staging.\n[zero: blocked]"), State::Waiting, "blocked, as agents said it before: waiting");
    assert_eq!(ended("Which one?\n[zero: asked 3f2a]"), State::NeedsYou);
    assert_eq!(ended("Waiting on CI.\n[zero: working]"), State::Answered, "pausing between steps: its reply, to read like any other");
    assert_eq!(ended("Just an answer."), State::Answered, "a turn ended is not a task done; it is a reply to read");
    assert_eq!(ended("Relaunch both, or one session each?"), State::NeedsYou, "a question put to the user in prose waits on them");
    // The agent's own note this turn says more than its ending.
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.items.push(Item {
        id: "1".into(),
        turn: None,
        kind: ItemKind::Agent { text: "Merged.\n[zero: done]".into(), final_answer: true },
        status: ItemStatus::Done,
        at: None,
    });
    let mut merged = note("a", "Merged #1", Some("merged"), None);
    merged.confirmed = true;
    assert_eq!(board(&[lead], &[merged])[0].state, State::Done);
}

#[test]
fn a_lead_is_done_only_once_its_agent_has_confirmed_it() {
    // An agent says done when a piece feels finished (committed, not shipped): it's Done only when it has confirmed it
    // with zero done's token (or the user said so), and a reply to read until then, not put away.
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.items.push(Item {
        id: "1".into(),
        turn: None,
        kind: ItemKind::Agent { text: "Committed.\n\n[zero: done]".into(), final_answer: true },
        status: ItemStatus::Done,
        at: None,
    });
    assert_eq!(board(std::slice::from_ref(&lead), &[])[0].state, State::Answered);
    assert_eq!(
        board(std::slice::from_ref(&lead), &[note("a", "Committed", Some("done"), None)])[0].state,
        State::Answered,
        "a done note, unconfirmed, too"
    );
    let mut confirmed = note("a", "Merged and deployed", Some("done"), None);
    confirmed.confirmed = true;
    assert_eq!(board(&[lead], &[confirmed])[0].state, State::Done);
}

#[test]
fn a_lead_is_blocked_only_once_its_agent_has_confirmed_it() {
    // Blocked is for a task that can't go on at all: said alone (a note, an ending, a stuck screen's note) it's Waiting.
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.items.push(Item {
        id: "1".into(),
        turn: None,
        kind: ItemKind::Agent { text: "The API is down.\n\n[zero: blocked]".into(), final_answer: true },
        status: ItemStatus::Done,
        at: None,
    });
    assert_eq!(board(std::slice::from_ref(&lead), &[])[0].state, State::Waiting);
    assert_eq!(board(std::slice::from_ref(&lead), &[note("a", "API down", Some("blocked"), None)])[0].state, State::Waiting);
    let blocked = confirmed(note("a", "The vendor's API is down for everyone", Some("blocked"), None));
    let row = &board(&[lead], &[blocked])[0];
    assert_eq!((row.state, row.now.as_deref()), (State::Blocked, Some("The vendor's API is down for everyone")));
    assert!(State::Blocked < State::Working, "it sorts with what needs the user's eye");
}

#[test]
fn a_place_can_say_where_it_is_on_disk_and_the_row_carries_it() {
    let mut listed = session("b", "/wt", Status::Idle);
    listed.ticket = Some("WEB-2".into());
    let mut two = session("c", "/wt", Status::Idle);
    two.ticket = Some("WEB-3".into());
    let places = zerod::board::parse_places(
        r#"[{"ticket": "WEB-2", "place": "red-owl", "path": "/wt/iron/red-owl"},
        {"ticket": "WEB-3", "place": "a", "path": "/a"}, {"ticket": "WEB-3", "place": "b", "path": "/b"}]"#,
    )
    .unwrap();
    let rows = zerod::board::board_with(&[listed, two], &[], &places);
    let paths: Vec<(&str, Option<&str>)> = rows.iter().map(|r| (r.session.as_str(), r.path.as_deref())).collect();
    assert_eq!(paths, [("b", Some("/wt/iron/red-owl")), ("c", None)], "one place's folder; of several, none to pick");
}

#[test]
fn a_rows_workers_each_carry_their_own_state_place_and_asks() {
    let lead = session("lead", "/wt", Status::Idle);
    let mut waiting = session("w1", "/wt", Status::Idle);
    waiting.parent = Some("lead".into());
    waiting.ticket = Some("ENG-1".into());
    // How it ended its turn says it's waiting on something else.
    waiting.items.push(Item {
        id: "a".into(),
        turn: None,
        status: ItemStatus::Done,
        at: None,
        kind: ItemKind::Agent { text: "CI is running.\n\n[zero: working]".into(), final_answer: true },
    });
    let mut asking = session("w2", "/wt", Status::Waiting);
    asking.parent = Some("lead".into());
    let mut question = Ask::new(AskKind::Question, "Merge it?", agent("w2"), 600);
    question.id = "q1".into();
    let places = zerod::board::parse_places(r#"[{"ticket": "ENG-1", "place": "red-owl", "path": "/b/red-owl"}]"#).unwrap();
    let rows = zerod::board::board_with(&[lead, waiting, asking], &[question], &places);
    let row = &rows[0];
    assert_eq!(row.state, State::NeedsYou, "the lead's row: the most urgent of its team");
    assert_eq!(row.own, State::Idle, "and the lead as it is itself: it waits on nothing, its worker does");
    let team: Vec<(&str, State, &str, Option<&str>, usize)> =
        row.team.iter().map(|m| (m.session.as_str(), m.state, m.place.as_str(), m.path.as_deref(), m.asks.len())).collect();
    assert_eq!(
        team,
        [("w1", State::Answered, "red-owl", Some("/b/red-owl"), 0), ("w2", State::NeedsYou, "wt", None, 1)],
        "each worker as it is itself, by the same rules as a lead"
    );
}

#[test]
fn an_answer_is_done_only_when_it_says_so_and_a_question_needs_you() {
    let idle = |text: &str| {
        let mut conversation = Conversation::new("s", Provider::Claude, "/w");
        conversation.apply(Change::Status { status: Status::Idle, turn: None, error: None });
        conversation.apply(Change::Item {
            item: Item {
                at: None,
                id: "a".into(),
                turn: None,
                kind: ItemKind::Agent { text: text.into(), final_answer: true },
                status: ItemStatus::Done,
            },
        });
        conversation
    };
    // Finished its turn is not finished the task: a plain answer leaves it idle.
    assert_eq!(idle("The plans are written.").attention(), Attention::Answered, "answered, nothing more: Replied until read");
    assert_eq!(idle("PR open, CI green.\n\n[zero: done]").attention(), Attention::Done);
    assert_eq!(idle("Can't reach the bench.\n\n[zero: blocked]").attention(), Attention::Blocked);
    assert_eq!(idle("Checking the bench next.\n\n[zero: working]").attention(), Attention::Idle);
    // Asked you something in prose, with no ending: it waits on you.
    assert_eq!(idle("Two options:\n1. Relaunch.\n2. One session each.\n\nWhich one do you want?").attention(), Attention::NeedsYou);
    assert_eq!(idle("Done? Not yet: tests next.").attention(), Attention::Answered, "a question inside a line isn't one to you");
    assert_eq!(
        idle("Both benches are blocked on your Mac.\n\nCould you finish the OrbStack update?\n\nWhere ENG-9790 is: the fix is written.")
            .attention(),
        Attention::NeedsYou,
        "a question put to you anywhere in the answer waits on you"
    );
    // A worker answers its lead, not the user: its answer is its report, and it's done.
    let mut worker = idle("The directory is empty.");
    worker.apply(Change::Parent { parent: Some("lead".into()) });
    assert_eq!(worker.attention(), Attention::Done);
}

#[test]
fn the_rows_now_is_the_answers_first_line_of_prose_without_a_list_marker() {
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.items.push(Item {
        id: "1".into(),
        turn: None,
        kind: ItemKind::Agent {
            text: "| Issue | Bench |\n|---|---|\n\n- **ENG-9790:** the controller updates the text.\n- next".into(),
            final_answer: true,
        },
        status: ItemStatus::Done,
        at: None,
    });
    assert_eq!(board(std::slice::from_ref(&lead), &[])[0].now.as_deref(), Some("**ENG-9790:** the controller updates the text."));
}

#[test]
fn a_workers_finish_does_not_make_its_lead_done() {
    // Workers raise their lead's row only with what needs attention (the user, trouble, work under way): a worker
    // that finished says nothing about the lead, whose own answer decides.
    let mut lead = session("lead", "/work/app", Status::Idle);
    lead.items.push(Item {
        id: "1".into(),
        turn: None,
        kind: ItemKind::Agent { text: "Both wait on you. I recommend yes.".into(), final_answer: true },
        status: ItemStatus::Done,
        at: None,
    });
    let worker = |id: &str, status: Status, answer: Option<&str>| {
        let mut worker = session(id, "/work/app", status);
        worker.parent = Some("lead".into());
        if let Some(text) = answer {
            worker.items.push(Item {
                id: "a".into(),
                turn: None,
                kind: ItemKind::Agent { text: text.into(), final_answer: true },
                status: ItemStatus::Done,
                at: None,
            });
        }
        worker
    };
    let state = |workers: Vec<Conversation>| {
        let mut all = vec![lead.clone()];
        all.extend(workers);
        board(&all, &[]).into_iter().find(|r| r.session == "lead").unwrap().state
    };
    assert_eq!(state(vec![worker("w1", Status::Idle, Some("Plan ready."))]), State::Answered, "a finished worker leaves the lead as it is");
    assert_eq!(state(vec![worker("w1", Status::Working, None)]), State::Working);
    let mut asking = worker("w2", Status::Waiting, None);
    asking.questions.push(Question { id: "q".into(), item: None, fields: vec![] });
    assert_eq!(state(vec![asking]), State::NeedsYou, "a worker waiting on the user raises its lead");
}

#[test]
fn a_lead_that_replied_stays_replied_while_parked() {
    let answer = |text: &str| Item {
        at: None,
        id: "a1".into(),
        turn: None,
        kind: ItemKind::Agent { text: text.into(), final_answer: true },
        status: ItemStatus::Done,
    };
    let mut replied = session("r", "/w/a", Status::Offline);
    replied.items.push(answer("The build is green again."));
    assert_eq!(board(&[replied.clone()], &[])[0].state, State::Answered, "parked after its answer: still there to read");
    replied.status = Status::Idle;
    assert_eq!(board(&[replied], &[])[0].state, State::Answered);
    let mut finished = session("f", "/w/b", Status::Offline);
    finished.items.push(answer("All merged.\n\n[zero: done]"));
    assert_eq!(board(&[finished], &[confirmed(note("f", "All merged", Some("done"), None))])[0].state, State::Done);
    let mut quiet = session("q", "/w/c", Status::Offline);
    quiet.items.push(Item {
        at: None,
        id: "u1".into(),
        turn: None,
        kind: ItemKind::User { text: "go on".into(), images: vec![], sent: None, delivery: None },
        status: ItemStatus::Done,
    });
    assert_eq!(board(&[quiet], &[])[0].state, State::Idle, "offline with no answer to read");
}

#[test]
fn a_working_lead_is_working_itself_while_its_worker_waits_on_the_user() {
    let lead = session("lead", "/w", Status::Working);
    let mut worker = session("w1", "/w", Status::Waiting);
    worker.parent = Some("lead".into());
    let mut question = Ask::new(AskKind::Question, "Which colour?", agent("w1"), 600);
    question.id = "q1".into();
    let row = &board(&[lead, worker], &[question])[0];
    assert_eq!((row.state, row.own), (State::NeedsYou, State::Working), "the row sorts as the team needs; the lead's own is its own");
    assert_eq!(row.asks.len(), 1, "the team's asks still show on the row");
}

#[test]
fn a_reply_the_user_has_seen_is_read_for_every_client() {
    use zerod::board::{mark_read, read};
    // Seen, and its answer is still the latest: read at once (the app keeps the chat that's open purple until it's left).
    assert!(read(Some(("answer-1", 1_000)), Some("answer-1"), 1_000));
    assert!(!read(Some(("answer-1", 1_000)), Some("answer-2"), 5_000), "a newer answer is unread");
    assert!(!read(None, Some("answer-1"), 5_000));
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.items.push(Item {
        id: "1".into(),
        turn: None,
        kind: ItemKind::Agent { text: "Just an answer.".into(), final_answer: true },
        status: ItemStatus::Done,
        at: None,
    });
    let mut rows = board(&[lead, session("b", "/work/api", Status::Idle)], &[]);
    assert_eq!(rows.iter().find(|r| r.session == "a").unwrap().state, State::Answered);
    mark_read(&mut rows, &|id| id == "a");
    let a = rows.iter().find(|r| r.session == "a").unwrap();
    assert_eq!((a.state, a.own), (State::Read, State::Read), "Replied still, greyed: read, nothing waiting on the user");
    assert!(
        State::Read > State::Waiting && State::Read < State::Done && State::Done < State::Idle,
        "it sorts with what needs nothing, the done last"
    );
    assert_eq!(
        (serde_json::json!(State::Done), serde_json::json!(State::Waiting)),
        (serde_json::json!("done"), serde_json::json!("waiting"))
    );
}

#[test]
fn a_workers_reply_the_user_has_seen_is_read_as_a_leads_is() {
    use zerod::board::mark_read;
    let answered = |id: &str| {
        let mut task = session(id, "/w", Status::Idle);
        task.parent = Some("lead".into());
        task.items.push(Item {
            id: format!("{id}-1"),
            turn: None,
            kind: ItemKind::Agent { text: "Just an answer.".into(), final_answer: true },
            status: ItemStatus::Done,
            at: None,
        });
        task
    };
    let mut rows = board(&[session("lead", "/w", Status::Working), answered("w1"), answered("w2")], &[]);
    let state = |rows: &[zerod::board::Row], id: &str| rows[0].team.iter().find(|m| m.session == id).unwrap().state;
    assert_eq!(state(&rows, "w1"), State::Answered);
    mark_read(&mut rows, &|id| id == "w1");
    assert_eq!(state(&rows, "w1"), State::Read, "seen: read, on the worker's row as on a lead's");
    assert_eq!(state(&rows, "w2"), State::Answered, "not seen: still unread");
    assert_eq!((rows[0].state, rows[0].own), (State::Working, State::Working), "the lead's own unchanged");
}

#[test]
fn a_done_task_is_archived_once_its_been_done_a_while_counted_from_when_it_said_so() {
    // From when it said it was done (its answer, its note), not from when zerod first saw it: a restart, as an update
    // brings, doesn't start the clock again.
    use zerod::board::due_to_archive;
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.label = Some("Ship it".into());
    let rows = board(&[lead.clone(), session("b", "/work/api", Status::Idle)], &[confirmed(note("a", "Shipped", Some("completed"), None))]);
    let said = |id: &str| (id == "a").then_some(1_000);
    let day = 24 * 3600;
    assert!(due_to_archive(&rows, 1_000, Some(day), &said).is_empty(), "done just now");
    assert!(due_to_archive(&rows, 1_000 + day - 1, Some(day), &said).is_empty());
    assert_eq!(due_to_archive(&rows, 1_000 + day, Some(day), &said), ["a"], "a day on");
    assert!(due_to_archive(&rows, 1_000 + 9 * day, None, &said).is_empty(), "never, if the user says so");
    // Taken up again (not done any more): not due, however long ago it last said done.
    let again = board(&[lead], &[]);
    assert!(due_to_archive(&again, 1_000 + 9 * day, Some(day), &said).is_empty());
}

#[test]
fn an_offline_task_shows_the_state_its_last_answer_left_it_in() {
    // Its process stopped while it waited (parked): it's still waiting on what it said.
    let ended = |text: &str| {
        let mut lead = session("a", "/work/app", Status::Offline);
        lead.items.push(Item {
            id: "1".into(),
            turn: None,
            kind: ItemKind::Agent { text: text.into(), final_answer: true },
            status: ItemStatus::Done,
            at: None,
        });
        board(&[lead], &[])[0].state
    };
    assert_eq!(ended("Hey Arsen, what are we working on?"), State::NeedsYou, "its question is still open");
    assert_eq!(ended("The build is green."), State::Answered);
    assert_eq!(ended("Merged and checked.\n\n[zero: done]"), State::Answered, "done said, not confirmed: a reply to read");
    assert_eq!(ended("Deploying.\n\n[zero: waiting]"), State::Waiting);
}

#[test]
fn zeros_own_lines_after_an_answer_dont_hide_it() {
    // "Paused for Zero's update", "Zero updated: carrying on": Zero's words, not the agent's; its answer still says.
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.items.push(Item {
        id: "1".into(),
        turn: None,
        kind: ItemKind::Agent { text: "What should I look at?".into(), final_answer: true },
        status: ItemStatus::Done,
        at: None,
    });
    lead.items.push(Item {
        id: "2".into(),
        turn: None,
        kind: ItemKind::Notice { text: zerod::daemon::CARRIED.into(), error: false },
        status: ItemStatus::Done,
        at: None,
    });
    assert_eq!(board(&[lead], &[])[0].state, State::NeedsYou);
}

#[test]
fn a_reply_to_a_turn_zero_started_is_quiet() {
    // Unread still (purple), but nothing to tell the user about: Zero passed on an event, or a worker reported.
    let said = |id: &str, text: &str| Item {
        at: None,
        id: id.into(),
        turn: None,
        kind: ItemKind::User { text: text.into(), images: vec![], sent: None, delivery: None },
        status: ItemStatus::Done,
    };
    let answer = |id: &str| Item {
        at: None,
        id: id.into(),
        turn: None,
        kind: ItemKind::Agent { text: "Noted.".into(), final_answer: true },
        status: ItemStatus::Done,
    };
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.items = vec![said("u1", "Is it merged?"), answer("a1")];
    assert!(!board(std::slice::from_ref(&lead), &[])[0].quiet, "a reply to the user's own message");
    lead.items.extend([said("u2", &from_line("zero", "1 new event on what you follow")), answer("a2")]);
    let row = &board(&[lead], &[])[0];
    assert_eq!((row.state, row.quiet), (State::Answered, true));
}

#[test]
fn ending_on_an_ask_already_answered_doesnt_need_the_user() {
    let ended = |asks: &[Ask]| {
        let mut lead = session("a", "/work/app", Status::Idle);
        lead.items.push(Item {
            id: "1".into(),
            turn: None,
            kind: ItemKind::Agent { text: "Nothing new on ENG-1.\n\n[zero: asked k3x9qa]".into(), final_answer: true },
            status: ItemStatus::Done,
            at: None,
        });
        board(&[lead], asks)[0].state
    };
    let mut ask = Ask::new(AskKind::Choice, "Ship it?", agent("a"), 3600);
    ask.id = "k3x9qa".into();
    assert_eq!(ended(std::slice::from_ref(&ask)), State::NeedsYou, "still open: it waits on the user");
    // A command the user ran (`zero run`) under way on their Mac: they've done their part, the output is on its way.
    ask.state = AskState::Running;
    assert_eq!(ended(std::slice::from_ref(&ask)), State::Working, "running: nothing missed");
    ask.state = AskState::Answered;
    assert_eq!(ended(&[ask]), State::Answered, "answered already: the ending is stale, a reply like any other");
}

#[test]
fn a_question_in_the_reply_needs_the_user_whatever_ending_follows() {
    // In a conversation the agent asks in its reply: the row says it waits on the user, so the alert reaches them if
    // they've left, though its ending says done.
    let ended = |text: &str| {
        let mut lead = session("a", "/work/app", Status::Idle);
        lead.items.push(Item {
            id: "1".into(),
            turn: None,
            kind: ItemKind::Agent { text: text.into(), final_answer: true },
            status: ItemStatus::Done,
            at: None,
        });
        board(&[lead], &[])[0].state
    };
    assert_eq!(ended("Three things are left.\n\nWhich do you want to start with?\n\n[zero: done]"), State::NeedsYou);
    assert_eq!(
        ended("## What's next?\n\nThe docs PR, then QA.\n\n[zero: done]"),
        State::Answered,
        "a heading that asks isn't a question to the user (and done unconfirmed is a reply)"
    );
    assert_eq!(
        ended(
            "The issue leaves two questions open:\n- Is the fallback valid?\n- Must \"n/a\" count as none?\n\nI will settle them in the plan.\n\n[zero: waiting]"
        ),
        State::Waiting,
        "questions it lists (the issue's own, quoted) aren't put to the user"
    );
}

#[test]
fn a_lead_keeps_a_row_per_issue_and_the_one_on_the_user_comes_first() {
    // The lead runs several issues at once: each keeps its own row, set by the lead as it changes (`zero issue`), so
    // coming back reads the rows instead of asking it where everything is. Zero keeps when a row turned to the user.
    use zerod::model::{Issue, IssueState};
    let mut lead = session("a", "/work/app", Status::Idle);
    let at = |s: i64| s * 1000;
    lead.apply(Change::Issue { issue: Issue::set(None, "ENG-2", IssueState::Waiting, "CI on app#12", at(100)) });
    lead.apply(Change::Issue { issue: Issue::set(None, "ENG-1", IssueState::You, "merge decision", at(200)) });
    lead.apply(Change::Issue { issue: Issue::set(None, "ENG-3", IssueState::Parked, "waiting on the PM", at(210)) });
    let row = &board(std::slice::from_ref(&lead), &[])[0];
    assert_eq!(
        row.issues.iter().map(|i| i.ticket.as_str()).collect::<Vec<_>>(),
        ["ENG-1", "ENG-2", "ENG-3"],
        "on the user first, parked last"
    );
    assert_eq!(row.state, State::NeedsYou, "an issue on the user is the lead needing them");
    // Moved on: how long it sat on the user is kept, and a row changed only in its words keeps its time.
    let was = lead.issues.iter().find(|i| i.ticket == "ENG-1").cloned();
    let reworded = Issue::set(was.as_ref(), "ENG-1", IssueState::You, "merge decision, CI green now", at(250));
    assert_eq!(reworded.since, at(200), "still on the user since it first was");
    let done = Issue::set(Some(&reworded), "ENG-1", IssueState::Done, "merged", at(500));
    assert_eq!((done.since, done.on_you_ms), (at(500), at(300)), "five minutes on the user, kept");
    lead.apply(Change::Issue { issue: done });
    assert_ne!(board(&[lead], &[])[0].state, State::NeedsYou);
}

#[test]
fn an_issue_moved_off_the_user_drops_what_it_needed_from_them() {
    // A row on the user ("merge, changes or hold") moved back to its agents: what it needed from them no longer stands,
    // or the strip still read "Needs you" over work going on. Its PR and columns stay; a state still on the user keeps it.
    use zerod::model::{Issue, IssueMore, IssueState};
    let at = |s: i64| s * 1000;
    let mut on_you = Issue::set(None, "ENG-1", IssueState::You, "ready to merge", at(100));
    let more = IssueMore { needs: Some("Merge, changes or hold".into()), pr: Some("https://github.com/o/r/pull/1".into()), fields: vec![] };
    more.apply(&mut on_you).unwrap();
    let reworded = Issue::set(Some(&on_you), "ENG-1", IssueState::You, "ready to merge, CI green", at(150));
    assert_eq!(reworded.needs.as_deref(), Some("Merge, changes or hold"), "still on the user: kept");
    let handed = Issue::set(Some(&reworded), "ENG-1", IssueState::Over, "merge it", at(160));
    assert_eq!(handed.needs.as_deref(), Some("Merge, changes or hold"), "over to the user: kept");
    let working = Issue::set(Some(&handed), "ENG-1", IssueState::Working, "advisor on the gaps", at(200));
    assert_eq!(working.needs, None, "back with its agents: nothing needed from the user");
    assert_eq!(working.pr.as_deref(), Some("https://github.com/o/r/pull/1"));
}

#[test]
fn an_issue_keeps_its_steps_for_the_conversation_but_not_for_the_board() {
    // The lead's board in its conversation shows, per issue, the states it went through: a step each time its state or
    // its words change, none for setting it again as it was, the latest few only. The board's rows, sent whole on every
    // change to every client, carry none of them.
    use zerod::model::{Issue, IssueState};
    let at = |s: i64| s * 1000;
    let working = Issue::set(None, "ENG-1", IssueState::Working, "writing the test", at(100));
    let again = Issue::set(Some(&working), "ENG-1", IssueState::Working, "writing the test", at(150));
    let waiting = Issue::set(Some(&again), "ENG-1", IssueState::Waiting, "CI on app#12", at(200));
    let reworded = Issue::set(Some(&waiting), "ENG-1", IssueState::Waiting, "CI on app#12, 3 minutes left", at(250));
    let steps = |i: &Issue| i.history.iter().map(|s| (s.state, s.text.clone(), s.at)).collect::<Vec<_>>();
    assert_eq!(
        steps(&reworded),
        [
            (IssueState::Working, "writing the test".to_string(), at(100)),
            (IssueState::Waiting, "CI on app#12".to_string(), at(200)),
            (IssueState::Waiting, "CI on app#12, 3 minutes left".to_string(), at(250)),
        ],
        "a step for each change, none for the same row set again"
    );
    let mut many = reworded.clone();
    for n in 0..40 {
        many = Issue::set(Some(&many), "ENG-1", IssueState::Working, &format!("step {n}"), at(300 + n));
    }
    assert_eq!(many.history.len(), zerod::model::ISSUE_STEPS, "the latest few only");
    assert_eq!(many.history.last().map(|s| s.text.as_str()), Some("step 39"));

    let mut lead = session("a", "/work/app", Status::Idle);
    lead.apply(Change::Issue { issue: reworded });
    assert_eq!(lead.issues[0].history.len(), 3, "the conversation keeps them");
    let row = &board(std::slice::from_ref(&lead), &[])[0];
    assert!(row.issues[0].history.is_empty(), "the board's row doesn't");
    let sent = serde_json::to_value(&row.issues[0]).unwrap();
    assert!(sent.get("history").is_none(), "nor sends an empty one: {sent}");
}

#[test]
fn a_done_lead_can_be_put_away_once_the_user_has_read_it() {
    // Settings › Archive done tasks: once read (-1), after a while (seconds), or never (0). Unset, a day.
    let settings = |value| zerod::server::Settings { archive_completed: value, ..Default::default() };
    assert_eq!(settings(None).archive_after(), Some(24 * 3600));
    assert_eq!(settings(Some(0)).archive_after(), None);
    assert!(settings(Some(-1)).archive_once_read() && settings(Some(-1)).archive_after() == Some(0), "at once, once read");
    assert!(!settings(Some(3600)).archive_once_read());
}

#[test]
fn a_row_says_which_agent_runs_it_and_when_it_last_moved() {
    // The phone shows each task as Linear shows an issue: its agent's mark, and how long ago it last moved.
    let mut lead = Conversation::new("lead", Provider::Codex, "/work/app");
    let said = |id: &str, at: Option<i64>| Item {
        at,
        id: id.into(),
        turn: None,
        kind: ItemKind::Agent { text: "ok".into(), final_answer: true },
        status: ItemStatus::Done,
    };
    lead.items = vec![said("a1", Some(1_000)), said("a2", Some(5_000)), said("a3", None)];
    let quiet = session("quiet", "/work/other", Status::Idle);
    let rows = board(&[lead, quiet], &[]);
    let row = |id: &str| rows.iter().find(|r| r.session == id).unwrap();
    assert_eq!((row("lead").provider, row("lead").at), (Provider::Codex, Some(5_000)), "its agent, and its latest item's time");
    assert_eq!((row("quiet").provider, row("quiet").at), (Provider::Claude, None), "nothing said yet: no time");
}

#[test]
fn an_asked_ending_without_its_ask_is_no_ending() {
    // "[zero: asked]" names no ask: nothing to wait on, and nothing that could ever clear it. A reply, then; one that
    // asks a question in its words waits on the user, as any.
    let reply = |text: &str| {
        let mut lead = session("lead", "/work/app", Status::Idle);
        lead.items = vec![Item {
            at: None,
            id: "a1".into(),
            turn: None,
            kind: ItemKind::Agent { text: text.into(), final_answer: true },
            status: ItemStatus::Done,
        }];
        board(&[lead], &[])[0].state
    };
    assert_eq!(reply("I'd keep the name for now.\n\n[zero: asked]"), State::Answered);
    assert_eq!(reply("Which do you mostly use?\n\n[zero: asked]"), State::NeedsYou);
    assert_eq!(zerod::board::without_ending("Done for now.\n[zero: asked]"), "Done for now.", "not words to read either");
}

/// The inbox keeps every agent's latest ask, hundreds of them from tasks long archived: the board, built several times
/// a second while a turn streams, looks only at the asks of tasks on it (by name or by reference), and stays quick.
#[test]
fn the_board_stays_quick_with_thousands_of_gone_agents_in_the_inbox() {
    let sessions: Vec<Conversation> = (0..80).map(|i| session(&format!("s{i}"), "/work/app", Status::Idle)).collect();
    let mut asks: Vec<Ask> = (0..6000).map(|i| note(&format!("gone{i}"), "Merged", Some("done"), None)).collect();
    let mut by_name = note("s1", "Named only", Some("waiting"), None);
    by_name.agent.reference = None;
    let mut by_reference = note("s2", "Referenced only", Some("waiting"), None);
    by_reference.agent.name = "claude-7".into();
    asks.extend([by_name, by_reference]);
    let rows = board(&sessions, &asks);
    // Against the same board with none gone, timed in turn so a busy moment slows both: a slow core (a busy machine,
    // background QoS) does. At full speed, about 2 ms against 0.25; a look at each gone ask's words would be many times.
    let (mut took, mut base) = (std::time::Duration::MAX, std::time::Duration::MAX);
    for _ in 0..10 {
        took = took.min(crate::common::quickest(1, || drop(board(&sessions, &asks))));
        base = base.min(crate::common::quickest(1, || drop(board(&sessions, &asks[6000..]))));
    }
    let now = |id: &str| rows.iter().find(|r| r.session == id).and_then(|r| r.now.clone());
    assert_eq!((now("s1").as_deref(), now("s2").as_deref(), now("s3")), (Some("Named only"), Some("Referenced only"), None));
    assert!(took < base * 40, "{took:?} with 6000 gone, {base:?} with none");
}

#[test]
fn the_users_word_that_a_task_is_done_settles_a_turn_that_ended_asking_them() {
    // The agent ended asking the user to do the last of it themselves; they did, and marked the task done: Done, not
    // still Needs you. A question or approval still open keeps it theirs.
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.items.push(Item {
        id: "1".into(),
        turn: None,
        kind: ItemKind::Agent { text: "Could you rotate the key in the dashboard?".into(), final_answer: true },
        status: ItemStatus::Done,
        at: None,
    });
    assert_eq!(board(std::slice::from_ref(&lead), &[])[0].state, State::NeedsYou);
    let marked = || confirmed(note("a", "You marked it done.", Some("done"), None));
    assert_eq!(board(std::slice::from_ref(&lead), &[marked()])[0].state, State::Done);
    let mut open = Ask::new(AskKind::Choice, "Deploy now?", agent("a"), 600);
    open.state = AskState::Waiting;
    assert_eq!(board(&[lead], &[marked(), open])[0].state, State::NeedsYou, "an open ask is still theirs");
}

#[test]
fn marking_a_task_leaves_a_confirmed_note_in_a_sentence() {
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    let agent = zerod::ask::AgentIdentity { name: "zerod-a".into(), host: "mac".into(), ..Default::default() };
    inbox.mark(&agent, "done");
    let note = inbox.asks().into_iter().find(|a| a.agent.name == "zerod-a").expect("a note");
    assert_eq!((note.body.as_str(), note.status.as_deref(), note.confirmed), ("You marked it done.", Some("done"), true));
}

/// The user's own message at `at` seconds, and the agent's answer after it, ending its turn as `ending`.
fn spoke_then_ended(lead: &mut Conversation, at: i64, ending: &str) {
    let item = |id: &str, ms: i64, kind: ItemKind| Item { at: Some(ms), id: id.into(), turn: None, kind, status: ItemStatus::Done };
    lead.items.push(item(
        &format!("u{at}"),
        at * 1000,
        ItemKind::User { text: "How's it going?".into(), images: vec![], sent: None, delivery: None },
    ));
    let answer = format!("Looked into it.\n\n[zero: {ending}]");
    lead.items.push(item(&format!("a{at}"), at * 1000 + 1, ItemKind::Agent { text: answer, final_answer: true }));
}

#[test]
fn an_issue_on_the_user_set_before_they_last_spoke_doesnt_decide_the_task() {
    // Set "you" hours ago; the user has talked to it since and its turns ended working: the row still says you, but the
    // task is as its turn left it. Set (or set again) after the user spoke, it needs them.
    use zerod::model::{Issue, IssueState};
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.apply(Change::Issue { issue: Issue::set(None, "T-1", IssueState::You, "merge decision", 100_000) });
    spoke_then_ended(&mut lead, 200, "working");
    let row = &board(std::slice::from_ref(&lead), &[])[0];
    assert_eq!((row.state, row.issues[0].state), (State::Answered, IssueState::You), "stale: the turn's own state");
    let was = lead.issues[0].clone();
    lead.apply(Change::Issue { issue: Issue::set(Some(&was), "T-1", IssueState::You, "merge decision", 300_000) });
    assert_eq!(board(&[lead], &[])[0].state, State::NeedsYou, "set again after the user spoke: it needs them");
}

#[test]
fn an_issue_handed_over_is_the_users_to_do() {
    // `zero issue T-2 over "…"`: done on the agents' side, the next step the user's (review, merge, deploy): Over to
    // you, a to-do rather than a decision; an issue on the user still comes first, and nothing old decides it.
    use zerod::model::{Issue, IssueState};
    assert_eq!(IssueState::named("over"), Some(IssueState::Over));
    let mut lead = session("a", "/work/app", Status::Idle);
    lead.apply(Change::Issue { issue: Issue::set(None, "T-3", IssueState::Waiting, "CI", 50_000) });
    lead.apply(Change::Issue { issue: Issue::set(None, "T-2", IssueState::Over, "review and merge #12", 100_000) });
    spoke_then_ended(&mut lead, 90, "working");
    let row = &board(std::slice::from_ref(&lead), &[])[0];
    assert_eq!((row.state, row.needs.as_deref()), (State::Handed, Some("T-2: review and merge #12")));
    assert_eq!(row.issues.iter().map(|i| i.ticket.as_str()).collect::<Vec<_>>(), ["T-2", "T-3"], "on the user first");
    let mut deciding = lead.clone();
    deciding.apply(Change::Issue { issue: Issue::set(None, "T-1", IssueState::You, "which fix?", 110_000) });
    assert_eq!(board(&[deciding], &[])[0].state, State::NeedsYou, "a decision comes before a to-do");
    // The user's word since doesn't take it: it's their to-do until its agent moves the issue on (the user, 2026-12-07:
    // "why is there no over to you icon like there previously was?").
    spoke_then_ended(&mut lead, 200, "working");
    assert_eq!(board(std::slice::from_ref(&lead), &[])[0].state, State::Handed, "still theirs after they spoke");
    lead.apply(Change::Issue { issue: Issue::set(None, "T-2", IssueState::Done, "merged", 300_000) });
    assert_ne!(board(&[lead], &[])[0].state, State::Handed, "moved on by its agent: no longer over");
}

#[test]
fn what_is_over_to_the_user_stands_through_turns_zero_started_until_they_speak() {
    // `zero note "PR ready" --needs "merge #12"`, then an event it follows wakes it: still over to the user.
    let mut lead = session("a", "/work/app", Status::Idle);
    let mut handed = note("a", "PR ready", None, Some("merge #12"));
    handed.created_at = zerod::ask::Time(1_000);
    lead.items.push(Item {
        at: Some(1_100_000),
        id: "u1".into(),
        turn: None,
        kind: ItemKind::User { text: from_line("zero", "1 new event on what you follow"), images: vec![], sent: None, delivery: None },
        status: ItemStatus::Done,
    });
    let asks = [handed, dot("Working", None), dot("Done", Some("done"))];
    assert_eq!(board(&[lead.clone()], &asks)[0].state, State::Handed);
    spoke_then_ended(&mut lead, 1_200, "working");
    assert_ne!(board(&[lead], &asks)[0].state, State::Handed, "the user's own word since: theirs to settle again");
}

/// A worker of `lead` whose last turn ended on `answer`.
fn answered(id: &str, lead: &str, answer: &str) -> Conversation {
    let mut worker = session(id, "/work/app", Status::Idle);
    worker.parent = Some(lead.into());
    worker.items.push(Item {
        id: format!("{id}-answer"),
        turn: None,
        status: ItemStatus::Done,
        at: None,
        kind: ItemKind::Agent { text: answer.into(), final_answer: true },
    });
    worker
}

#[test]
fn a_task_between_turns_with_a_background_run_waits_on_it() {
    // Its turn ended with a command it started in the background still running: its CLI wakes it when that finishes.
    use zerod::board::mark_background;
    let worker = answered("w", "a", "Started the suite.");
    let mut rows = board(&[session("a", "/work/app", Status::Idle), worker], &[]);
    mark_background(&mut rows, &|id| id == "w");
    assert_eq!(rows[0].team[0].state, State::Waiting);
    assert_eq!((rows[0].state, rows[0].own), (State::Idle, State::Idle), "a worker waiting says nothing of its lead");
    mark_background(&mut rows, &|_| true);
    assert_eq!((rows[0].state, rows[0].own), (State::Waiting, State::Waiting), "a lead the same way");
}

#[test]
fn a_finished_worker_is_due_to_be_put_away_a_while_after_its_answer() {
    use zerod::board::finished_workers;
    let mut question = Ask::new(AskKind::Question, "Merge it?", agent("open"), 600);
    question.id = "q1".into();
    let rows = board(
        &[
            session("a", "/work/app", Status::Idle),
            answered("done", "a", "All 4 files listed."),
            answered("confirmed", "a", "Shipped.\n\n[zero: done]"),
            answered("waiting", "a", "CI is down.\n\n[zero: waiting]"),
            answered("asked", "a", "Which colour?\n\n[zero: asked n25cmk]"),
            answered("open", "a", "Listed, merge it?"),
        ],
        &[question],
    );
    let said = |_: &str| Some(1_000);
    let hour = 3600;
    assert!(finished_workers(&rows, 1_000 + hour - 1, hour, &said).is_empty(), "not yet");
    assert_eq!(finished_workers(&rows, 1_000 + hour, hour, &said), ["confirmed", "done"], "only those that finished, nothing open");
    assert!(finished_workers(&rows, 1_000 + hour, hour, &|_| None).is_empty(), "not known to have said so: not due");
}

#[test]
fn a_task_open_in_the_users_terminal_is_in_terminal_whatever_it_last_said() {
    let mut open = session("open", "/w/a", Status::Offline);
    open.terminal = Some(Opened { id: "4242".into(), mark: 0 });
    let rows = board(&[open, session("idle", "/w/b", Status::Idle)], &[note("open", "Ready to ship?", None, None)]);
    let states: Vec<(&str, State, State)> = rows.iter().map(|r| (r.session.as_str(), r.state, r.own)).collect();
    assert_eq!(
        states,
        [("open", State::InTerminal, State::InTerminal), ("idle", State::Idle, State::Idle)],
        "the user has it in their terminal, as near the top as work under way"
    );
}
