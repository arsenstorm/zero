//! A stand-in agent for zero-beta's checks (`zero-beta serve --fake-agent`): every task's runtime is this script, in
//! zerod's own process, speaking Claude Code's stream-json, so the web UI's end-to-end run drives a real zero-beta
//! without a provider. Each message it gets, it answers by streaming "Fake reply to: <the message's first line>" word by
//! word. A message with "ask me" in it asks first, as an agent's `zero ask` does (a choice, Yes or No, on zerod's
//! CLI socket), and its reply says what was chosen.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream, WriteHalf};

use crate::daemon::Runtime;
use crate::session::Transport;

/// Every session started plays the fake; `cli` is zerod's CLI socket, where it asks.
pub fn runtime(cli: PathBuf, pace: Duration) -> Runtime {
    Arc::new(move |conversation, _, _| {
        let (zero_side, agent_side) = tokio::io::duplex(1 << 20);
        let (read, write) = tokio::io::split(zero_side);
        tokio::spawn(agent(agent_side, conversation.id.clone(), cli.clone(), pace));
        Ok(Transport::new(read, write))
    })
}

async fn say(out: &mut WriteHalf<DuplexStream>, message: Value) -> bool {
    let mut line = message.to_string().into_bytes();
    line.push(b'\n');
    out.write_all(&line).await.is_ok()
}

async fn agent(stream: DuplexStream, session: String, cli: PathBuf, pace: Duration) {
    let (read, mut out) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    let thread = format!("fake-{session}");
    let mut messages = 0;
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let said = match message["type"].as_str() {
            Some("control_request") => {
                let answer = json!({"subtype": "success", "request_id": message["request_id"], "response": {}});
                say(&mut out, json!({"type": "control_response", "response": answer})).await
            }
            Some("user") => {
                messages += 1;
                let text = words(&message["message"]["content"]);
                let reply = match text.to_lowercase().contains("ask me") {
                    true => match ask(&cli, &session).await {
                        Ok(answer) => format!("You chose {answer}."),
                        Err(error) => format!("I couldn't ask: {error}"),
                    },
                    false => format!("Fake reply to: {}", text.lines().next().unwrap_or("").trim()),
                };
                reply_with(&mut out, &thread, &format!("msg_fake_{messages}"), &reply, pace).await
            }
            _ => true,
        };
        if !said {
            return;
        }
    }
}

/// A user message's words: a string, or its text blocks.
fn words(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// A turn of Claude Code's: its start, the text a word at a time, the finished message, the result.
async fn reply_with<W: AsyncWrite + Unpin>(out: &mut W, thread: &str, id: &str, text: &str, pace: Duration) -> bool {
    let mut lines = vec![
        json!({"type": "system", "subtype": "init", "session_id": thread, "model": "fake", "cwd": "", "tools": []}),
        json!({"type": "stream_event", "api_message_id": id, "session_id": thread,
               "event": {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}}),
    ];
    let pieces: Vec<String> = text.split_inclusive(' ').map(String::from).collect();
    for (i, piece) in pieces.iter().enumerate() {
        lines.push(json!({"type": "stream_event", "api_message_id": id, "session_id": thread,
                          "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": piece}}}));
        if i + 1 == pieces.len() {
            break;
        }
        lines.push(Value::Null);
    }
    lines.extend([
        json!({"type": "assistant", "session_id": thread,
               "message": {"id": id, "type": "message", "role": "assistant", "content": [{"type": "text", "text": text}]}}),
        json!({"type": "stream_event", "api_message_id": id, "session_id": thread, "event": {"type": "content_block_stop", "index": 0}}),
        json!({"type": "result", "subtype": "success", "is_error": false, "result": text, "session_id": thread, "stop_reason": "end_turn"}),
    ]);
    for line in lines {
        // Null: a pause between words, so the reply streams as a real one does.
        if line.is_null() {
            tokio::time::sleep(pace).await;
            continue;
        }
        let mut bytes = line.to_string().into_bytes();
        bytes.push(b'\n');
        if out.write_all(&bytes).await.is_err() {
            return false;
        }
    }
    true
}

/// Asks the user Yes or No as an agent's `zero ask` does, and waits for the option chosen.
async fn ask(cli: &std::path::Path, session: &str) -> Result<String, String> {
    let stream = tokio::net::UnixStream::connect(cli).await.map_err(|e| e.to_string())?;
    let (read, mut write) = stream.into_split();
    let ask = json!({"id": "", "kind": "choice", "title": "Shall I go on?", "body": "The fake agent asks, for the checks.",
                     "options": ["Yes", "No"], "agent": {"name": format!("zerod-{session}"), "host": "zero-beta"},
                     "createdAt": "2026-01-01T00:00:00Z", "expiresAt": "2026-01-01T00:00:00Z", "state": "waiting", "output": ""});
    let mut line = json!({"op": "create", "ask": ask}).to_string().into_bytes();
    line.push(b'\n');
    write.write_all(&line).await.map_err(|e| e.to_string())?;
    let mut lines = BufReader::new(read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let answer: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        match answer["op"].as_str() {
            Some("done") => return Ok(answer["ask"]["answer"].as_str().unwrap_or("nothing").to_string()),
            Some("error") => return Err(answer["message"].as_str().unwrap_or("refused").to_string()),
            _ => {}
        }
    }
    Err("the ask's connection closed".into())
}
