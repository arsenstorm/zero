//! The inbox over the socket: asks made, answered and taken back, the agents' terminals, and a task's asks through
//! Zero's own tools.

use serde_json::{Value, json};

use super::{Request, Settings, Zerod, unknown};
use crate::ask::{AgentIdentity, Ask, AskKind};
use crate::model::Conversation;

pub(super) async fn handle(zerod: &Zerod, mut request: Request) -> Result<Value, String> {
    let inbox = &zerod.inbox;
    match request.op.as_str() {
        "agentAsk" => agent_ask(zerod, &request).await,
        "create" => {
            let mut incoming: Ask =
                serde_json::from_value(request.ask.clone().ok_or("Create which ask?")?).map_err(|e| format!("Not an ask: {e}"))?;
            inbox.admit(&mut incoming)?;
            Ok(json!(inbox.create(incoming, request.keep.unwrap_or(false))))
        }
        "asks" => Ok(json!(inbox.asks())),
        "choose" => {
            crate::join::admits(zerod, &request.ask()?, request.option()?, "")?;
            inbox.choose(&request.ask()?, request.option()?);
            Ok(Value::Null)
        }
        "answerAsk" => {
            let text = request.text.as_deref().unwrap_or("");
            crate::join::admits(zerod, &request.ask()?, request.option()?, text)?;
            inbox.answer(&request.ask()?, request.option()?, text);
            Ok(Value::Null)
        }
        "reply" => {
            inbox.reply(&request.ask()?, request.text.as_deref().ok_or("Reply with text")?);
            Ok(Value::Null)
        }
        // The user's question about an open ask, from its card: to its task, the ask left open.
        "takeBack" => Ok(json!(inbox.take_back(&request.ask()?))),
        "withdraw" => {
            inbox.withdraw(&request.ask()?, request.text.as_deref());
            Ok(Value::Null)
        }
        "dismiss" => {
            inbox.dismiss(&request.ask()?);
            Ok(Value::Null)
        }
        "cancelRun" => {
            inbox.cancel_run(&request.ask()?);
            Ok(Value::Null)
        }
        // A run's sudo asking for the user's password (`zerod askpass`) with its run's token, from sudo's helper alone
        // (its peer, connection.rs): answered once the user gives it on the run's card.
        "askpass" => {
            let args = request.args.take().unwrap_or_default();
            let token = args["token"].as_str().ok_or("Which run? Its askpass token")?;
            let password = inbox.askpass(token, request.peer).await?;
            // ponytail: the answer's JSON and the socket's line buffers are freed, not wiped; zerod's own copies are.
            Ok(json!({"answer": password.as_str()}))
        }
        // The user's password for a run's sudo, from its card: to its helper alone, never kept. No text cancels.
        "runPassword" => {
            let password = request.text.take().map(zeroize::Zeroizing::new);
            inbox.give_password(&request.ask()?, password).map(|_| Value::Null)
        }
        "deliver" => {
            inbox.deliver_answer(&request.ask()?);
            Ok(Value::Null)
        }
        "message" => inbox.message(request.text.as_deref().ok_or("Message with text")?, &request.agent()?).await.map(|_| Value::Null),
        "close" => {
            inbox.close_agent(&request.agent()?, request.stop.unwrap_or(true));
            Ok(Value::Null)
        }
        "switchModel" => {
            inbox.switch_model(&request.agent()?, request.model.as_deref(), request.effort.as_deref()).await.map(|_| Value::Null)
        }
        other => unknown(other),
    }
}

