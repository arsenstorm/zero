//! A stand-in agent for zero-beta's checks (`zero-beta serve --fake-agent`): every task's runtime is this script, in
//! zerod's own process, speaking Claude Code's stream-json, so the web UI's end-to-end run drives a real zero-beta
//! without a provider. Each message it gets, it answers by streaming "Fake reply to: <the message's first line>" word by
//! word. What a message says changes that (web/PROTOCOL.md lists them):
//! - "ask me": it asks first, as an agent's `zero ask` does (a choice, Yes or No, on zerod's CLI socket);
//! - "approve me": it asks to run `rm -rf build`, as Claude Code asks for a tool (an approval in the conversation);
//! - "slow": a long reply, a word every 250 ms, which an interrupt stops mid-way.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::sync::{mpsc, oneshot};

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

/// Claude's models with the fake agent, in Claude Code's shape (`initialize`'s `models`), as web/mock/server.ts lists
/// them: the checks pick by place, a model and its effort levels.
pub fn claude_models() -> Value {
    let all = ["low", "medium", "high", "xhigh", "max"];
    json!([
        {"value": "default", "displayName": "Default (recommended)", "description": "Opus 5.5", "supportedEffortLevels": all},
        {"value": "opus", "displayName": "Opus 5.5", "description": "For complex work", "supportedEffortLevels": all},
        {"value": "sonnet", "displayName": "Sonnet 5.5", "description": "For everyday tasks", "supportedEffortLevels": ["low", "medium", "high"]},
        {"value": "haiku", "displayName": "Haiku 5.5", "description": "Fastest", "supportedEffortLevels": []},
    ])
}

/// What a turn shares with the reader: where its lines go, the interrupt, and its approvals waiting for zerod's answer.
#[derive(Clone)]
struct Turn {
    out: mpsc::UnboundedSender<Value>,
    interrupted: Arc<AtomicBool>,
    waiting: Arc<Mutex<HashMap<String, oneshot::Sender<Value>>>>,
    thread: String,
    session: String,
    cli: PathBuf,
    pace: Duration,
}

/// Reads all the time, so an interrupt or an approval's answer reaches a turn under way; the turns run in order.
async fn agent(stream: DuplexStream, session: String, cli: PathBuf, pace: Duration) {
    let (read, mut write) = tokio::io::split(stream);
    let (out, mut lines_out) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        while let Some(line) = lines_out.recv().await {
            let mut bytes = line.to_string().into_bytes();
            bytes.push(b'\n');
            if write.write_all(&bytes).await.is_err() {
                return;
            }
        }
    });
    let turn = Turn { out, interrupted: Arc::default(), waiting: Arc::default(), thread: format!("fake-{session}"), session, cli, pace };
    let (messages, mut queued) = mpsc::unbounded_channel::<String>();
    let running = turn.clone();
    tokio::spawn(async move {
        let mut n = 0;
        while let Some(text) = queued.recv().await {
            n += 1;
            running.interrupted.store(false, Ordering::SeqCst);
            running.run(&text, n).await;
        }
    });
    let mut lines = BufReader::new(read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        match message["type"].as_str() {
            Some("control_request") => {
                if message["request"]["subtype"] == "interrupt" {
                    turn.interrupted.store(true, Ordering::SeqCst);
                }
                let answer = json!({"subtype": "success", "request_id": message["request_id"], "response": {}});
                let _ = turn.out.send(json!({"type": "control_response", "response": answer}));
            }
            Some("control_response") => {
                let id = message["response"]["request_id"].as_str().unwrap_or_default();
                if let Some(waiting) = turn.waiting.lock().unwrap().remove(id) {
                    let _ = waiting.send(message["response"]["response"].clone());
                }
            }
            Some("user") => {
                let _ = messages.send(words(&message["message"]["content"]));
            }
            _ => {}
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

impl Turn {
    fn say(&self, line: Value) {
        let _ = self.out.send(line);
    }

    /// One turn of Claude Code's: its start, what the message asks for, the text a word at a time, the result.
    async fn run(&self, text: &str, n: u32) {
        let id = format!("msg_fake_{n}");
        self.say(json!({"type": "system", "subtype": "init", "session_id": self.thread, "model": "fake", "cwd": "", "tools": []}));
        let lower = text.to_lowercase();
        let (reply, pace) = if lower.contains("ask me") {
            let reply = match ask(&self.cli, &self.session).await {
                Ok(answer) => format!("You chose {answer}."),
                Err(error) => format!("I couldn't ask: {error}"),
            };
            (reply, self.pace)
        } else if lower.contains("approve me") {
            (self.approval(n).await, self.pace)
        } else if lower.contains("slow") {
            let words = (1..=38).map(|i| format!("word{i}")).collect::<Vec<_>>().join(" ");
            (format!("A slow reply: {words} the end."), Duration::from_millis(250))
        } else {
            (format!("Fake reply to: {}", text.lines().next().unwrap_or("").trim()), self.pace)
        };
        let event = |event: Value| json!({"type": "stream_event", "api_message_id": id, "session_id": self.thread, "event": event});
        self.say(event(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})));
        for (i, piece) in reply.split_inclusive(' ').enumerate() {
            if i > 0 {
                tokio::time::sleep(pace).await;
            }
            // Interrupted: Claude Code ends the turn where it is, as an error during execution, with no finished message.
            if self.interrupted.load(Ordering::SeqCst) {
                self.say(json!({"type": "result", "subtype": "error_during_execution", "is_error": false, "session_id": self.thread}));
                return;
            }
            self.say(event(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": piece}})));
        }
        self.say(json!({"type": "assistant", "session_id": self.thread,
                        "message": {"id": id, "type": "message", "role": "assistant", "content": [{"type": "text", "text": reply}]}}));
        self.say(event(json!({"type": "content_block_stop", "index": 0})));
        self.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": reply, "session_id": self.thread, "stop_reason": "end_turn"}));
    }

    /// Asks to run `rm -rf build` as Claude Code asks for a tool, and says what zerod answered.
    async fn approval(&self, n: u32) -> String {
        let id = format!("fake-approval-{n}");
        let (answer, answered) = oneshot::channel();
        self.waiting.lock().unwrap().insert(id.clone(), answer);
        let input = json!({"command": "rm -rf build", "description": "Remove the build folder"});
        self.say(json!({"type": "control_request", "request_id": id, "request": {
            "subtype": "can_use_tool", "tool_name": "Bash", "display_name": "Bash", "input": input,
            "description": "Remove the build folder", "permission_suggestions": [], "tool_use_id": format!("toolu_fake_{n}")}}));
        match answered.await {
            Ok(response) if response["behavior"] == "allow" => "You allowed it.".into(),
            Ok(_) => "You denied it.".into(),
            Err(_) => "No answer came.".into(),
        }
    }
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
