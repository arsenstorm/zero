//! What a streaming turn costs zerod per piece of text: it mustn't grow with the conversation (a long task's thousands
//! of items copied for every word kept zerod at several percent of a core while agents worked).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::common::temp_dir;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use zerod::daemon::{Daemon, Options, Runtime};
use zerod::model::*;

fn silent(started: Arc<Mutex<Vec<tokio::io::DuplexStream>>>) -> Runtime {
    Arc::new(move |_, _, _| {
        let (zero_side, runtime_side) = tokio::io::duplex(1 << 20);
        started.lock().unwrap().push(runtime_side);
        let (read, write) = tokio::io::split(zero_side);
        Ok(zerod::session::Transport::new(read, write))
    })
}

/// How long `pieces` streamed words take to reach a session that already holds `items` items.
async fn stream(name: &str, items: usize, pieces: usize) -> Duration {
    let home = temp_dir(name);
    let started = Arc::new(Mutex::new(vec![]));
    let daemon = Daemon::open(&home.join("zerod"), silent(started.clone())).unwrap();
    let id = daemon.start(Provider::Claude, "go", Options { cwd: Some(home.to_str().unwrap().into()), ..Default::default() }).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let session = daemon.session(&id).unwrap();
    for n in 0..items {
        let kind = ItemKind::Agent { text: format!("{n} {}", "x".repeat(2000)), final_answer: false };
        session.change(Change::Item { item: Item { at: None, id: format!("old-{n}"), turn: None, kind, status: ItemStatus::Done } });
    }
    let mut runtime = started.lock().unwrap().remove(0);
    let event = |event: serde_json::Value| json!({"type": "stream_event", "api_message_id": "m1", "event": event}).to_string() + "\n";
    let mut lines = event(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}));
    for _ in 0..pieces {
        lines += &event(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "w "}}));
    }
    let mut heard = daemon.subscribe();
    let began = Instant::now();
    runtime.write_all(lines.as_bytes()).await.unwrap();
    let mut deltas = 0;
    while deltas < pieces {
        if let Change::Delta { .. } = heard.recv().await.unwrap().change {
            deltas += 1
        }
    }
    // One thread: the daemon's own listener runs its last few before this wakes.
    tokio::time::sleep(Duration::from_millis(1)).await;
    began.elapsed()
}

#[tokio::test]
async fn streaming_costs_the_same_however_long_the_conversation() {
    let short = stream("perf-short", 0, 2000).await;
    let long = stream("perf-long", 3000, 2000).await;
    eprintln!("2000 pieces: {short:?} into an empty conversation, {long:?} into one of 3000 items");
    assert!(long < short * 4 + Duration::from_millis(200), "{long:?} against {short:?}");
}

#[tokio::test]
async fn the_inbox_looking_at_who_still_runs_leaves_a_parked_task_out_of_memory() {
    // Every few seconds, for every task with an ask: a task the user hasn't opened stays a summary on disk.
    use zerod::inbox::Runtime as _;
    let home = temp_dir("perf-liveness");
    let (events, _) = tokio::sync::broadcast::channel(16);
    let dir = home.join("zerod/sessions/s1");
    let session = zerod::session::Session::new(Conversation::new("s1", Provider::Claude, "/w"), Some(dir), events).unwrap();
    session.change(Change::Named { label: Some("Release".into()), ticket: None });
    session.change(Change::Status { status: Status::Offline, turn: None, error: None });
    drop(session);
    let daemon = Daemon::open(&home.join("zerod"), silent(Default::default())).unwrap();
    let agent = zerod::ask::AgentIdentity {
        name: "zerod-s1".into(),
        runtime: Some("zerod".into()),
        reference: Some("s1".into()),
        ..Default::default()
    };
    let sessions = zerod::daemon::Sessions::of(&daemon);
    let agents = [agent.clone()];
    assert_eq!(sessions.offline(&agents).await.len(), 1);
    assert!(sessions.gone(&agents).await.is_empty());
    assert_eq!(sessions.display_name(&agent).await.as_deref(), Some("Release"));
    assert!(!daemon.session("s1").unwrap().is_loaded(), "read from its summary, not loaded");
}

