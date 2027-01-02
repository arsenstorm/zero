//! Sessions over the socket: started, moved and stopped, what's said to them, what's set on them, and reading them.

use serde_json::{Value, json};

use super::{RECENT, Request, VERSION, Zerod, unknown};
use crate::daemon::Rewind;
use crate::model::{Conversation, Permissions, Provider};
use crate::session::Message;

/// Tasks started, taken in, let go and archived, and zerod restarted under them.
pub(super) async fn lifecycle(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    match request.op.as_str() {
        // The user's agent files for its folder here first (agent_files.rs): a repository's memory new to this machine.
        "start" => {
            crate::agent_files::before_start(zerod, request.cwd.as_deref().filter(|c| !c.is_empty())).await;
            // A browser on a linked machine (`id@machine`): checked there first, so a refusal starts nothing.
            let named = request.browser.as_ref().and_then(Value::as_str).filter(|b| super::browser::is_elsewhere(zerod, b));
            let elsewhere = match named {
                Some(want) => Some(super::browser::pick(zerod, None, want).await?),
                None => None,
            };
            start(zerod, &request, elsewhere)
        }
        // To another machine (moving.rs): the user's alone. A task asking makes a card, and their click moves it.
        // On this machine (no `to`, or this one), pointed at another clone of its repo: a task's own, for itself or a
        // worker under it, as nothing is copied and nothing leaves. Security note: so a lead may give its worker a
        // folder outside its own, though only a clone of the same repo at the same commit and place.
        "move" => {
            if request.agent_asked == Some(true) {
                return Err("A move from another machine is the user's: ask them there (zero ask)".into());
            }
            let args = request.args.clone().unwrap_or_default();
            let task = args["task"].as_str().map(String::from).map_or_else(|| request.session(), Ok)?;
            if crate::moving::here(zerod, args["to"].as_str().unwrap_or("")) {
                if crate::federation::split(&task).is_some() {
                    return Err(format!("{task} is a task on another machine: --path points a task at a folder of its own machine"));
                }
                let id = daemon.resolve(&task)?;
                if request.task {
                    let asker = request.session()?;
                    if id != asker && !daemon.under(&asker, &id) {
                        return Err("An agent points its own task or a worker under it only".into());
                    }
                }
                let folder = args["path"].as_str().filter(|p| !p.is_empty()).ok_or("Point it at which folder? Name it with --path")?;
                let folder = std::path::Path::new(folder).components().collect::<std::path::PathBuf>().to_string_lossy().into_owned();
                daemon.repoint(&id, &folder).await?;
                return Ok(json!({"session": id, "said": format!("Pointed it at {folder}")}));
            }
            match request.task {
                true => crate::moving::propose(zerod, &request.session()?, &task, &args),
                false => crate::moving::op(zerod, &task, &args).await,
            }
        }
        "spawn" => {
            crate::agent_files::before_start(zerod, request.cwd.as_deref().filter(|c| !c.is_empty())).await;
            spawn(zerod, &request)
        }
        // A task of another machine (`id@machine`) keeps its lead as that machine has it: taking it from here would let a
        // task claim any task there.
        "adopt" | "detach" if request.thread.as_deref().and_then(crate::federation::split).is_some() => Err(format!(
            "{} is a task on another machine: adopt and detach take this machine's tasks only. Move it here first (zero move), \
             or start a worker there with zero spawn --on",
            request.thread.as_deref().unwrap_or_default()
        )),
        // From a session: the task or Claude Code session becomes its worker.
        // By the task running it (args.by), else the lead itself.
        "adopt" if request.session.is_some() => {
            let lead = request.session()?;
            let by = request.args.as_ref().and_then(|a| a["by"].as_str()).unwrap_or(&lead).to_string();
            daemon.adopt_into(&lead, request.thread.as_deref().ok_or("Which task or session?")?, &by).map(|id| json!({"session": id}))
        }
        "adopt" => {
            let options = crate::daemon::Options {
                workspace: None,
                label: request.label.clone(),
                ticket: request.ticket.clone(),
                permissions: request.permissions,
                maker: maker(&request),
                ..Default::default()
            };
            daemon
                .adopt(
                    request.provider.unwrap_or(Provider::Claude),
                    request.thread.as_deref().ok_or("Which session?")?,
                    request.cwd.as_deref().ok_or("Which folder?")?,
                    options,
                )
                .map(|id| json!({"session": id}))
        }
        // The user's move from the task menu: under another task (args.parent), or with none a task of its own.
        "setParent" => {
            let parent = request.args.as_ref().and_then(|a| a["parent"].as_str());
            daemon.set_parent(&request.session()?, parent, None).map(|_| Value::Null)
        }
        // The user's move from the task menu: out of its own new folder, into a project (args: cwd).
        "setCwd" => daemon.move_to(&request.session()?, request.cwd.as_deref().ok_or("Which folder?")?).await.map(|_| Value::Null),
        // A worker let go of its lead: a task of its own.
        // By the task running `zero detach`, when it says (its session).
        "detach" => {
            let by = request
                .session
                .as_deref()
                .ok_or("zero detach runs inside a task, for its own workers; the user detaches any task from its menu")?;
            daemon.detach(request.thread.as_deref().ok_or("Which worker? Its task's id")?, Some(by)).map(|_| Value::Null)
        }
        // A Claude Code, Codex or OpenCode session from outside Zero, by its id: a task, offline, not opened.
        "migrate" => {
            let options = crate::daemon::Options {
                workspace: request.workspace_id(),
                label: request.label.clone(),
                ticket: request.ticket.clone(),
                maker: maker(&request),
                ..Default::default()
            };
            daemon.migrate(request.thread.as_deref().ok_or("Which session? Its id")?, options).map(|id| json!({"session": id}))
        }
        // Put away already (a finished worker is, an hour after its report): closing it again is done, not an error.
        "archive" if daemon.is_archived(&request.session()?) => Ok(Value::Null),
        "archive" => daemon.archive(&request.session()?).await.map(|_| Value::Null),
        "archiveTasks" => archive_tasks(zerod, &request).await,
        "unarchive" => daemon.unarchive(&request.session()?).map(|back| json!(back)),
        "saveForLater" => save_for_later(zerod, &request.session()?),
        // Back from Later: on the board again, off hold, and its item done.
        "resumeLater" => {
            let args = request.args.clone().unwrap_or(json!({}));
            let item = zerod.later.view(args["item"].as_str().ok_or("Which item?")?, None)?;
            let session = item.resume.ok_or("That item isn't a task saved for later")?;
            // Later is every machine's (shared.rs): a task of another machine's is brought back there, item and all.
            if daemon.session(&session).is_err()
                && let Some(device) = crate::federation::holding(zerod, &session)
            {
                let there = json!({"op": "resumeLater", "args": {"item": item.id}});
                return crate::federation::forward(zerod, &device, there, crate::devices::Level::Work).await;
            }
            daemon.bring_back(&session).await;
            zerod.later.edit(&item.id, crate::later::Edit { done: Some(true), ..Default::default() })?;
            crate::shared::later_written(zerod, &item.id);
            let _ = zerod.notices.send("later");
            Ok(json!({"session": session}))
        }
        // With the archives that wait for an away machine (`held`), newest first.
        "archived" => {
            let mut rows = daemon.archived(request.limit.unwrap_or(1000));
            rows.extend(crate::federation::archiving(zerod));
            rows.sort_by_key(|row| std::cmp::Reverse(row["at"].as_i64()));
            Ok(json!(rows))
        }
        // What a task left running, stopped: the things named in args.things, else all of it.
        "stopLeft" => {
            let things: Option<Vec<String>> = request.args.as_ref().and_then(|a| serde_json::from_value(a["things"].clone()).ok());
            daemon.stop_left(&request.session()?, things.as_deref()).await.map(|stopped| json!({"stopped": stopped}))
        }
        // While a restart waits for turns to pause: what it's waiting for.
        "restartStatus" => {
            let mut status = daemon.restart_status();
            status["last"] = crate::carried::last(daemon.home());
            Ok(status)
        }
        // `fresh`: out instead of becoming the new build, for whoever starts zerod (launchd or the app) to start a new one:
        // the way out of a zerod started under a browser, as a process can't drop the quarantine it was started with.
        "restart" => Ok(restart(zerod, request.args.as_ref().is_some_and(|a| a["fresh"] == true))),
        other => unknown(other),
    }
}

