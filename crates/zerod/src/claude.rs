//! Claude Code through its own headless mode: the installed `claude`, unmodified, with stream-json both ways and
//! its permission prompts on stdio (`--permission-prompt-tool stdio`, as Anthropic's Agent SDK starts it). It
//! signs in as it always does; Zero never reads or holds its credentials. The message shapes are those of the
//! SDK's control protocol (`@anthropic-ai/claude-agent-sdk`'s sdk.d.ts), checked against recordings.

use crate::own::Tools;
use std::collections::HashMap;

use serde_json::{Value, json};

use crate::adapter::instructions;

/// Added to Zero's instructions for a task with an advisor (`--advisor`).
const ADVISOR: &str = " You have an advisor, a stronger model (the advisor tool): call it before you commit to a plan or \
an approach, when you are stuck, and before you report work as done or ready for the user. Its calls show to the user as \
steps. Say you consulted it only after you called it in this conversation; never say you asked it when you did not. \
Its advice reaches you alone: after each call, start your next words with one line, \"Advisor: \" and what you take from its \
advice, in a sentence.";
use crate::adapter::{Adapter, Answers, Effects, after_approval};
use crate::codex::file_title;
use crate::model::{
    Approval, ApprovalKind, Change, Choice, ChoiceKind, Conversation, Field, FileChange, Item, ItemKind, ItemStatus, Permissions, Question,
    QuestionOption, Status,
};
use crate::session::{Session, Transport};

#[derive(Default)]
pub struct Claude {
    /// Messages sent and not yet finished: a message sent mid-turn waits its turn inside Claude.
    queued: u32,
    turns: u64,
    /// Claude's permission requests waiting for Zero: request id → the tool's input and Claude's suggested rules.
    requests: HashMap<String, (Value, Value)>,
    /// Text blocks seen per Claude message, streamed and finished, so both name the same item.
    streamed: HashMap<String, u32>,
    finished: HashMap<String, u32>,
    /// Thinking blocks seen per Claude message.
    thoughts: HashMap<String, u32>,
    /// The advisor's step whose advice came back unreadable, waiting for the agent's "Advisor: " line on it (ADVISOR).
    advice: Option<String>,
    /// (message, block index) of a streaming text block → its item.
    blocks: HashMap<(String, u64), String>,
    /// The latest thing Claude said this turn: its answer, once the turn ends.
    said: Option<String>,
    /// Tools running on in the background (a subagent, a long command): their immediate result only says they
    /// started, so each stays running until its task notification.
    background: std::collections::HashSet<String>,
    /// Zero asked Claude to stop the turn: the error result that follows is the stop, not a failure.
    interrupting: bool,
    /// This Claude Code takes Send now (`interrupt_send_now_v1` on its init); before it, a send_now is a plain Stop.
    sends_now: bool,
    /// The uuid of the last message written to it: the one Send now names.
    written: Option<String>,
    /// Claude stopped the turn for words sent now: its result isn't the turn's end, as the turn for them follows.
    superseded: bool,
    /// Claude's background tasks still running (a subagent, a shell), by task id: what Stop stops besides the turn.
    tasks: std::collections::HashSet<String>,
    /// Tasks started in the foreground, by task id → their tool: one Claude Code moves to the background later
    /// (`task_updated`) is then a background tool as one started there.
    foreground: HashMap<String, String>,
    /// Servers this process said need signing in, so a later turn's init doesn't say it again.
    signing_in: std::collections::HashSet<String>,
    /// The row saying Claude is compacting the conversation, while it does: a turn can go quiet for minutes then.
    compacting: Option<String>,
}

/// Claude compacts an idle conversation before its prompt cache expires: a cache write saved, the conversation lost to a
/// summary. Off for Zero's runs only, on top of the user's own settings.
pub const NO_IDLE_COMPACTION: &str = r#"{"idleCompaction":false}"#;
/// The standalone's: the plugin `zero@zero` off too, as its MCP server is the user's Zero's (own::tools). Its own `zero`
/// checks each shell command (Bash's, and a Monitor's) first and refuses a dev server or watcher started by hand (`zero server check`): agents'
/// own servers ran a Mac out of memory where Zero couldn't see, sleep or stop them.
const OWN_TOOLS_SETTINGS: &str = r#"{"idleCompaction":false,"enabledPlugins":{"zero@zero":false},"hooks":{"PreToolUse":[{"matcher":"Bash|Monitor","hooks":[{"type":"command","command":"zero server check","timeout":10}]}]}}"#;

/// The settings Zero's Claude runs take, with the standalone's own tools or without.
pub fn settings(tools: Option<&Tools>) -> &'static str {
    if tools.is_some() { OWN_TOOLS_SETTINGS } else { NO_IDLE_COMPACTION }
}

/// The standalone's own Zero tools, for a terminal run's arguments: its skills' plugin folder and its MCP server alone.
pub fn terminal_tools(tools: Option<&Tools>) -> Vec<String> {
    let Some(tools) = tools else { return vec![] };
    let mut config = serde_json::Map::new();
    own_server(&mut config, Some(tools));
    vec!["--plugin-dir".into(), tools.plugin.clone(), "--mcp-config".into(), json!({"mcpServers": config}).to_string()]
}

/// The standalone's own Zero server, named `zero`, beside the user's servers: this binary's `mcp` on this zerod's socket.
fn own_server(config: &mut serde_json::Map<String, Value>, tools: Option<&Tools>) {
    if let Some(tools) = tools {
        config.insert("zero".into(), json!({"command": tools.exe, "args": ["mcp", "--socket", tools.socket]}));
    }
}