/// A long task's replay adds tens of thousands of items, each new: each costs the same however many came before (a look
/// through every earlier one for each made a 300 MB transcript's replay take 3.6 s, its parsing 0.3 of it).
#[test]
fn adding_an_item_costs_the_same_however_many_came_before() {
    let add = |count: usize| {
        let mut conversation = Conversation::new("s", Provider::Claude, "/w");
        crate::common::quickest(1, || {
            conversation.items.clear();
            for n in 0..count {
                let kind = ItemKind::Agent { text: String::new(), final_answer: false };
                conversation
                    .apply(Change::Item { item: Item { at: None, id: format!("item-{n}"), turn: None, kind, status: ItemStatus::Done } });
            }
        })
    };
    // Timed in turn, the quickest of each: a busy machine slows some runs. Eight times as many: about eight times as
    // long; a look through every earlier item for each, 64.
    let (mut some, mut many) = (Duration::MAX, Duration::MAX);
    for _ in 0..3 {
        some = some.min(add(10_000));
        many = many.min(add(80_000));
    }
    eprintln!("10,000 items added in {some:?}, 80,000 in {many:?}");
    assert!(many < some * 30, "{many:?} for eight times as many as in {some:?}");
}

/// A lead's id, and its workers'.
fn lead_id(n: usize) -> String {
    format!("01a3{n:08x}0000")
}