/// A task's turn and terminal: resumed, interrupted, stopped, paused, switched, rewound or branched.
pub(super) async fn control(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    match request.op.as_str() {
        "release" => daemon.release(&request.session()?).map(|_| Value::Null),
        "resume" => daemon.resume(&request.session()?).await.map(|_| Value::Null),
        // Another machine's task: its CLI started there, in a terminal here over SSH (federation::terminal_there).
        "openTerminal" if crate::federation::folder_there(zerod, &request.session()?).is_some() => {
            crate::federation::terminal_there(zerod, &request.session()?).await
        }
        "openTerminal" => daemon.open_terminal(&request.session()?).await.map(|terminal| json!({"terminal": terminal})),
        // A linked machine's Continue in Terminal on a task here: the script its terminal runs over SSH.
        "openTerminalThere" => daemon.open_terminal_there(&request.session()?).await.map(|script| json!({"script": script})),
        "rewindPreview" => daemon.rewind_preview(&request.session()?, request.message.as_deref().ok_or("Back to which message?")?),
        "rewind" => {
            let what = match (request.conversation.unwrap_or(true), request.code.unwrap_or(false)) {
                (true, false) => Rewind::Conversation,
                (false, true) => Rewind::Code,
                (true, true) => Rewind::Both,
                (false, false) => return Err("Rewind what? The conversation, the code or both".into()),
            };
            daemon.rewind(&request.session()?, request.message.as_deref().ok_or("Back to which message?")?, what, request.messages).await
        }
        "unrewind" => {
            daemon.unrewind(&request.session()?, request.undo.as_deref(), request.conversation.unwrap_or(false)).await.map(|_| Value::Null)
        }
        "branch" => daemon.branch(&request.session()?, request.message.as_deref().ok_or("Branch from which message?")?),
        "closeTerminal" => daemon.close_terminal(&request.session()?).await.map(|_| Value::Null),
        "switch" => {
            let provider = request.provider.ok_or("Switch to which provider: codex, claude or opencode?")?;
            daemon.switch(&request.session()?, provider, request.choice()).await.map(|_| Value::Null)
        }
        "interrupt" => daemon.interrupt(&request.session()?).await.map(|_| Value::Null),
        "stop" => daemon.stop(&request.session()?).map(|_| Value::Null),
        "restartAgent" => daemon.restart_agent(&request.session()?).await.map(|_| Value::Null),
        // The tasks named (every task, none named) and their workers: on hold, and off it. A working one is given five
        // minutes to wrap up.
        "pause" => Ok(json!(daemon.pause(&request.sessions.clone().unwrap_or_default(), std::time::Duration::from_secs(5 * 60)).await)),
        // A task named that couldn't start for its words, or whose words wait for what a lead can't lift (signed out, a
        // limit, the user's own words): why, as the error, so `zero unpause NAME` says it and fails.
        "unpause" => {
            let named = request.sessions.clone().unwrap_or_default();
            let (resumed, mut why) = daemon.unpause_saying(&named).await;
            why.extend(
                named.iter().filter(|id| !resumed.contains(id)).filter_map(|id| daemon.waiting_why(id).map(|w| format!("{id} {w}"))),
            );
            // None named (the app's Resume of every paused task): the list, a task that can't start only logged.
            match (why.is_empty() || named.is_empty(), resumed.is_empty()) {
                (true, _) => Ok(json!(resumed)),
                (false, true) => Err(why.join("; ")),
                (false, false) => Err(format!("unpaused {}; {}", resumed.join(" "), why.join("; "))),
            }
        }
        other => unknown(other),
    }
}

