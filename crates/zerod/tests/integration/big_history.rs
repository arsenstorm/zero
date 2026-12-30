//! A task with a long history (a design task's 27 MB transcript, screenshots and all) opened from another machine:
//! what it costs, and that nothing else on the link waits behind it.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::federation::{mac_with, pair, plug};
use crate::tunnel::call;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const ID: &str = "01a2a36c015a0560";

/// A Claude task's transcript as zerod keeps it, about 27 MB: `turns` of your messages, each answered by `steps` Paper
/// calls (a page of HTML each, a screenshot every other one), the last turn `last` steps long.
fn seed(home: &Path, turns: usize, steps: usize, last: usize) {
    seed_task(home, ID, None, turns, steps, last)
}

/// A task `id` (under `lead` if given) with such a transcript.
pub(crate) fn seed_task(home: &Path, id: &str, lead: Option<&str>, turns: usize, steps: usize, last: usize) {
    let dir = home.join("sessions").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let meta = json!({"id": id, "provider": "claude", "cwd": home, "thread": null, "parent": lead});
    std::fs::write(dir.join("meta.json"), meta.to_string()).unwrap();
    let html = format!("<div class=\"screen\">{}</div>", "<p>Row of the screen</p>".repeat(500));
    let png = "iVBORw0KGgo".repeat(2300);
    let mut lines = String::new();
    let mut push = |entry: Value| {
        lines += &entry.to_string();
        lines.push('\n');
    };
    let mut tool = 0;
    for turn in 0..turns {
        let uuid = format!("00000000-0000-0000-0000-{turn:012}");
        push(json!({"out": {"type": "user", "uuid": uuid, "message": {"role": "user", "content": format!("Screen {turn}")}}, "at": turn}));
        for step in 0..if turn + 1 == turns { last } else { steps } {
            tool += 1;
            let id = format!("toolu_{tool}");
            let input = json!({"html": html, "targetNodeId": format!("n{step}")});
            push(json!({"in": {"type": "assistant", "message": {"id": format!("m{tool}"), "role": "assistant",
                "content": [{"type": "tool_use", "id": id, "name": "mcp__paper__write_html", "input": input}]}}}));
            let mut content = vec![json!({"type": "text", "text": "Written"})];
            if step % 2 == 0 {
                content.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": png}}));
            }
            push(
                json!({"in": {"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": content}]}}}),
            );
        }
        push(json!({"in": {"type": "assistant", "message": {"id": format!("a{turn}"), "role": "assistant",
            "content": [{"type": "text", "text": format!("Screen {turn} is done.")}]}}}));
        push(json!({"in": {"type": "result", "subtype": "success", "is_error": false, "result": format!("Screen {turn} is done.")}}));
    }
    std::fs::write(dir.join("transcript.jsonl"), lines).unwrap();
}

/// Asks `request` on `socket` and gives its answer, how many bytes it was, and how long it took.
pub(crate) async fn timed(socket: &Path, mut request: Value) -> (Result<Value, String>, usize, Duration) {
    let (read, mut write) = tokio::net::UnixStream::connect(socket).await.unwrap().into_split();
    request["id"] = json!(1);
    let asked = Instant::now();
    write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
    let mut lines = BufReader::new(read).lines();
    loop {
        let line = tokio::time::timeout(Duration::from_secs(60), lines.next_line()).await.expect("an answer").unwrap().unwrap();
        let answer: Value = serde_json::from_str(&line).unwrap();
        if answer["id"] == 1 {
            let result = if answer["ok"] == true { Ok(answer["result"].clone()) } else { Err(answer["error"].to_string()) };
            return (result, line.len(), asked.elapsed());
        }
    }
}

#[tokio::test]
async fn a_long_history_opens_small_and_fast_from_another_machine() {
    let a = crate::federation::mac("big-history-a").await;
    let b = mac_with("big-history-b", |home| seed(home, 116, 11, 93)).await;
    let size = std::fs::metadata(b.home.join("sessions").join(ID).join("transcript.jsonl")).unwrap().len();
    eprintln!("transcript: {} MB", size >> 20);
    pair(&a, &b);
    let _plug = plug(&a, &b);
    let small = b.task().await;
    let theirs = format!("{ID}@{}", b.short());
    let small_there = format!("{small}@{}", b.short());
    for _ in 0..500 {
        let list = call(&a.socket, json!({"op": "list", "macs": true})).await.unwrap();
        if list.as_array().unwrap().iter().any(|s| s["id"] == theirs) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }

    let (here, here_bytes, here_took) = timed(&b.socket, json!({"op": "recent", "session": ID})).await;
    let here = here.unwrap();
    eprintln!(
        "recent on its machine: {here_bytes} bytes, {} items, in {here_took:?}",
        here["conversation"]["items"].as_array().unwrap().len()
    );

    // Opened from A, and meanwhile a small request for another task there (a `zero send`'s kind).
    let opening = tokio::spawn({
        let socket = a.socket.clone();
        let theirs = theirs.clone();
        async move { timed(&socket, json!({"op": "recent", "session": theirs})).await }
    });
    let (beside, _, beside_took) = timed(&a.socket, json!({"op": "result", "session": small_there})).await;
    let (there, there_bytes, there_took) = opening.await.unwrap();
    beside.unwrap();
    let there = there.unwrap();
    eprintln!(
        "recent from A: {there_bytes} bytes, {} items, in {there_took:?}; beside it: {beside_took:?}",
        there["conversation"]["items"].as_array().unwrap().len()
    );
    assert!(there_bytes < here_bytes + 1024, "the link adds nothing to it: {there_bytes} bytes, {here_bytes} on its machine");
    // Well inside the 15 s a page waits for it (web/src/lib/zero.ts WAIT.answer), on a busy build machine too.
    assert!(there_took < Duration::from_secs(5), "{there_took:?}");
    assert!(beside_took < Duration::from_secs(5), "nothing waits behind it: {beside_took:?}");
}