/// A task asking, running or noting through Zero's own tools (the MCP server's zero_ ones): for agents whose
/// commands can't reach Zero's socket (Codex's sandbox), the same asks `zero ask`, `zero run` and `zero note` make.
async fn agent_ask(zerod: &Zerod, request: &Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    let id = request.session()?;
    let conversation = daemon.get(&id).ok_or_else(|| format!("No session {id}"))?;
    let args = request.args.clone().unwrap_or(json!({}));
    if args["tool"] == "issue" {
        let state = args["state"]
            .as_str()
            .and_then(crate::model::IssueState::named)
            .ok_or("An issue's state is one of you, over, working, waiting, parked or done")?;
        let text = |key: &str| args[key].as_str().map(String::from);
        let fields = args["fields"].as_array().map(|f| f.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        let more = crate::model::IssueMore { needs: text("needs"), pr: text("pr"), fields };
        let ticket = args["ticket"].as_str().ok_or("Which issue? Its ticket")?;
        daemon.set_issue_with(&id, ticket, state, args["text"].as_str().unwrap_or(""), &more)?;
        return Ok(json!({}));
    }
    // `zero mcp list`: the servers there are, to propose a change of one; their values aren't the agent's.
    if args["tool"] == "mcp_list" {
        return Ok(json!(daemon.mcp_servers.for_agent()));
    }
    let agent = crate::bridge::identity(&conversation, &crate::bridge::hostname());
    // zero_done: as `zero done` (Inbox::done): refused with a token, done with it, or the user asked.
    if args["tool"] == "done" {
        let said = args["text"].as_str().unwrap_or("Done").trim().to_string();
        if args["ask"].as_bool() == Some(true) && !zerod.inbox.is_worker(&agent) {
            return Ok(json!({"id": zerod.inbox.ask_done(&agent, &said).id}));
        }
        return zerod.inbox.done(&agent, &said, args["confirm"].as_str()).map(|_| json!({"done": true}));
    }
    if args["tool"] == "blocked" {
        let said = args["text"].as_str().unwrap_or("Blocked").trim().to_string();
        return zerod.inbox.blocked(&agent, &said, args["confirm"].as_str()).map(|_| json!({"blocked": true}));
    }
    let ttl = Settings::load(daemon.home()).ttl.unwrap_or(3600);
    let mut change = None;
    let mut ask = match args["tool"].as_str() {
        Some("mcp") => mcp_ask(daemon, &args, &conversation, agent, ttl)?,
        Some("loop_save" | "loop_remove") => {
            let (ask, loop_change) = super::notes::loop_ask(zerod, &args, &conversation, agent, ttl)?;
            change = Some(loop_change);
            ask
        }
        _ => ask_of(&args, &conversation, agent, ttl)?,
    };
    // `zero run --on <machine>`: its card made on that linked machine, which runs it; a worker's goes to its lead.
    if let Some((key, machine)) = crate::federation::machine_named(zerod, args["on"].as_str().unwrap_or(""))? {
        if ask.kind != crate::ask::AskKind::Run {
            return Err("Only a run goes to another machine (zero run --on)".into());
        }
        ask.cwd = args["cwd"].as_str().map(String::from);
        ask.body = format!("{} (On {machine}: it asks with zero run --on \"{machine}\".)", ask.body);
        if let Some(told) = zerod.inbox.pass_up(&ask) {
            return Ok(json!({"passed": told}));
        }
        return crate::federation::run_on(zerod, &key, &conversation, &args).await;
    }
    // A tool call returns at once, so nothing waits on the answer: it goes to the task as a message, as `--async`'s.
    if ask.kind != crate::ask::AskKind::Note {
        ask.waits = Some(false)
    }
    zerod.inbox.admit(&mut ask)?;
    // A run is decided first, a worker's too (Inbox::review): one run now goes to no card and no lead.
    let review = zerod.inbox.review(&ask).await;
    let ran = matches!(review, crate::inbox::Review::Ran { .. });
    // A worker's ask is its lead's (Inbox::pass_up): no card, the worker told where it went.
    if !ran && let Some(told) = zerod.inbox.pass_up(&ask) {
        return Ok(json!({"passed": told}));
    }
    let made = match change {
        Some(change) => zerod.inbox.create_loop(ask, change),
        None if ask.mcp.is_some() => zerod.inbox.create_mcp(ask),
        None => zerod.inbox.create_reviewed(ask, review),
    };
    Ok(json!({"id": made.id, "hint": zerod.inbox.hint(&made)}))
}

/// The ask a zero_ tool makes: `ask` a question or choice, `run` a command, `note` an update.
fn ask_of(args: &Value, conversation: &Conversation, agent: AgentIdentity, ttl: i64) -> Result<Ask, String> {
    let text = |key: &str| args[key].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    Ok(match args["tool"].as_str() {
        Some("ask") => {
            let question = text("question").ok_or("Ask what? question")?;
            let options: Vec<String> =
                args["options"].as_array().into_iter().flatten().filter_map(|o| o.as_str().map(String::from)).collect();
            let mut ask = Ask::new(if options.is_empty() { AskKind::Question } else { AskKind::Choice }, &question, agent, ttl);
            ask.options = options;
            ask.detail = text("body");
            (ask.why, ask.context) = (text("why"), text("context"));
            ask.images = args["images"].as_array().into_iter().flatten().filter_map(|i| i.as_str()).map(crate::ask::Picture::of).collect();
            ask.command = text("code");
            ask.blocks = args["block"].as_bool().unwrap_or(false);
            ask.about = text("about").map(|anchor| crate::ask::About { anchor: Some(anchor), ..Default::default() });
            ask
        }
        Some("run") => {
            let command = text("command").ok_or("Run what? command")?;
            let why = text("why").ok_or("A run says why: what you need its output for, so the user knows what they're running")?;
            let mut ask = Ask::new(AskKind::Run, "Run a command", agent, ttl);
            ask.body = why;
            ask.command = Some(command);
            ask.cwd = text("cwd").or(Some(conversation.cwd.clone()));
            ask.options = ["Run", "Reject", "Something else…"].map(String::from).to_vec();
            ask.card = args["card"].as_bool().unwrap_or(false);
            ask.expect = match text("expect") {
                Some(span) => Some(crate::stuck::parse_span(&span).ok_or("expect: how long, as 45m or 2h")?),
                None => None,
            };
            ask
        }
        Some("note") => {
            let mut note = Ask::new(AskKind::Note, "Update", agent, 0);
            note.body = text("text").ok_or("Note what? text")?;
            note.status = text("state").map(|s| if s == "merged" { "completed".into() } else { s });
            note.needs = text("needs");
            note
        }
        other => return Err(format!("No tool {other:?}: ask, run or note")),
    })
}

/// `zero mcp add`: an MCP server to add, or a change of the one there of that name, for the user to approve; kept
/// and given to the running tasks once they do (server::apply_mcp_asks).
fn mcp_ask(
    daemon: &crate::daemon::Daemon, args: &Value, conversation: &Conversation, agent: AgentIdentity, ttl: i64,
) -> Result<Ask, String> {
    use crate::mcp_servers::{McpServer, Source};
    let text = |key: &str| args[key].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let list =
        |key: &str| -> Vec<String> { args[key].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect() };
    let names =
        |key: &str| list(key).into_iter().map(|name| crate::mcp_servers::Value { name, value: None, from: Source::Keychain }).collect();
    let why = text("why").ok_or("Say why: what the server is for, so the user knows what they're adding")?;
    let proposed = McpServer {
        id: String::new(),
        name: text("name").ok_or("Which server? name")?,
        command: text("command"),
        args: list("args"),
        url: text("url"),
        env: names("env"),
        headers: names("headers"),
        workspaces: vec![],
        enabled: true,
        lazy: args["lazy"].as_bool().unwrap_or(false),
    };
    if proposed.command.is_some() == proposed.url.is_some() {
        return Err("A server runs a command or is at a URL: give one of them".into());
    }
    // "all", or workspaces by id or name: given as a list, or a comma-separated line (the CLI's).
    let workspaces = daemon.workspaces.list();
    let named: Option<Vec<String>> = match &args["workspaces"] {
        Value::String(line) => Some(line.split(',').map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect()),
        Value::Array(_) => Some(list("workspaces")),
        _ => None,
    };
    let scope = match named {
        Some(named) if named.iter().any(|w| w.eq_ignore_ascii_case("all")) => Some(vec![]),
        Some(named) => Some(
            named
                .iter()
                .map(|w| {
                    workspaces.iter().find(|k| k.id == *w || k.name.eq_ignore_ascii_case(w)).map(|k| k.id.clone()).ok_or_else(|| {
                        let known: Vec<&str> = workspaces.iter().map(|k| k.id.as_str()).collect();
                        format!("No workspace {w}: say all, or some of {}", known.join(", "))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        None => None,
    };
    let (server, was) = daemon.mcp_servers.proposal(proposed, &daemon.workspace_of(conversation), scope);
    let scope = |server: &McpServer| {
        let names: Vec<String> =
            server.workspaces.iter().map(|id| workspaces.iter().find(|w| w.id == *id).map_or(id.clone(), |w| w.name.clone())).collect();
        if names.is_empty() { "every workspace".to_string() } else { names.join(", ") }
    };
    let scoped = |server: &McpServer| format!("{}, for {}", server.describe(), scope(server));
    let (title, yes) = match &was {
        Some(_) => (format!("Change the MCP server {}?", server.id), "Change it"),
        None => (format!("Add the MCP server {}?", server.name), "Add it"),
    };
    let mut ask = Ask::new(AskKind::Approve, &title, agent, ttl);
    ask.body = match &was {
        Some(old) => format!("{why}\n\nNow: {}\nWas: {}", scoped(&server), scoped(old)),
        // Its address is the command, shown as every card shows what's approved; the words say the rest.
        // One sentence, the why then where it goes: "To read the crash reports, in the Acme Web workspace."
        None => {
            let place = match server.workspaces.len() {
                0 => "every workspace".to_string(),
                1 => format!("the {} workspace", scope(&server)),
                _ => format!("the {} workspaces", scope(&server)),
            };
            format!("{}, in {place}{}.", why.trim_end_matches('.'), server.terms())
        }
    };
    ask.options = [yes, "Reject", "Something else…"].map(String::from).to_vec();
    if was.is_none() {
        ask.command = Some(server.address());
    }
    ask.mcp = Some(server);
    Ok(ask)
}