/// What's said to a task: a message now or after its turn, an answer to what it asked, and the user having seen it.
pub(super) async fn messages(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    match request.op.as_str() {
        "send" => {
            let (id, text, images) = message(zerod, &request, "Send needs text")?;
            let text = zerod.inbox.with_open_asks(&id, text);
            // `item`: the app's id for it, which zerod's item for the message keeps.
            let sent = request.item.as_ref().and_then(Value::as_str);
            let message = Message { text: &text, images: &images, context: None, sent };
            // An agent's (`zero send` to its own task, here or on the Mac that forwarded it) waits for its turn's step.
            let sent = match request.task || request.agent_asked == Some(true) {
                true => daemon.send(&id, message, request.choice()).await,
                false => daemon.send_now(&id, message, request.choice()).await,
            };
            sent.map(|_| Value::Null)
        }
        // For after the current turn: queued, one turn each; between turns it goes now.
        "queue" => {
            let (id, text, images) = message(zerod, &request, "Queue needs text")?;
            daemon.queue_as(&id, &text, &images, request.item.as_ref().and_then(Value::as_str)).map(|queued| json!(queued))
        }
        "unqueue" => daemon
            .unqueue(&request.session()?, request.item.as_ref().and_then(Value::as_str).ok_or("Which queued message?")?)
            .map(|queued| json!(queued)),
        // From another task when `from` says which: marked as its words.
        "notify" => daemon
            .notify_and_start(
                &daemon.resolve(&request.session()?)?,
                request.from.as_deref().unwrap_or("zero"),
                request.text.as_deref().ok_or("Notify with text")?,
            )
            .await
            .map(|held| held.map_or(Value::Null, |why| json!({"held": why}))),
        // The user asks two tasks to work together.
        "introduce" => daemon
            .introduce(&request.session()?, request.args.as_ref().and_then(|a| a["other"].as_str()).ok_or("Introduce to which task?")?)
            .map(|_| Value::Null),
        "decide" => {
            let approval = request.approval.as_deref().ok_or("Which approval?")?;
            let choice = request.choice.as_deref().ok_or("Which choice?")?;
            daemon.decide(&request.session()?, approval, choice).await.map(|_| Value::Null)
        }
        "answer" => {
            let question = request.question.as_deref().ok_or("Which question?")?;
            let answers = request.answers.as_ref().ok_or("Answer with answers")?;
            daemon.answer(&request.session()?, question, answers).await.map(|_| Value::Null)
        }
        // The user saw a task's reply, on whichever client: Replied settles to Idle five minutes on, everywhere.
        "seen" => daemon.mark_seen(&request.session()?, request.answer.as_deref(), request.at).map(|_| Value::Null),
        other => unknown(other),
    }
}