/// The user's Mac at its size on 30 Dec 2026 (164 tasks, transcripts up to 486 MB), scaled: 30 leads of 4 workers each,
/// three big leads of `ZERO_PERF_MB` (300) MB, a few hundred asks of tasks on the board and thousands long gone. Each op
/// timed on its own, then the user's freeze: one connection opens a big task the others don't touch while they ask for
/// the board, the list and another task. Slow (it writes and replays GBs): `--ignored --nocapture`, in release.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore]
async fn every_op_answers_quickly_with_150_tasks_and_big_transcripts() {
    use crate::big_history::{seed_task, timed};
    let mb: usize = std::env::var("ZERO_PERF_MB").ok().and_then(|m| m.parse().ok()).unwrap_or(300);
    let big = ["01a3b16000000001", "01a3b16000000002", "01a3b16000000003"];
    let home = temp_dir("perf-load");
    let began = Instant::now();
    for lead in 0..30 {
        seed_task(&home, &lead_id(lead), None, 6, 1, 1);
        for worker in 1..=4 {
            seed_task(&home, &format!("01a3{lead:08x}000{worker}"), Some(&lead_id(lead)), 6, 1, 1);
        }
    }
    for id in big {
        seed_like_the_users(&home, id, mb);
    }
    let size = std::fs::metadata(home.join("sessions").join(big[0]).join("transcript.jsonl")).unwrap().len();
    eprintln!("seeded in {:?}; each big transcript {} MB", began.elapsed(), size >> 20);
    // A big transcript's lines parsed alone, as a replay's floor.
    let parse = Instant::now();
    let text = std::fs::read_to_string(home.join("sessions").join(big[0]).join("transcript.jsonl")).unwrap();
    let read = parse.elapsed();
    let values = text.lines().filter(|l| serde_json::from_str::<serde_json::Value>(l).is_ok()).count();
    eprintln!("a big transcript read in {read:?}, its {values} lines parsed in {:?}", parse.elapsed() - read);
    drop(text);
    // The user's inbox (30 Dec 2026): 22,162 asks in 60 MB, notes, choices and runs, up to 1,740 for one agent. Here
    // 60 for each task on the board, a third each of notes, choices and runs, all answered but one choice (one lead
    // with 1,740 notes), and 12,000 of agents long gone: kept in asks.jsonl, as the inbox loads them.
    let body = "What the agent said about where it is. ".repeat(60);
    let mut lines = String::new();
    let mut asked = |session: &str, kind: zerod::ask::AskKind, n: usize| {
        let mut ask = zerod::ask::Ask::new(kind, "Update", agent(session), 0);
        // A note is a line (`zero note`); a choice or a run carries the words around it.
        ask.body = if kind == zerod::ask::AskKind::Note { format!("Step {n}: running the suite") } else { format!("{n} {body}") };
        ask.status = (kind == zerod::ask::AskKind::Note).then(|| "working".into());
        if n != 1 {
            ask.state = zerod::ask::AskState::Answered;
        }
        lines += &(serde_json::to_string(&ask).unwrap() + "\n");
    };
    for lead in 0..30 {
        for task in std::iter::once(lead_id(lead)).chain((1..=4).map(|w| format!("01a3{lead:08x}000{w}"))) {
            for n in 0..60 {
                asked(&task, [zerod::ask::AskKind::Note, zerod::ask::AskKind::Choice, zerod::ask::AskKind::Run][n % 3], n);
            }
        }
    }
    for n in 0..1740 {
        asked(&lead_id(3), zerod::ask::AskKind::Note, n + 60);
    }
    for n in 0..12_000 {
        asked(&format!("gone{}", n % 1500), zerod::ask::AskKind::Note, n);
    }
    std::fs::write(home.join("asks.jsonl"), lines).unwrap();
    let began = Instant::now();
    let mut zerod = crate::tunnel::zerod_in(&home);
    zerod.inbox = zerod::inbox::Inbox::open(Some(home.join("asks.jsonl")), vec![]);
    eprintln!("{} asks in the inbox", zerod.inbox.asks().len());
    let (socket, zerod) = crate::tunnel::served(&home, zerod).await;
    eprintln!("opened (every task replayed and parked) in {:?}", began.elapsed());
    let mut took: Vec<(String, Duration)> = vec![];
    let mut time = async |name: &str, request: serde_json::Value, runs: usize| {
        let mut best = Duration::MAX;
        for _ in 0..runs {
            let (answer, bytes, spent) = timed(&socket, request.clone()).await;
            answer.unwrap_or_else(|e| panic!("{name}: {e}"));
            best = best.min(spent);
            eprintln!("{name}: {spent:?}, {bytes} bytes");
        }
        took.push((name.into(), best));
    };
    let small = lead_id(7);
    time("board", json!({"op": "board"}), 5).await;
    time("list", json!({"op": "list"}), 5).await;
    time("list with macs (zero tasks)", json!({"op": "list", "macs": true}), 3).await;
    time("recent, a small task", json!({"op": "recent", "session": small}), 3).await;
    time("outline, a small task", json!({"op": "outline", "session": small}), 3).await;
    time("get, a small task", json!({"op": "get", "session": small}), 3).await;
    // Opening a big task the way a page does: its latest items, then its rail.
    time("recent, a big task", json!({"op": "recent", "session": big[0]}), 1).await;
    time("outline, a big task (first)", json!({"op": "outline", "session": big[0]}), 1).await;
    time("items, a big task (first: it replays)", json!({"op": "items", "session": big[0], "limit": 60}), 1).await;
    time("window, a big task", json!({"op": "window", "session": big[0], "limit": 60}), 3).await;

    // The board's build alone, in process, and the part of it that reads each task's next.json.
    let build = (0..20)
        .map(|_| {
            let began = Instant::now();
            // `done` reads the board, worked out afresh.
            zerod.done(&small);
            began.elapsed()
        })
        .min()
        .unwrap();
    took.push(("board build, in process (quickest of 20)".into(), build));
    let ids: Vec<String> = zerod.daemon.sessions().iter().map(|s| s.id()).collect();
    let nexts = Instant::now();
    for id in &ids {
        zerod.daemon.next(id);
    }
    took.push((format!("{} next.json reads", ids.len()), nexts.elapsed()));

    // Every task looked up by id, as ops and sweeps do in loops: 100 rounds.
    let ids: Vec<String> = zerod.daemon.sessions().iter().map(|s| s.id()).collect();
    let lookups = {
        let (daemon, ids) = (zerod.daemon.clone(), ids.clone());
        move || {
            let began = Instant::now();
            for id in &ids {
                daemon.session(id).unwrap();
            }
            began.elapsed()
        }
    };
    let rounds = Instant::now();
    for _ in 0..100 {
        lookups();
    }
    took.push((format!("{} lookups by id, 100 rounds", ids.len()), rounds.elapsed()));

    // The freeze: another big task opened (its rail, then a page of items) while the others ask for what they show.
    let opening = tokio::spawn({
        let socket = socket.clone();
        async move {
            let (_, _, rail) = timed(&socket, json!({"op": "outline", "session": big[1]})).await;
            let (_, _, page) = timed(&socket, json!({"op": "items", "session": big[1], "limit": 60})).await;
            rail + page
        }
    });
    // A thread's sleep, not the runtime's: its timer waits on a worker, which a replay there holds.
    std::thread::sleep(Duration::from_millis(50));
    let beside =
        [json!({"op": "board"}), json!({"op": "list"}), json!({"op": "recent", "session": small}), json!({"op": "get", "session": small})];
    let looked = tokio::task::spawn_blocking(lookups);
    // Asked from threads of their own, off zerod's runtime: a client on it would stall with it and see nothing.
    let asking: Vec<_> = beside
        .iter()
        .map(|request| {
            let (socket, request) = (socket.clone(), request.clone());
            std::thread::spawn(move || asked_blocking(&socket, request))
        })
        .collect();
    let waits: Vec<Duration> = asking.into_iter().map(|t| t.join().unwrap()).collect();
    let looked = looked.await.unwrap();
    took.push(("every task looked up while a big task opens".into(), looked));
    let opened = opening.await.unwrap();
    eprintln!("another big task opened in {opened:?}");
    for (request, spent) in beside.iter().zip(waits) {
        eprintln!("meanwhile {}: {spent:?}", request["op"]);
        took.push((format!("{} while a big task opens", request["op"]), spent));
    }

    // What a permissions check or a label reads of a parked big task: its summary (a whole `get` replays it, as above).
    let summary = Instant::now();
    assert!(zerod.daemon.summary(big[2]).is_some());
    took.push(("a parked big task's fields (summary)".into(), summary.elapsed()));

    // A write to a third big task, parked (a worker's report to its lead), and the board asked meanwhile.
    let session = zerod.daemon.session(big[2]).unwrap();
    let writing = std::thread::spawn(move || {
        let began = Instant::now();
        session.report("A worker's report");
        began.elapsed()
    });
    std::thread::sleep(Duration::from_millis(50));
    took.push(("board while a big task takes a write".into(), asked_blocking(&socket, json!({"op": "board"}))));
    eprintln!("the write took {:?}", writing.join().unwrap());

    // Eight clients subscribed (tabs, phones, the Mac), and the notices Zero sends as pads, workspaces and browsers
    // change: what each costs zerod in CPU, every feed's board with it.
    let mut feeds = vec![];
    for _ in 0..8 {
        let (read, mut write) = tokio::net::UnixStream::connect(&socket).await.unwrap().into_split();
        write.write_all(b"{\"id\": 1, \"op\": \"subscribe\", \"lazy\": true}\n").await.unwrap();
        feeds.push(tokio::spawn(async move {
            let _write = write;
            let mut lines = tokio::io::AsyncBufReadExt::lines(tokio::io::BufReader::new(read));
            while let Ok(Some(_)) = lines.next_line().await {}
        }));
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let cpu = || {
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
        let time = |t: libc::timeval| Duration::from_secs(t.tv_sec as u64) + Duration::from_micros(t.tv_usec as u64);
        time(usage.ru_utime) + time(usage.ru_stime)
    };
    let before = cpu();
    for _ in 0..50 {
        let _ = zerod.notices.send("pads");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    took.push(("CPU per notice, 8 clients subscribed".into(), (cpu() - before) / 50));
    feeds.iter().for_each(|f| f.abort());

    eprintln!("\n| op | ms |\n|---|---|");
    for (name, spent) in &took {
        eprintln!("| {name} | {:.1} |", spent.as_secs_f64() * 1000.0);
    }
    // Scrolling back past what a parked task keeps replays its transcript: off every lock and the runtime, and quick
    // for its size, but not 100 ms.
    let budget = |name: &str| Duration::from_millis(if name.contains("replays") { 1000 } else { 100 });
    let slow: Vec<_> = took.iter().filter(|(name, spent)| *spent > budget(name)).collect();
    assert!(slow.is_empty(), "over budget: {slow:?}");
}

/// A Claude task's transcript of about `mb` MB shaped as the user's 486 MB one (30 Dec 2026): per stretch of 73 lines,
/// its CLI's start (`init`, about 76 KB: its tools, agents and MCP servers; 277 MB of the 486), 37 `thinking_tokens`
/// counts, status lines, a few streamed pieces, tool calls with their output, and an answer.
fn seed_like_the_users(home: &std::path::Path, id: &str, mb: usize) {
    use std::io::Write;
    let dir = home.join("sessions").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("meta.json"), json!({"id": id, "provider": "claude", "cwd": home, "thread": null}).to_string()).unwrap();
    let mut file = std::io::BufWriter::new(std::fs::File::create(dir.join("transcript.jsonl")).unwrap());
    let tools: Vec<String> = (0..400).map(|n| format!("mcp__server_{}__tool_number_{n}", n % 30)).collect();
    let servers: Vec<_> = (0..30).map(|n| json!({"name": format!("server_{n}"), "status": "connected"})).collect();
    let agents: Vec<String> = (0..150).map(|n| format!("agent-{n}: {}", "Does a kind of work. ".repeat(20))).collect();
    let init = json!({"in": {"type": "system", "subtype": "init", "session_id": id, "model": "claude-opus-5-5", "tools": tools,
        "mcp_servers": servers, "agents": agents, "capabilities": ["interrupt_send_now_v1"], "cwd": home}})
    .to_string();
    let output = "line of a command's output\n".repeat(200);
    let (mut written, mut turn, mut tool) = (0, 0, 0);
    while written < mb << 20 {
        let mut lines = vec![
            json!({"out": {"type": "user", "uuid": format!("00000000-0000-0000-0000-{turn:012}"),
                "message": {"role": "user", "content": format!("Step {turn}")}}, "at": turn})
            .to_string(),
            init.clone(),
        ];
        for n in 0..37 {
            lines.push(
                json!({"in": {"type": "system", "subtype": "thinking_tokens", "estimated_tokens": n * 40,
                "estimated_tokens_delta": 40, "session_id": id, "uuid": format!("t{turn}-{n}")}})
                .to_string(),
            );
        }
        for status in ["requesting", "thinking", "requesting"] {
            lines.push(json!({"in": {"type": "system", "subtype": "status", "status": status, "session_id": id}}).to_string());
        }
        for _ in 0..12 {
            tool += 1;
            let call = format!("toolu_{tool}");
            lines.push(
                json!({"in": {"type": "assistant", "message": {"id": format!("m{tool}"), "role": "assistant",
                "content": [{"type": "tool_use", "id": call, "name": "Bash", "input": {"command": "cargo test"}}]}}})
                .to_string(),
            );
            lines.push(
                json!({"in": {"type": "user", "message": {"role": "user",
                "content": [{"type": "tool_result", "tool_use_id": call, "content": output}]}}})
                .to_string(),
            );
        }
        lines.push(
            json!({"in": {"type": "assistant", "message": {"id": format!("a{turn}"), "role": "assistant",
            "content": [{"type": "text", "text": format!("Step {turn} is done.")}]}}})
            .to_string(),
        );
        lines.push(
            json!({"in": {"type": "result", "subtype": "success", "is_error": false, "result": format!("Step {turn} is done.")}})
                .to_string(),
        );
        for line in lines {
            written += line.len() + 1;
            writeln!(file, "{line}").unwrap();
        }
        turn += 1;
    }
}

/// How long `request` takes to answer, asked over a plain socket on the calling thread.
fn asked_blocking(socket: &std::path::Path, mut request: serde_json::Value) -> Duration {
    use std::io::{BufRead, Write};
    let stream = std::os::unix::net::UnixStream::connect(socket).unwrap();
    request["id"] = json!(1);
    let began = Instant::now();
    (&stream).write_all(format!("{request}\n").as_bytes()).unwrap();
    for line in std::io::BufReader::new(&stream).lines() {
        let answer: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        if answer["id"] == 1 {
            assert_eq!(answer["ok"], true, "{answer}");
            return began.elapsed();
        }
    }
    panic!("no answer to {request}")
}

fn agent(session: &str) -> zerod::ask::AgentIdentity {
    zerod::ask::AgentIdentity {
        name: format!("zerod-{session}"),
        host: "mac".into(),
        runtime: Some("zerod".into()),
        reference: Some(session.into()),
        ..Default::default()
    }
}

/// A write to a parked task replays it outside its lock, for as long as a big transcript takes: an archive meanwhile
/// waits for that write to land before it moves the task's folder, so the write isn't lost with nowhere to go.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_write_replaying_a_parked_task_lands_before_an_archive_moves_it() {
    let home = temp_dir("perf-archive-write");
    seed_like_the_users(&home.join("zerod"), "01a3a2c41e000001", 20);
    let daemon = Daemon::open(&home.join("zerod"), silent(Default::default())).unwrap();
    let session = daemon.session("01a3a2c41e000001").unwrap();
    assert!(!session.is_loaded());
    let writing = std::thread::spawn(move || session.report("A report written while it was put away"));
    tokio::time::sleep(Duration::from_millis(30)).await;
    daemon.archive("01a3a2c41e000001").await.unwrap();
    writing.join().unwrap();
    let kept = std::fs::read_to_string(home.join("zerod/archive/01a3a2c41e000001/transcript.jsonl")).unwrap();
    assert!(kept.contains("A report written while it was put away"), "the report is in the archived transcript");
}