/// Tools off for this run only. Claude's own cron always: its reminders die with the process, unseen, while Zero's
/// `zero schedule` resumes a parked task. Its subagents (the Agent tool) unless the user allows them.
pub fn disallowed(subagents: bool) -> &'static str {
    if subagents { "--disallowed-tools=CronCreate,CronDelete,CronList" } else { "--disallowed-tools=CronCreate,CronDelete,CronList,Agent" }
}

pub fn command(conversation: &Conversation, resume: bool, model: Option<&str>, effort: Option<&str>, subagents: bool) -> Vec<String> {
    command_with(conversation, resume, model, effort, subagents, crate::own::tools())
}

/// As `command`, with the standalone's own Zero tools given (none: Zero's).
pub fn command_with(
    conversation: &Conversation, resume: bool, model: Option<&str>, effort: Option<&str>, subagents: bool, tools: Option<&Tools>,
) -> Vec<String> {
    let mut instructions = instructions(conversation.plain_answers, conversation.permissions);
    // Left to Claude Code's own words on it, an agent went a whole task without its advisor, then said it had asked.
    if conversation.advisor.is_some() {
        instructions.push_str(ADVISOR)
    }
    let mut args = vec![
        "claude",
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        // Claude in Chrome's tools: in print mode they come only with the flag (the user's own default
        // applies to terminal sessions alone); Claude connects to the extension if Chrome has it.
        "--include-partial-messages",
        "--no-chrome",
        // Each message echoed, with the id Zero gave it, as the model receives it (Core::receive).
        "--replay-user-messages",
        // Print mode leaves Claude's thinking out (only its signature comes back): its summaries, to show them.
        "--thinking-display",
        "summarized",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        match conversation.permissions {
            Permissions::Auto => "auto",
            Permissions::Unrestricted | Permissions::Full => "bypassPermissions",
        },
        "--append-system-prompt",
        &instructions,
        "--settings",
        settings(tools),
    ];
    args.push(disallowed(subagents));
    if let Some(thread) = conversation.thread.as_deref() {
        args.extend([if resume { "--resume" } else { "--session-id" }, thread])
    }
    if let Some(model) = model {
        args.extend(["--model", model])
    }
    if let Some(effort) = effort {
        args.extend(["--effort", effort])
    }
    if let Some(advisor) = &conversation.advisor {
        args.extend(["--advisor", advisor])
    }
    // Zero's MCP servers come over stdin as it starts (`give_mcp`): Claude Code hands its environment to every command
    // it runs, and `ps` shows its arguments. Only the standalone's own server, which holds no secret, is given here.
    let own = terminal_tools(tools);
    args.extend(own.iter().map(String::as_str));
    // The standalone's agents run inside a Seatbelt profile (seatbelt.rs); any other build's as before.
    crate::seatbelt::login_shell(&args, conversation.permissions, &conversation.id)
}

/// Zero's MCP servers as `--mcp-config` takes them, for a sign-in's run of the CLI alone (mcp_auth.rs), which runs no
/// agent: each value a `${…}` that Claude expands from that run's environment, where the pairs given back go.
pub fn mcp_config(servers: &[crate::mcp_servers::Resolved]) -> Option<(String, Vec<(String, String)>)> {
    let tools = crate::own::tools();
    if servers.is_empty() && tools.is_none() {
        return None;
    }
    let mut env = vec![];
    let mut config = entries(servers, |server, name, value| {
        let var = format!("ZERO_MCP_{}_{}", variable(&server.id), variable(name));
        env.push((var.clone(), value.to_string()));
        json!(format!("${{{var}}}"))
    });
    own_server(&mut config, tools);
    Some((json!({"mcpServers": config}).to_string(), env))
}

/// Zero's MCP servers as `mcp_set_servers` takes them, over stdin, as the CLI starts and whenever they change: the
/// values themselves, since Claude expands no `${…}` there. A server given the same values as before isn't restarted.
pub fn mcp_servers(servers: &[crate::mcp_servers::Resolved]) -> Value {
    mcp_servers_with(servers, crate::own::tools())
}

/// As `mcp_servers`, with the standalone's own Zero server given (none: Zero's): kept when the user's change.
pub fn mcp_servers_with(servers: &[crate::mcp_servers::Resolved], tools: Option<&Tools>) -> Value {
    let mut list = entries(servers, |_, _, value| json!(value));
    own_server(&mut list, tools);
    Value::Object(list)
}

/// Each server's entry by its id, each value (an env var's, a header's) as `value` gives it.
fn entries(
    servers: &[crate::mcp_servers::Resolved], mut value: impl FnMut(&crate::mcp_servers::Resolved, &str, &str) -> Value,
) -> serde_json::Map<String, Value> {
    let mut config = serde_json::Map::new();
    for server in servers {
        let mut values = |pairs: &[(String, String)]| -> serde_json::Map<String, Value> {
            pairs.iter().map(|(name, v)| (name.clone(), value(server, name, v))).collect()
        };
        let entry = match (&server.command, &server.url) {
            (Some(command), _) => json!({"command": command, "args": server.args, "env": values(&server.env)}),
            (None, Some(url)) => json!({"type": "http", "url": url, "headers": values(&server.headers)}),
            (None, None) => continue,
        };
        config.insert(server.id.clone(), entry);
    }
    config
}

fn variable(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect()
}