/// What's set on a task: its name and ticket, permissions, workspace, place, attributes and tables.
pub(super) async fn properties(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    match request.op.as_str() {
        "label" => daemon.label(&request.session()?, request.label.as_deref(), request.ticket.as_deref()).map(|_| Value::Null),
        "setPermissions" => daemon
            .set_permissions(&request.session()?, request.permissions.ok_or("Which permissions: auto, unrestricted or full?")?)
            .await
            .map(|_| Value::Null),
        "setAdvisor" => daemon.set_advisor(&request.session()?, request.advisor.as_deref()).await.map(|_| Value::Null),
        "placeInWorkspace" => daemon.place_in_workspace(&request.session()?, request.workspace_id().as_deref()).map(|_| Value::Null),
        // The user's word on where a task stands, as its agent's confirmed note would say it: done when the last of it was
        // theirs, waiting or blocked on what the agent can't see. What the agent's activity says (working, asking) isn't
        // theirs to set.
        "setStatus" => {
            let state = request.state.as_deref().filter(|s| matches!(*s, "done" | "waiting" | "blocked"));
            let state = state.ok_or("A task's status is one of done, waiting or blocked")?;
            let task = daemon.get(&request.session()?).ok_or("No such session")?;
            zerod.inbox.mark(&crate::bridge::identity(&task, &crate::bridge::hostname()), state);
            // Its issue rows that say otherwise take the user's word: a row left Done, or over to them, on a task they marked
            // waiting.
            use crate::model::IssueState;
            // Waiting or blocked: not on the user, nor done.
            let (to, all) = match state {
                "done" => (IssueState::Done, true),
                "waiting" => (IssueState::Waiting, false),
                _ => (IssueState::Parked, false),
            };
            let against = |s: IssueState| all || matches!(s, IssueState::Done | IssueState::You | IssueState::Over);
            for issue in task.issues.iter().filter(|i| i.state != to && against(i.state)) {
                daemon.set_issue(&task.id, &issue.ticket, to, &issue.text)?;
            }
            Ok(Value::Null)
        }
        // One of the issues the task drives, its row set: who has it, and what it needs, where it stands or why parked.
        "issue" => {
            let state = request
                .state
                .as_deref()
                .and_then(crate::model::IssueState::named)
                .ok_or("An issue's state is one of you, over, working, waiting, parked or done")?;
            let more = crate::model::IssueMore {
                needs: request.needs.clone(),
                pr: request.pr.clone(),
                fields: request.fields.clone().unwrap_or_default(),
            };
            daemon
                .set_issue_with(
                    &request.session()?,
                    request.ticket.as_deref().ok_or("Which issue? Its ticket")?,
                    state,
                    request.text.as_deref().unwrap_or(""),
                    &more,
                )
                .map(|_| Value::Null)
        }
        "attr" => daemon
            .set_attribute(&request.session()?, request.name.as_deref().ok_or("Which attribute?")?, request.value.as_deref())
            .map(|_| Value::Null),
        "table" => daemon
            .table(
                &request.session()?,
                request.title.as_deref().unwrap_or(""),
                request.columns.clone().unwrap_or_default(),
                request.rows.clone().unwrap_or_default(),
            )
            .map(|_| Value::Null),
        "place" => daemon.set_place(&request.session()?, request.place.as_deref()).map(|_| Value::Null),
        // `zero expect 20m "the full suite"`: how long the agent's step under way takes.
        "expect" => {
            let span = request.value.as_deref().unwrap_or("");
            let seconds = crate::stuck::parse_span(span).ok_or_else(|| format!("{span:?} isn't a duration: 90s, 20m, 1h30m"))?;
            daemon.session(&request.session()?)?.expect(seconds, request.text.as_deref().unwrap_or(""));
            Ok(Value::Null)
        }
        "stopCommand" => {
            let item = request.item.as_ref().and_then(|i| i.as_str()).ok_or("Which command?")?;
            daemon.stop_command(&request.session()?, item).map(|_| Value::Null)
        }
        other => unknown(other),
    }
}

/// Reading sessions: the list, one session or a page of its items, a lead's workers, and waiting on them to settle.
pub(super) async fn reads(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    match request.op.as_str() {
        "hello" => {
            let sandbox = crate::seatbelt::sandbox(daemon.no_sandbox());
            let integrations = super::integrations::links(&zerod.integrations);
            let name = super::machines::own_name(zerod);
            Ok(json!({"version": VERSION, "pid": std::process::id(), "events": super::EVENTS, "sandbox": sandbox,
                "integrations": integrations, "name": name}))
        }
        "selfCheck" => Ok(crate::self_check::report(daemon.home())),
        "list" => {
            crate::urls::claim(zerod);
            let mut list: Vec<Value> = daemon.sessions().iter().map(|s| summary(&s.summary())).collect();
            if request.macs == Some(true) {
                crate::federation::refresh(zerod).await;
                // A worker here of a lead elsewhere under it, as every machine's tasks are listed as if on one.
                list.iter_mut().for_each(|row| crate::federation::under_lead(zerod, row));
                list.extend(crate::federation::list(zerod))
            }
            Ok(json!(list))
        }
        // A task moved to another machine answers on its old id where it went (moving.rs).
        "get" | "recent" | "items" if crate::moving::moved_to(zerod, request.session.as_deref().unwrap_or("")).is_some() => {
            Ok(json!({"movedTo": crate::moving::moved_to(zerod, request.session.as_deref().unwrap_or(""))}))
        }
        "moveFolders" => crate::moving::suggest(zerod, &request.session()?).await,
        "locate" => crate::urls::locate(zerod, request.short.as_deref().unwrap_or_default()).await,
        "get" => {
            let session = daemon.session(&request.session()?)?;
            let parked = !session.is_loaded();
            in_order_unless(parked, move || Ok(json!(session.snapshot()))).await
        }
        // Its workers here, then those on linked machines (`zero spawn --on`), as last heard of.
        "workers" => {
            let lead = request.session()?;
            let here = daemon.sessions().into_iter().map(|s| s.summary()).filter(|c| c.parent.as_deref() == Some(lead.as_str()));
            Ok(json!(here.map(|c| summary(&c)).chain(crate::federation::workers_of(zerod, &lead)).collect::<Vec<_>>()))
        }
        "result" => Ok(json!({"answer": daemon.last_answer(&request.session()?)})),
        "wait" => wait(zerod, &request).await,
        "usage" => {
            Ok(json!(daemon.usage().into_iter().map(|(provider, usage)| json!({"provider": provider, "usage": usage})).collect::<Vec<_>>()))
        }
        // Whole sessions, not the list's: a row falls back on its lead's last answer.
        // Each session as a summary: its latest answer for Now, not its whole conversation.
        "board" => Ok(json!(zerod.board())),
        // A session's latest items and how many came before: what a lazy subscriber shows when it opens one.
        "recent" => {
            let session = daemon.session(&request.session()?)?;
            let parked = !session.is_loaded();
            in_order_unless(parked, move || {
                let (conversation, earlier) = session.recent(RECENT);
                Ok(json!({"conversation": conversation, "earlier": earlier}))
            })
            .await
        }
        "items" => {
            let session = daemon.session(&request.session()?)?;
            let limit = request.limit.unwrap_or(60);
            off_runtime(move || Ok(json!(session.items(request.before.as_deref(), request.from.as_deref(), limit)))).await
        }
        "window" => {
            let session = daemon.session(&request.session()?)?;
            let limit = request.limit.unwrap_or(60);
            off_runtime(move || {
                let (items, earlier, later) = session.window(request.from.as_deref(), request.after.as_deref(), limit);
                Ok(json!({"items": items, "earlier": earlier, "later": later}))
            })
            .await
        }
        "outline" => {
            let session = daemon.session(&request.session()?)?;
            off_runtime(move || Ok(session.outline())).await
        }
        // A link into the conversation ("#bench-plan", an item's id): the passage it names, wherever it is.
        "anchor" => {
            let session = daemon.session(&request.session()?)?;
            let anchor = request.text.clone().ok_or("Which anchor? text")?;
            off_runtime(move || Ok(json!(crate::about::linked(&session.items(None, None, usize::MAX), &anchor)?))).await
        }
        other => unknown(other),
    }
}

/// A read that may replay a parked task's transcript (seconds for a big one), on a thread of its own: on the
/// runtime's it held up every request and feed scheduled there.
async fn off_runtime(read: impl FnOnce() -> Result<Value, String> + Send + 'static) -> Result<Value, String> {
    tokio::task::spawn_blocking(read).await.map_err(|e| e.to_string())?
}