/// A fresh conversation id for a new Claude session, a UUID as `--session-id` wants.
pub fn new_session_id() -> String {
    let mut bytes = crate::noise::random::<16>();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// Your words as Claude Code's stream takes them, each image as data where its token stands (images.rs), with an id of
/// their own that its echo gives back.
pub fn user_message(text: &str, images: &[String]) -> Value {
    let uuid = new_session_id();
    if images.is_empty() {
        return json!({"type": "user", "uuid": uuid, "message": {"role": "user", "content": text}});
    }
    let content: Vec<Value> = crate::images::parts(text, images)
        .into_iter()
        .filter_map(|part| match part {
            crate::images::Part::Text(text) => Some(json!({"type": "text", "text": text})),
            crate::images::Part::Image(path) => crate::images::data(&path)
                .map(|(mime, data)| json!({"type": "image", "source": {"type": "base64", "media_type": mime, "data": data}})),
        })
        .collect();
    json!({"type": "user", "uuid": uuid, "message": {"role": "user", "content": content}})
}

impl Adapter for Claude {
    fn sent(&mut self, conversation: &Conversation, message: &Value) -> Vec<Change> {
        match message["type"].as_str() {
            Some("user") => {
                // Words alone, or words and images as blocks: the words, with their image tokens, as one.
                let text = match &message["message"]["content"] {
                    Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect(),
                    content => content.as_str().unwrap_or("").to_string(),
                };
                let mut changes = vec![Change::Item {
                    item: Item {
                        at: None,
                        id: format!("user-{}", conversation.seq + 1),
                        turn: conversation.turn.clone(),
                        kind: ItemKind::User { text, images: vec![], sent: None, delivery: None },
                        status: ItemStatus::Done,
                    },
                }];
                self.written = message["uuid"].as_str().map(Into::into);
                if self.queued == 0 {
                    self.turns += 1;
                    changes.push(Change::Status { status: Status::Working, turn: Some(format!("turn-{}", self.turns)), error: None });
                }
                self.queued += 1;
                changes
            }
            // Send now stops the turn only to have the words read, not as the user's Stop.
            Some("control_request") if message["request"]["subtype"] == "interrupt" => {
                self.interrupting |= message["request"]["send_now"] != true;
                vec![]
            }
            Some("control_response") => {
                let id = message["response"]["request_id"].as_str().unwrap_or("");
                if self.requests.remove(id).is_none() {
                    return vec![];
                }
                let settled = if conversation.questions.iter().any(|q| q.id == id) {
                    Change::Answered { question: id.into() }
                } else {
                    Change::Resolved { approval: id.into() }
                };
                vec![settled, after_approval(conversation, id)]
            }
            _ => vec![],
        }
    }

    fn receive(&mut self, conversation: &Conversation, message: &Value) -> Effects {
        let mut effects = Effects::default();
        // A subagent left running in the background, speaking after the lead's turn has ended: its words are its own,
        // and no turn of the lead's (which nothing would ever end). The lead hears from it, and says so, in its next turn.
        // Its results still end the steps they answer (calls it made while the turn ran, shown then): a result starts
        // no turn.
        let between_turns = matches!(conversation.status, Status::Idle | Status::Offline);
        if between_turns
            && message["parent_tool_use_id"].is_string()
            && matches!(message["type"].as_str(), Some("assistant" | "stream_event"))
        {
            return effects;
        }
        match message["type"].as_str() {
            // Auto mode's classifier refused a tool call: what the user would have to allow or do themselves.
            Some("system") if message["subtype"] == "permission_denied" => {
                if let Some(mut item) = message["tool_use_id"].as_str().and_then(|id| conversation.item(id)).cloned() {
                    item.status = ItemStatus::Declined;
                    effects.changes.push(Change::Item { item });
                }
                let reason = message["message"].as_str().unwrap_or("Claude's permission check refused it");
                effects.notice(conversation, &format!("Blocked: {reason}"), true);
            }
            Some("system") if message["subtype"] == "init" => {
                self.sends_now = message["capabilities"].as_array().is_some_and(|c| c.iter().any(|c| c == "interrupt_send_now_v1"));
                if let Some(thread) = message["session_id"].as_str() {
                    effects.changes.push(Change::Thread {
                        thread: thread.into(),
                        model: message["model"].as_str().map(Into::into),
                        effort: None,
                    });
                }
                // A server that wants signing in, Zero's or the user's own: Zero signs in to it (mcp_auth.rs), once.
                // The account's claude.ai connectors are connected on claude.ai: `claude -p` can't find them.
                for server in message["mcp_servers"].as_array().into_iter().flatten().filter(|s| s["status"] == "needs-auth") {
                    if let Some(name) = server["name"].as_str()
                        && self.signing_in.insert(name.into())
                    {
                        let connector = server["source"] == "claudeai" || name.starts_with("claude.ai ");
                        effects.changes.push(Change::McpSignIn { server: name.into(), connector });
                    }
                }
            }
            Some("system") if message["subtype"] == "status" && message["status"] == "compacting" => {
                if self.compacting.is_none() {
                    let id = format!("{}{}", crate::adapter::COMPACTED, conversation.seq + 1 + effects.changes.len() as u64);
                    self.compacting = Some(id.clone());
                    let item = Item {
                        at: None,
                        id,
                        turn: conversation.turn.clone(),
                        kind: ItemKind::Notice { text: "Compacting the conversation…".into(), error: false },
                        status: ItemStatus::Running,
                    };
                    effects.changes.push(Change::Item { item });
                }
            }
            Some("system")
                if message["subtype"] == "status"
                    && let Some(id) = self.compacting.take() =>
            {
                let failed = message["compact_result"] == "failed";
                let text = if failed { "Couldn't compact the conversation" } else { "Conversation compacted" };
                let item = Item {
                    at: None,
                    id,
                    turn: conversation.turn.clone(),
                    kind: ItemKind::Notice { text: text.into(), error: false },
                    status: if failed { ItemStatus::Failed } else { ItemStatus::Done },
                };
                effects.changes.push(Change::Item { item });
            }
            Some("system") if message["subtype"] == "task_started" && message["is_backgrounded"] == true => {
                if let Some(id) = message["tool_use_id"].as_str() {
                    self.background.insert(id.into());
                }
                if let Some(task) = message["task_id"].as_str() {
                    self.tasks.insert(task.into());
                }
            }
            Some("system") if message["subtype"] == "task_started" => {
                if let (Some(task), Some(id)) = (message["task_id"].as_str(), message["tool_use_id"].as_str()) {
                    self.foreground.insert(task.into(), id.into());
                }
            }
            // A command run long enough that Claude Code moved it to the background: running on, as one started there.
            Some("system") if message["subtype"] == "task_updated" && message["patch"]["is_backgrounded"] == true => {
                if let Some(task) = message["task_id"].as_str() {
                    self.tasks.insert(task.into());
                    if let Some(id) = self.foreground.remove(task) {
                        self.background.insert(id);
                    }
                }
            }
            // A task at work, backgrounded or not: running until its notification.
            Some("system") if message["subtype"] == "task_progress" => {
                if let Some(task) = message["task_id"].as_str() {
                    self.tasks.insert(task.into());
                }
            }
            // A background task's end: its tool's step ends now, as the task did (not when it was started).
            Some("system") if message["subtype"] == "task_notification" => {
                if let Some(task) = message["task_id"].as_str() {
                    self.tasks.remove(task);
                    self.foreground.remove(task);
                }
                if let Some(id) = message["tool_use_id"].as_str()
                    && self.background.remove(id)
                    && let Some(mut item) = conversation.item(id).cloned()
                {
                    item.status = if message["status"] == "completed" { ItemStatus::Done } else { ItemStatus::Failed };
                    effects.changes.push(Change::Item { item });
                }
            }
            Some("stream_event") => self.stream(conversation, message, &mut effects),
            // Claude Code's own word of an API error, made up as the agent's: one it retries is nothing to show, one
            // that ends the turn its result reports. One refused at the account's usage limit says which limit and
            // until when, as a rate_limit_event would.
            Some("assistant") if message["is_api_error_message"] == true => {
                let info = &message["api_error_params"]["rate_limit_info"];
                if message["api_error"] == "usage_limit_reached" && info.is_object() {
                    effects.changes.push(Change::Usage { usage: usage(info) })
                }
            }
            Some("assistant") => self.assistant(conversation, message, &mut effects),
            Some("user") => results(conversation, message, &mut effects, &self.background),
            Some("control_request") => self.request(conversation, message, &mut effects),
            Some("control_cancel_request") => {
                let id = message["request_id"].as_str().unwrap_or("");
                if self.requests.remove(id).is_some() {
                    let settled = if conversation.questions.iter().any(|q| q.id == id) {
                        Change::Answered { question: id.into() }
                    } else {
                        Change::Resolved { approval: id.into() }
                    };
                    effects.changes.push(settled);
                    effects.changes.push(after_approval(conversation, id));
                }
            }
            Some("result") => self.result(conversation, message, &mut effects),
            // Its answer to Send now: "stopped", the turn was stopped for the words, and its result follows.
            Some("control_response") if message["response"]["response"]["send_now"] == "stopped" => self.superseded = true,
            Some("rate_limit_event") => effects.changes.push(Change::Usage { usage: usage(&message["rate_limit_info"]) }),
            // Status lines, thinking-token counts, rate limits: kept in the transcript, not shown.
            _ => {}
        }
        effects
    }

    fn answers(&self, message: &Value) -> Option<(String, Result<Value, String>)> {
        if message["type"] != "control_response" {
            return None;
        }
        let response = &message["response"];
        let outcome = match response["subtype"].as_str() {
            Some("success") => Ok(response["response"].clone()),
            _ => Err(response["error"].as_str().unwrap_or("Claude refused the request").to_string()),
        };
        Some((response["request_id"].as_str()?.to_string(), outcome))
    }

    fn answer(&self, approval: &Approval, choice: &str) -> Result<Value, String> {
        let (input, suggestions) =
            self.requests.get(&approval.id).ok_or_else(|| format!("Claude isn't waiting on \"{}\" any more", approval.title))?;
        let response = match choice {
            "allow" => json!({"behavior": "allow", "updatedInput": input}),
            "always" | "session" => json!({"behavior": "allow", "updatedInput": input, "updatedPermissions": suggestions}),
            "deny" => json!({"behavior": "deny", "message": "Denied in Zero"}),
            "stop" => json!({"behavior": "deny", "message": "Denied in Zero", "interrupt": true}),
            other => return Err(format!("No choice {other}")),
        };
        Ok(json!({"type": "control_response", "response": {"subtype": "success", "request_id": approval.id, "response": response}}))
    }

    fn reply(&self, question: &Question, answers: &Answers) -> Result<Value, String> {
        let (input, _) = self.requests.get(&question.id).ok_or("Claude isn't waiting on that question any more")?;
        // AskUserQuestion's answers ride back in its input, keyed by each question's text; several picks, comma-joined.
        let mut input = input.clone();
        input["answers"] = question
            .fields
            .iter()
            .map(|field| (field.question.clone(), Value::String(answers[&field.id].join(", "))))
            .collect::<serde_json::Map<_, _>>()
            .into();
        Ok(
            json!({"type": "control_response", "response": {"subtype": "success", "request_id": question.id, "response": {"behavior": "allow", "updatedInput": input}}}),
        )
    }

    fn stops(&self) -> Vec<Value> {
        let mut tasks: Vec<&String> = self.tasks.iter().collect();
        tasks.sort();
        tasks.into_iter().map(|task| json!({"type": "control_request", "request_id": format!("stop-{task}"), "request": {"subtype": "stop_task", "task_id": task}})).collect()
    }

    fn send_now(&self) -> Option<Value> {
        let uuid = self.written.as_ref().filter(|_| self.sends_now)?;
        let request = json!({"subtype": "interrupt", "send_now": true, "message_uuid": uuid});
        Some(json!({"type": "control_request", "request_id": format!("send-now-{uuid}"), "request": request}))
    }

    fn written(&self, line: &Value) -> Option<String> {
        line["uuid"].as_str().filter(|_| line["type"] == "user").map(String::from)
    }

    fn received(&self, line: &Value) -> Option<String> {
        line["uuid"].as_str().filter(|_| line["type"] == "user" && line["isReplay"] == true).map(String::from)
    }

    fn ended(&mut self) {
        self.requests.clear();
        self.queued = 0;
        self.sends_now = false;
        self.superseded = false;
        self.said = None;
        self.background.clear();
        self.tasks.clear();
        self.foreground.clear();
        self.signing_in.clear();
    }
}

impl Claude {
    /// The turn Claude is speaking in. Idle, its words are a turn of their own (a message that reached it as the last
    /// turn ended), so the session reads as working until that turn's result.
    fn speaking(&mut self, conversation: &Conversation, effects: &mut Effects) -> Option<String> {
        if conversation.status != Status::Idle && conversation.status != Status::Offline {
            return conversation.turn.clone();
        }
        self.turns += 1;
        let turn = format!("turn-{}", self.turns);
        effects.changes.push(Change::Status { status: Status::Working, turn: Some(turn.clone()), error: None });
        Some(turn)
    }

    /// Text as it streams in: a block starts an item, its deltas grow it, and the finished message replaces it.
    fn stream(&mut self, conversation: &Conversation, message: &Value, effects: &mut Effects) {
        let event = &message["event"];
        let Some(msg) = message["api_message_id"].as_str() else { return };
        let index = event["index"].as_u64().unwrap_or(0);
        match event["type"].as_str() {
            Some("content_block_start") if event["content_block"]["type"] == "text" => {
                let turn = self.speaking(conversation, effects);
                let count = self.streamed.entry(msg.into()).or_insert(0);
                let id = format!("{msg}:{count}");
                *count += 1;
                self.blocks.insert((msg.into(), index), id.clone());
                let kind = ItemKind::Agent { text: String::new(), final_answer: false };
                effects.changes.push(Change::Item { item: Item { at: None, id: id.clone(), turn, kind, status: ItemStatus::Running } });
                self.said = Some(id);
            }
            Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                if let (Some(id), Some(text)) = (self.blocks.get(&(msg.into(), index)), event["delta"]["text"].as_str()) {
                    effects.changes.push(Change::Delta { item: id.clone(), text: text.into() });
                }
            }
            _ => {}
        }
    }

    /// A finished message from Claude, one content block at a time: what it said, thought, or used a tool for.
    fn assistant(&mut self, conversation: &Conversation, message: &Value, effects: &mut Effects) {
        let msg = message["message"]["id"].as_str().unwrap_or("message").to_string();
        let turn = self.speaking(conversation, effects);
        for block in message["message"]["content"].as_array().cloned().unwrap_or_default() {
            let waiting = self.advice.take();
            let (id, kind, status) = match block["type"].as_str() {
                Some("text") => {
                    let count = self.finished.entry(msg.clone()).or_insert(0);
                    let id = format!("{msg}:{count}");
                    *count += 1;
                    let mut text = block["text"].as_str().unwrap_or("").to_string();
                    // Its line on the advice is the advisor's step's, not its words: the answer, the board's line and a
                    // worker's report read on without it. (The app hides it as it streams in.)
                    if let Some(step) = waiting
                        && let Some(said) = text.trim_start().strip_prefix("Advisor:")
                    {
                        let (line, rest) = said.split_once('\n').unwrap_or((said, ""));
                        let kind = ItemKind::Tool { name: "advisor-took".into(), detail: line.trim().into(), output: String::new() };
                        effects
                            .changes
                            .push(Change::Item { item: Item { at: None, id: step, turn: turn.clone(), kind, status: ItemStatus::Done } });
                        text = rest.trim().into();
                    }
                    if !text.is_empty() {
                        self.said = Some(id.clone());
                    } else if self.said.as_ref() == Some(&id) {
                        self.said = None;
                    }
                    (id, ItemKind::Agent { text, final_answer: false }, ItemStatus::Done)
                }
                // Claude's thinking comes back empty unless it is set to show it; empty says nothing.
                // A message thinks again after a server tool's call (the advisor): each thought its own, the first as before.
                Some("thinking") => match block["thinking"].as_str().filter(|t| !t.is_empty()) {
                    Some(text) => {
                        self.advice = waiting;
                        let count = self.thoughts.entry(msg.clone()).or_insert(0);
                        let id = if *count == 0 { format!("{msg}:thinking") } else { format!("{msg}:thinking:{count}") };
                        *count += 1;
                        (id, ItemKind::Reasoning { text: text.into() }, ItemStatus::Done)
                    }
                    None => {
                        self.advice = waiting;
                        continue;
                    }
                },
                Some("tool_use") => (
                    block["id"].as_str().unwrap_or("tool").into(),
                    tool(conversation, &block["name"], &block["input"]),
                    ItemStatus::Running,
                ),
                // Its advisor (`--advisor`), called on the API's side: the call, then its advice, readable only from
                // the older advisors (the newer ones' is encrypted, for Claude alone).
                Some("server_tool_use") if block["name"] == "advisor" => (
                    block["id"].as_str().unwrap_or("advisor").into(),
                    ItemKind::Tool { name: "advisor".into(), detail: String::new(), output: String::new() },
                    ItemStatus::Running,
                ),
                Some("advisor_tool_result") => {
                    let content = &block["content"];
                    let (detail, status) = match content["error_code"].as_str() {
                        Some(code) => (code.replace('_', " "), ItemStatus::Failed),
                        None => (content["text"].as_str().unwrap_or("").to_string(), ItemStatus::Done),
                    };
                    let id: String = block["tool_use_id"].as_str().unwrap_or("advisor").into();
                    if status == ItemStatus::Done && detail.is_empty() {
                        self.advice = Some(id.clone());
                    }
                    let kind = ItemKind::Tool { name: "advisor".into(), detail, output: String::new() };
                    (id, kind, status)
                }
                _ => continue,
            };
            effects.changes.push(Change::Item { item: Item { at: None, id, turn: turn.clone(), kind, status } });
        }
    }

    fn request(&mut self, conversation: &Conversation, message: &Value, effects: &mut Effects) {
        let request = &message["request"];
        let id = message["request_id"].as_str().unwrap_or("").to_string();
        if request["subtype"] != "can_use_tool" {
            let subtype = request["subtype"].as_str().unwrap_or("request");
            effects.notice(conversation, &format!("Claude asked something Zero can't answer yet ({subtype}), so it was refused"), true);
            effects.replies.push(json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": format!("Zero can't answer {subtype} yet")}}));
            return;
        }
        let (name, input) = (request["tool_name"].as_str().unwrap_or("a tool"), &request["input"]);
        if name == "AskUserQuestion" {
            let fields = input["questions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .enumerate()
                .map(|(i, q)| Field {
                    id: i.to_string(),
                    header: q["header"].as_str().map(String::from),
                    question: q["question"].as_str().unwrap_or("").into(),
                    options: q["options"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .map(|o| QuestionOption {
                            label: o["label"].as_str().unwrap_or("").into(),
                            description: o["description"].as_str().filter(|d| !d.is_empty()).map(String::from),
                        })
                        .collect(),
                    multiple: q["multiSelect"] == true,
                    other: true,
                    secret: false,
                })
                .collect();
            self.requests.insert(id.clone(), (input.clone(), Value::Null));
            effects
                .changes
                .push(Change::Question { question: Question { id, item: request["tool_use_id"].as_str().map(Into::into), fields } });
            effects.changes.push(Change::Status {
                status: Status::Waiting,
                turn: conversation.turn.clone(),
                error: conversation.error.clone(),
            });
            return;
        }
        let reason = request["description"].as_str().or(input["description"].as_str()).map(String::from);
        let (kind, title, command, cwd, changes) = match tool(conversation, &request["tool_name"], input) {
            ItemKind::Command { command, cwd, .. } => (ApprovalKind::Command, format!("Run {command}"), Some(command), Some(cwd), vec![]),
            ItemKind::FileChange { changes } => {
                let title = if name == "Write" { format!("Write {}", basename(&changes[0].path)) } else { file_title(&changes) };
                (ApprovalKind::FileChange, title, None, None, changes)
            }
            _ => (ApprovalKind::Tool, format!("Use {}", request["display_name"].as_str().unwrap_or(name)), None, None, vec![]),
        };
        let suggestions = request["permission_suggestions"].clone();
        let mut choices = vec![Choice { id: "allow".into(), label: "Allow".into(), kind: ChoiceKind::Allow }];
        if let Some(choice) = remember(&suggestions) {
            choices.push(choice)
        }
        choices.push(Choice { id: "deny".into(), label: "Deny".into(), kind: ChoiceKind::Deny });
        choices.push(Choice { id: "stop".into(), label: "Deny and stop".into(), kind: ChoiceKind::Stop });
        self.requests.insert(id.clone(), (input.clone(), suggestions));
        let approval =
            Approval { id, item: request["tool_use_id"].as_str().map(Into::into), kind, title, command, cwd, reason, changes, choices };
        effects.changes.push(Change::Approval { approval });
        // Within a turn, the turn waits on it. Between turns (a background subagent asking), no turn of the lead's
        // starts: the approval alone makes it need the user, and the subagent's words stay its own.
        if conversation.turn.is_some() {
            effects.changes.push(Change::Status {
                status: Status::Waiting,
                turn: conversation.turn.clone(),
                error: conversation.error.clone(),
            });
        }
    }

    /// The end of a turn: its last words become its answer, and the session is idle. Messages sent during the turn
    /// went into it (Claude Code hands them to the running turn), so none is still to come; unless Send now stopped
    /// it for them, when the turn goes on as theirs.
    fn result(&mut self, conversation: &Conversation, message: &Value, effects: &mut Effects) {
        // No turn run, only a background task's end noted (a resumed session's command its pause or restart stopped):
        // the turn sent to it, if any, hasn't started yet.
        if message["origin"]["kind"] == "task-notification" && message["num_turns"] == 0 && message["subtype"] == "success" {
            return;
        }
        // What it stopped reads Failed in Claude's words ("doesn't want to proceed"): why, beside it.
        if std::mem::take(&mut self.superseded) {
            return effects.notice(conversation, "Stopped to take your message", false);
        }
        self.queued = 0;
        let mut error = None;
        if std::mem::take(&mut self.interrupting) && message["subtype"] == "error_during_execution" {
            effects.notice(conversation, "Interrupted", false);
        } else if message["is_error"] == true || message["subtype"] != "success" {
            let errors: Vec<&str> = message["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let errors = (!errors.is_empty()).then(|| errors.join("\n"));
            let text = message["result"].as_str().map(Into::into).or(errors).or(message["subtype"].as_str().map(Into::into));
            let text = text.unwrap_or_else(|| "The turn failed".into());
            effects.notice(conversation, &text, true);
            error = Some(text);
        }
        if let Some(id) = self.said.take()
            && let Some(mut item) = conversation.item(&id).cloned()
        {
            if let ItemKind::Agent { final_answer, .. } = &mut item.kind {
                *final_answer = true
            }
            item.status = ItemStatus::Done;
            effects.changes.push(Change::Item { item });
        }
        effects.changes.push(Change::Status { status: Status::Idle, turn: None, error });
    }
}

/// Tool results, which Claude sends back as a user message: each fills in the item of the tool it answers.
fn results(conversation: &Conversation, message: &Value, effects: &mut Effects, background: &std::collections::HashSet<String>) {
    let outcome = &message["tool_use_result"];
    for block in message["message"]["content"].as_array().cloned().unwrap_or_default() {
        if block["type"] != "tool_result" {
            continue;
        }
        // Started in the background: this result only says so; the step runs on until its task notification.
        if block["tool_use_id"].as_str().is_some_and(|id| background.contains(id)) {
            continue;
        }
        let Some(mut item) = block["tool_use_id"].as_str().and_then(|id| conversation.item(id)).cloned() else { continue };
        // Refused by Claude's permission check (permission_denied): its error result is that refusal, still declined.
        if item.status != ItemStatus::Declined {
            item.status = if block["is_error"] == true { ItemStatus::Failed } else { ItemStatus::Done };
        }
        match &mut item.kind {
            ItemKind::Command { output, .. } => {
                *output = match outcome["stdout"].as_str() {
                    // Claude's "(Bash completed with no output)" is its note to itself, not output.
                    Some(stdout) => [stdout, outcome["stderr"].as_str().unwrap_or("")]
                        .iter()
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n"),
                    None => text(&block["content"]),
                };
            }
            ItemKind::Tool { output, .. } => *output = crate::model::tool_output(&text(&block["content"])),
            ItemKind::FileChange { changes } => {
                if let (Some(kind), Some(first)) = (outcome["type"].as_str(), changes.first_mut()) {
                    first.kind = if kind == "create" { "add".into() } else { "update".into() };
                }
            }
            _ => {}
        }
        effects.changes.push(Change::Item { item });
    }
}

/// What a tool call is in Zero's terms: a command, a change to files, or another tool.
fn tool(conversation: &Conversation, name: &Value, input: &Value) -> ItemKind {
    let field = |key: &str| input[key].as_str().unwrap_or("").to_string();
    match name.as_str().unwrap_or("") {
        "Bash" => ItemKind::Command {
            command: field("command"),
            cwd: conversation.cwd.clone(),
            output: String::new(),
            exit_code: None,
            duration_ms: None,
            description: field("description"),
        },
        "Write" => ItemKind::FileChange {
            changes: vec![FileChange { path: field("file_path"), kind: "add".into(), move_path: None, diff: field("content") }],
        },
        "Edit" => ItemKind::FileChange {
            changes: vec![FileChange {
                path: field("file_path"),
                kind: "update".into(),
                move_path: None,
                diff: replaced(&field("old_string"), &field("new_string")),
            }],
        },
        "MultiEdit" => {
            let diff = input["edits"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|edit| replaced(edit["old_string"].as_str().unwrap_or(""), edit["new_string"].as_str().unwrap_or("")))
                .collect();
            ItemKind::FileChange { changes: vec![FileChange { path: field("file_path"), kind: "update".into(), move_path: None, diff }] }
        }
        other => {
            let detail = ["file_path", "pattern", "url", "query", "description", "notebook_path"]
                .iter()
                .find_map(|key| input[key].as_str())
                .map(String::from)
                .unwrap_or_else(|| input.to_string());
            ItemKind::Tool { name: other.into(), detail, output: String::new() }
        }
    }
}

/// `old` replaced by `new`, as diff lines.
fn replaced(old: &str, new: &str) -> String {
    let mut diff = String::new();
    for line in old.lines() {
        diff += &format!("-{line}\n")
    }
    for line in new.lines() {
        diff += &format!("+{line}\n")
    }
    diff
}

/// The choice that keeps Claude's suggested rule: rules to allow from now on, or a mode for this session.
fn remember(suggestions: &Value) -> Option<Choice> {
    let suggestions = suggestions.as_array().filter(|s| !s.is_empty())?;
    let rules: Vec<String> = suggestions
        .iter()
        .filter(|s| s["type"] == "addRules" && s["behavior"] == "allow")
        .flat_map(|s| s["rules"].as_array().cloned().unwrap_or_default())
        .map(|rule| match rule["ruleContent"].as_str() {
            Some(content) => format!("{}({content})", rule["toolName"].as_str().unwrap_or("")),
            None => rule["toolName"].as_str().unwrap_or("").to_string(),
        })
        .collect();
    if !rules.is_empty() {
        return Some(Choice { id: "always".into(), label: format!("Always allow {}", rules.join(", ")), kind: ChoiceKind::AllowAlways });
    }
    if suggestions.iter().any(|s| s["type"] == "setMode" && s["mode"] == "acceptEdits") {
        return Some(Choice { id: "session".into(), label: "Allow all edits this session".into(), kind: ChoiceKind::AllowSession });
    }
    Some(Choice { id: "always".into(), label: "Always allow".into(), kind: ChoiceKind::AllowAlways })
}

/// Claude's own report of the account's limits: a status, and the use of each window. Refused, it names the window
/// that's full (`rateLimitType`) and when it resets, often without that window's figures: it's full until then.
fn usage(info: &Value) -> crate::model::Usage {
    let limited = info["status"] == "rejected";
    let name = |key: &str| match key {
        "five_hour" => "5 hours".into(),
        "seven_day" => "7 days".into(),
        other => other.replace('_', " "),
    };
    let mut windows: Vec<crate::model::UsageWindow> = info["unifiedWindows"]
        .as_object()
        .map(|windows| {
            windows
                .iter()
                .map(|(key, window)| crate::model::UsageWindow {
                    name: name(key),
                    used: window["utilization"].as_f64().unwrap_or(0.0),
                    resets_at: window["resetsAt"].as_i64(),
                    read_at: None,
                    model: None,
                })
                .collect()
        })
        .unwrap_or_default();
    let resets_at = if limited { info["resetsAt"].as_i64() } else { None };
    if limited && let Some(full) = info["rateLimitType"].as_str().map(name) {
        match windows.iter_mut().find(|w| w.name == full) {
            Some(window) => window.used = window.used.max(1.0),
            None => windows.push(crate::model::UsageWindow { name: full, used: 1.0, resets_at, read_at: None, model: None }),
        }
    }
    crate::model::Usage { limited, resets_at, windows, ..Default::default() }
}

fn text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

// The session's side: what Zero says to Claude, in order.

/// Claude's process was started with the model and effort; it waits for its first message, which goes once it has
/// Zero's MCP servers, so the first turn has their tools.
pub async fn start(session: &Session, transport: Transport, prompt: &str, images: &[String]) -> Result<(), String> {
    session.echoing();
    session.attach(transport);
    give_mcp(session).await;
    session.write(user_message(prompt, images))
}

/// Started again with `--resume`, it is the same conversation, waiting for the next message: given Zero's MCP
/// servers first, as a new start is.
pub async fn resume(session: &Session, transport: Transport) -> Result<(), String> {
    session.echoing();
    session.attach(transport);
    running(session).await?;
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    Ok(())
}

/// Given its MCP servers, whether the Claude Code just started still runs once it has answered (their request, else a
/// look at them): one that ends first (an option it refuses) is an error, its own words in it (Session::ended), and
/// nothing is written to it. Any answer will do, an error too: it was read.
async fn running(session: &Session) -> Result<(), String> {
    let servers = session.mcp();
    let asked = if servers.is_empty() {
        session.request(|id| json!({"type": "control_request", "request_id": id, "request": {"subtype": "mcp_status"}})).await.map(|_| ())
    } else {
        set_mcp(session, &servers).await
    };
    if let Err(error) = asked {
        if !session.is_attached() {
            return Err(error);
        }
        eprintln!("zerod: {}'s Claude Code wasn't given its MCP servers: {error}", session.id())
    }
    // Its answer is no word on what it's sent next (Session::speaks, ended).
    session.hush();
    Ok(())
}

/// Whether the Claude Code just given its first message still runs once it has answered a look at its MCP servers:
/// one that ended first never read it.
pub async fn alive(session: &Session) -> Result<(), String> {
    let asked = session.request(|id| json!({"type": "control_request", "request_id": id, "request": {"subtype": "mcp_status"}})).await;
    match asked {
        Err(error) if !session.is_attached() => Err(error),
        _ => Ok(()),
    }
}

/// A process just started given the session's MCP servers. Not given, its message still goes: the task works without
/// them, and a process gone fails the message, said.
async fn give_mcp(session: &Session) {
    let servers = session.mcp();
    if !servers.is_empty()
        && let Err(error) = set_mcp(session, &servers).await
    {
        eprintln!("zerod: {}'s Claude Code wasn't given its MCP servers: {error}", session.id())
    }
}

/// Claude Code's MCP servers from Zero, `servers` from now on, over stdin (`mcp_set_servers`): the values themselves,
/// never in its environment or on its command line. Waits for Claude's answer, which comes once it has them.
pub async fn set_mcp(session: &Session, servers: &[crate::mcp_servers::Resolved]) -> Result<(), String> {
    let list = mcp_servers(servers);
    let answer = session
        .request(|id| json!({"type": "control_request", "request_id": id, "request": {"subtype": "mcp_set_servers", "servers": list}}))
        .await?;
    if let Some(errors) = answer["errors"].as_object().filter(|e| !e.is_empty()) {
        eprintln!("zerod: {}'s Claude Code couldn't take some MCP servers: {}", session.id(), Value::Object(errors.clone()))
    }
    Ok(())
}

/// A message: Claude takes it now or queues it behind the turn in progress. A new model switches first; effort
/// is set at start (`--effort`) and stays.
pub async fn send(session: &Session, text: &str, images: &[String], model: Option<&str>) -> Result<(), String> {
    if let Some(model) = model {
        set_model(session, model).await?
    }
    // Claude reads nothing more until its own question is answered: the user writing in the chat instead answers it.
    for question in session.snapshot().questions {
        session.write(json!({"type": "control_response", "response": {"subtype": "success", "request_id": question.id,
            "response": {"behavior": "deny", "message": "The user wrote in the chat instead of picking an answer: their message follows."}}}))?;
    }
    session.write(user_message(text, images))
}

/// The model from here on: Claude Code switches at once.
pub async fn set_model(session: &Session, model: &str) -> Result<(), String> {
    if session.snapshot().model.as_deref() == Some(model) {
        return Ok(());
    }
    session.request(|id| json!({"type": "control_request", "request_id": id, "request": {"subtype": "set_model", "model": model}})).await?;
    let thread = session.snapshot().thread.unwrap_or_default();
    session.change(Change::Thread { thread, model: Some(model.into()), effort: None });
    Ok(())
}

/// Stops what runs: the turn, and every task in the background (a subagent left running, a long command), which an
/// interrupt of the turn alone leaves going.
pub async fn interrupt(session: &Session) -> Result<(), String> {
    for stop in session.stops() {
        let _ = session.write(stop);
    }
    if session.snapshot().turn.is_none() {
        return Ok(());
    }
    session.request(|id| json!({"type": "control_request", "request_id": id, "request": {"subtype": "interrupt"}})).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    #[test]
    fn session_ids_are_version_4_uuids() {
        let id = super::new_session_id();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!("89ab".contains(&id[19..20]));
        assert_ne!(id, super::new_session_id());
    }
}