/// A snapshot read where the request came in, so it goes out before the changes made after it (a linked machine
/// takes a task's stream from its snapshot on); a parked task's, which nothing streams and which may replay, off the
/// runtime.
async fn in_order_unless(parked: bool, read: impl FnOnce() -> Result<Value, String> + Send + 'static) -> Result<Value, String> {
    if parked { off_runtime(read).await } else { read() }
}

/// A new task; a loop named in the prompt (@name) is given as its words, and its use recorded once the session exists.
fn start(zerod: &Zerod, request: &Request, elsewhere: Option<String>) -> Result<Value, String> {
    let provider = request.provider.ok_or("Start needs a provider: codex, claude or opencode")?;
    // No folder: zerod makes the task one of its own in ~/Zero.
    let mut options = options(request, request.cwd.clone().filter(|c| !c.is_empty()), Some(request.permissions.unwrap_or_default()));
    // The caller's id for it, so a page draws it at once: zerod checks it as it makes it.
    options.id = request.new_session.clone();
    // Its browser, picked on New task: checked first, so a refusal starts nothing; kept before its first call. The work
    // Zero picks none: a page's or the standalone's pick sent to it starts on its default.
    let named = request.browser.as_ref().and_then(Value::as_str).filter(|_| elsewhere.is_none());
    let default = named.is_some() && !zerod.browsers.picks();
    let browser = named.filter(|_| !default).map(|b| zerod.browsers.pick_for(None, b)).transpose()?;
    let (prompt, loops) = zerod.loops.expand(request.prompt.as_deref().unwrap_or(""));
    let id = zerod.daemon.start(provider, &prompt, options)?;
    // By the key just checked; a device removed in between leaves the task the default, started either way.
    if let Some(browser) = browser {
        let _ = zerod.browsers.pick_for(Some(&id), &browser);
    }
    if let Some(there) = elsewhere {
        zerod.browsers.choose_elsewhere(&id, &there);
    }
    for name in &loops {
        zerod.loops.record(name, &id, "lead")
    }
    Ok(if default { json!({"session": id, "browser": "default"}) } else { json!({"session": id}) })
}

/// A worker for the session, on its lead's provider unless the request names one; `own`, a lead beside it instead.
fn spawn(zerod: &Zerod, request: &Request) -> Result<Value, String> {
    let lead = request.session()?;
    let provider = match request.provider {
        Some(provider) => provider,
        None => zerod.daemon.get(&lead).ok_or_else(|| format!("No session {lead}"))?.provider,
    };
    let options = options(request, request.cwd.clone(), request.permissions);
    let (prompt, loops) = zerod.loops.expand(request.prompt.as_deref().unwrap_or(""));
    let id = zerod.daemon.spawn_as(&lead, provider, &prompt, options, request.own)?;
    for name in &loops {
        zerod.loops.record(name, &id, if request.own { "lead" } else { "worker" })
    }
    Ok(json!({"session": id}))
}

/// A new task's options as the request gives them, with its folder and permissions.
fn options(request: &Request, cwd: Option<String>, permissions: Option<Permissions>) -> crate::daemon::Options {
    crate::daemon::Options {
        cwd,
        reports_to: None,
        workspace: request.workspace_id(),
        model: request.model.clone(),
        effort: request.effort.clone(),
        advisor: request.advisor.clone(),
        permissions,
        label: request.label.clone(),
        ticket: request.ticket.clone(),
        force: request.force.unwrap_or(false),
        images: request.images.clone().unwrap_or_default(),
        signin: request.signin.as_ref().and_then(Value::as_str).map(String::from),
        parent: None,
        id: None,
        maker: maker(request),
    }
}

/// The task asking, when an agent asks (the agents' socket): what it makes believes a repository only as far as it does.
/// An agent on another Mac (its zerod said so, over its link) is no task here: what it starts believes none.
fn maker(request: &Request) -> Option<String> {
    match request.agent_asked {
        Some(true) => Some(ANOTHER_MACS_AGENT.into()),
        _ => request.task.then(|| request.session.clone()).flatten(),
    }
}

/// The maker of a task an agent on another Mac started: no task here, so its start believes no repository.
pub(crate) const ANOTHER_MACS_AGENT: &str = "another Mac's agent";

/// What's sent or queued: the session, its words (a loop named in them given as its words, its use recorded as the
/// task's, a lead's or a worker's) and its images.
fn message(zerod: &Zerod, request: &Request, needs: &'static str) -> Result<(String, String, Vec<String>), String> {
    let images = request.images.clone().unwrap_or_default();
    let text = request.text.as_deref().filter(|t| !t.trim().is_empty() || !images.is_empty()).ok_or(needs)?;
    let (text, loops) = zerod.loops.expand(text);
    // By its name too, when one task has it.
    let id = zerod.daemon.resolve(&request.session()?)?;
    let role = if zerod.daemon.summary(&id).is_some_and(|c| c.parent.is_some()) { "worker" } else { "lead" };
    for name in &loops {
        zerod.loops.record(name, &id, role)
    }
    Ok((id, text, images))
}

/// How long a restart waits for the requests it accepted to be answered.
const IN_FLIGHT_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// A new build is on disk: turns under way pause between steps, then zerod becomes the new one, which carries them on.
/// Answered at once; the restart happens when the last turn has paused.
fn restart(zerod: &Zerod, fresh: bool) -> Value {
    let (daemon, inbox) = (zerod.daemon.clone(), zerod.inbox.clone());
    // The app hears a restart is under way, and asks what it waits for.
    let _ = zerod.notices.send("restarting");
    let check = crate::ask::new_id();
    let id = check.clone();
    let server = zerod.clone();
    tokio::spawn(async move {
        // A zerod launchd didn't start leaves for the LaunchAgent's: the one-time move to it. That one has another pid,
        // and ends what's handed to this one: so nothing is, and each turn is paused between steps to carry on there.
        let fresh = fresh || crate::launchd::should_hand_over(daemon.home());
        let (handed, paused) = daemon.ready_for_restart(fresh).await;
        eprintln!(
            "zerod: restarting as the new build; {} process(es) handed over, {} turn(s) paused to carry on",
            handed.len(),
            paused.len()
        );
        if fresh {
            crate::launchd::leave_for_fresh(daemon.home());
        }
        // Nothing accepted from here: connections wait in the kernel's queue for the new build (ipc::handed). What was
        // accepted is answered first, up to IN_FLIGHT_WAIT, and a moment lets the answers be written. ponytail: a
        // request slower than that is cut off (its client sees the connection close).
        // The terminals end (their ptys would close at the exec): their pages told why while they're still served.
        crate::terminal::end_all(&server, "restart");
        #[cfg(unix)]
        crate::ipc::handed::hold();
        if !crate::ipc::IN_FLIGHT.idle(IN_FLIGHT_WAIT).await {
            eprintln!("zerod: restarting with requests still in flight: they're cut off");
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        // What the new build is to have carried over (`zerod restart` prints its check): read last, so a watch that
        // ended meanwhile isn't counted.
        crate::carried::record(&daemon, &inbox, &id, &handed);
        // The runs' askpass tokens, for a sudo that asks after the exec (memory alone had them).
        inbox.keep_askpass_for_restart();
        crate::process::replace_self();
    });
    json!({"restarting": true, "check": check})
}

/// Waits on the sessions (all of them, or `any` one) to settle, each then as how it ended.
async fn wait(zerod: &Zerod, request: &Request) -> Result<Value, String> {
    let ids = request.sessions.clone().ok_or("Wait on which sessions?")?;
    let timeout = std::time::Duration::from_secs(request.timeout.unwrap_or(30 * 60));
    let settled = zerod.daemon.wait(&ids, request.any.unwrap_or(false), timeout).await?;
    Ok(json!(settled_rows(&settled, "")))
}

/// What `zero wait` gives of each task it waited on, its id suffixed with `at` (a machine's, for a lead elsewhere).
pub(crate) fn settled_rows(settled: &[Conversation], at: &str) -> Vec<Value> {
    settled
        .iter()
        .map(|c| {
            json!({
                "id": format!("{}{at}", c.id), "label": c.label, "ticket": c.ticket, "attention": c.attention(), "answer": c.answer(),
                "error": c.failure.as_ref().map(|f| &f.message), "stalled": c.stalled,
            })
        })
        .collect()
}

/// A session for a list: everything but its items, and how it's doing, which can't be told without them.
pub(super) fn summary(conversation: &Conversation) -> Value {
    let mut summary = json!(Conversation { items: vec![], ..conversation.clone() });
    summary["attention"] = json!(conversation.attention());
    summary
}

/// A task saved for later, whole: off the board and on hold, with an item in Later, its name for a note and its last
/// answer behind it, that resumes it.
fn save_for_later(zerod: &Zerod, id: &str) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    let task = daemon.get(id).ok_or_else(|| format!("No session {id}"))?;
    let name = crate::bridge::label(&task);
    let note: String = name.chars().take(crate::later::NOTE).collect();
    let artifact = task.answer().map(crate::board::without_ending).unwrap_or_default().to_string();
    let item = zerod.later.save(crate::later::New {
        note,
        artifact,
        from: Some(id.into()),
        task: Some(name),
        workspace: Some(daemon.workspace_of(&task)),
        asked: true,
        resume: Some(id.into()),
        ..Default::default()
    })?;
    crate::shared::later_written(zerod, &item.id);
    daemon.save_for_later(id)?;
    let _ = zerod.notices.send("later");
    Ok(json!(item))
}

/// `zero archive`, by the agent of `request.session` (the caller): a row per task named (none: its own), archived or
/// why not. Its own task goes once its turn ends, so its final answer lands; a worker under it at once, as `zero
/// close`; another task, here or on a linked machine, only once it's done (Zerod::not_done); never one above it,
/// which would take it along. Each archive is logged: which task archived which.
async fn archive_tasks(zerod: &Zerod, request: &Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    let caller = request.session.clone().ok_or("zero archive runs inside a task; the user archives any task from its menu")?;
    let named = request.sessions.clone().filter(|ids| !ids.is_empty()).unwrap_or_else(|| vec![caller.clone()]);
    let own = crate::federation::own_short(zerod);
    let rows = zerod.board();
    let mut out = vec![];
    for reference in named {
        let said = |archived: bool, why: Option<&str>| json!({"task": reference, "archived": archived, "why": why});
        let mine = daemon.own(&caller, &reference);
        if mine.as_deref() == Some(caller.as_str()) {
            archive_after_turn(zerod.clone(), caller.clone());
            out.push(said(false, Some("archived once this turn ends")));
            continue;
        }
        let answer: Result<Option<String>, String> = match (mine, crate::federation::split(&reference).filter(|(_, at)| *at != own)) {
            (Some(worker), _) if daemon.is_archived(&worker) => Ok(None),
            (Some(worker), _) => daemon.archive(&worker).await.map(|_| None),
            (None, Some(_)) => archive_elsewhere(zerod, &caller, &reference).await,
            (None, None) => {
                let id = crate::federation::split(&reference).map_or(reference.as_str(), |(bare, _)| bare);
                // Its worker on another machine by name, as `zero close` finds it.
                let there = crate::federation::worker_elsewhere(zerod, &caller, &reference);
                if let Some(worker) = there {
                    crate::federation::close_elsewhere(zerod, &caller, &worker).await.map(|_| None)
                } else if daemon.under(id, &caller) {
                    Err("it is your lead: archiving it would take you with it".into())
                } else if daemon.is_archived(id) {
                    Ok(None)
                } else if let Some(why) = zerod.not_done(&rows, id) {
                    Err(why)
                } else {
                    daemon.archive(id).await.map(|_| None)
                }
            }
        };
        match answer {
            Ok(note) => {
                eprintln!("zerod: {caller} archived {reference}");
                out.push(said(true, note.as_deref()))
            }
            Err(why) => out.push(said(false, Some(&why))),
        }
    }
    Ok(json!(out))
}

/// Another machine's task (`id@machine`): the caller's lead there is refused; any other is that machine's to archive,
/// the caller's worker at once, as `zero close`, another task only if it's done there. That machine away, it's judged
/// there once it's back: said so.
async fn archive_elsewhere(zerod: &Zerod, caller: &str, reference: &str) -> Result<Option<String>, String> {
    if zerod.daemon.get(caller).and_then(|c| c.reports_to).as_deref() == Some(reference) {
        return Err("it is your lead: archiving it would take you with it".into());
    }
    let answer = crate::federation::archive_done_elsewhere(zerod, caller, reference).await?;
    Ok(answer["held"].as_bool().filter(|held| *held).map(|_| {
        let text = answer["text"].as_str().unwrap_or("its machine is away");
        format!("{text}, if that machine takes it then")
    }))
}

/// The caller's own task, put away once the turn it asked in ends. Words given it since (a next turn), or words
/// waiting or an ask it left open at the end, are the user's to see: it stays. ponytail: kept in memory, so a zerod
/// restart before the turn ends forgets it.
fn archive_after_turn(zerod: Zerod, id: String) {
    // The latest words it was given (the user's, or Zero's: a report, an event): newer ones began another turn.
    let said = |c: Conversation| c.items.iter().rev().find(|i| matches!(i.kind, crate::model::ItemKind::User { .. })).map(|i| i.id.clone());
    let asked = zerod.daemon.get(&id).map(said);
    tokio::spawn(async move {
        let daemon = &zerod.daemon;
        if daemon.wait(std::slice::from_ref(&id), false, std::time::Duration::from_secs(24 * 3600)).await.is_err()
            || daemon.is_archived(&id)
        {
            return;
        }
        let asking = zerod.board().iter().any(|r| r.session == id && r.own == crate::board::State::NeedsYou);
        if daemon.get(&id).map(said) != asked || daemon.words_wait(&id) || asking {
            return eprintln!("zerod: {id} asked to be archived, kept: words reached it since or wait for it, or it asks the user");
        }
        match daemon.archive(&id).await {
            Ok(()) => eprintln!("zerod: {id} archived itself"),
            Err(why) => eprintln!("zerod: couldn't archive {id} as it asked: {why}"),
        }
    });
}
