//! What's said to a task and when: sent now, queued for after its turn, told between turns; and its turn's
//! process resumed, interrupted, switched to another provider or stopped.

use super::*;

impl Daemon {
    /// A message of the user's for after the current turn: queued behind what's already waiting, one turn each.
    /// Between turns already, it goes now. Queueing releases a held queue: the user is back with it.
    pub fn queue(&self, id: &str, text: &str, images: &[String]) -> Result<Queued, String> {
        self.queue_as(id, text, images, None)
    }

    /// Queued under the app's own id for it (its copy in the strip until zerod's queue has it), or a new one: the
    /// message zerod sends on carries it.
    pub fn queue_as(&self, id: &str, text: &str, images: &[String], sent: Option<&str>) -> Result<Queued, String> {
        let session = self.session(id)?;
        if text.trim().is_empty() && images.is_empty() {
            return Err("A message needs words or an image".into());
        }
        let item = sent.filter(|s| !s.is_empty()).map_or_else(new_id, String::from);
        let queued = Queued { id: item, text: text.into(), images: images.to_vec(), report: false, urgent: false, held: false };
        self.pending.lock().unwrap().entry(id.into()).or_default().push(queued.clone());
        self.let_go(id);
        if between_turns(&session.summary()) {
            self.deliver(id)
        }
        Ok(queued)
    }

    /// Takes a queued message back.
    pub fn unqueue(&self, id: &str, item: &str) -> Result<Queued, String> {
        let taken = {
            let mut pending = self.pending.lock().unwrap();
            let list = pending.get_mut(id).ok_or("Nothing is queued")?;
            let index = list.iter().position(|q| q.id == item).ok_or("That message isn't queued any more")?;
            list.remove(index)
        };
        self.keep_pending(id);
        Ok(taken)
    }

    /// Lets a held queue go on.
    pub fn release(&self, id: &str) -> Result<(), String> {
        self.session(id)?;
        self.let_go(id);
        let _ = self.queues.send(());
        self.deliver(id);
        Ok(())
    }

    /// The user's messages waiting for `id`, in order (reports aren't theirs to see), and whether they're held.
    pub fn queued(&self, id: &str) -> (Vec<Queued>, bool) {
        let list: Vec<Queued> =
            self.pending.lock().unwrap().get(id).map(|l| l.iter().filter(|q| !q.report).cloned().collect()).unwrap_or_default();
        let held = self.held.lock().unwrap().contains(id) || list.iter().any(|q| q.held);
        (list, held)
    }

    /// Whether any words wait for `id`, reports and other tasks' too (`queued` shows the user's alone), or are on their
    /// way to it: a task they resume isn't put away as finished.
    pub fn words_wait(&self, id: &str) -> bool {
        self.pending.lock().unwrap().get(id).is_some_and(|list| !list.is_empty()) || self.delivering.lock().unwrap().contains(id)
    }

    /// Every session's queue, for the board.
    pub fn queues(&self) -> HashMap<String, (Vec<Queued>, bool)> {
        let held = self.held.lock().unwrap();
        self.pending
            .lock()
            .unwrap()
            .iter()
            .map(|(id, list)| {
                let held = held.contains(id) || list.iter().any(|q| q.held);
                (id.clone(), (list.iter().filter(|q| !q.report).cloned().collect::<Vec<_>>(), held))
            })
            .filter(|(_, (list, _))| !list.is_empty())
            .collect()
    }

    /// Stops the session's process, if it has one, and waits for it to be gone. Between turns, its runs in the
    /// background (each in a process group of its own) outlive it, and the agent started after has no notice of them:
    /// Zero watches them, and tells the task when they've ended (watch_runs).
    pub(super) async fn take_offline(&self, session: &Session) {
        if !session.is_attached() {
            return;
        }
        let runs = outliving(session);
        session.stop();
        for _ in 0..100 {
            if session.summary().status == Status::Offline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // Its callers give up on a task still attached, so said: a view that outlived its bwrap held the task this way,
        // unseen (2026-12-25).
        if session.is_attached() {
            eprintln!("zerod: {}'s agent was stopped and its output is still open 5 s later", session.id());
        }
        if let Some((names, pids)) = runs {
            self.watch_runs(session.id(), names, pids)
        }
    }

    /// Waits for `pids` to end (each the very process it was: its start time), then tells task `id` its runs `names`
    /// ended, for it to read their output. Not a task put away meanwhile.
    fn watch_runs(&self, id: String, names: Vec<String>, pids: Vec<Process>) {
        let me = self.me.clone();
        tokio::spawn(async move {
            let there = |(pid, start): &Process| {
                crate::uses::info(*pid).is_some_and(|i| i.start_sec == *start && i.status != crate::session::ZOMBIE)
            };
            while pids.iter().any(there) {
                tokio::time::sleep(RUNS_WATCHED).await;
            }
            let Some(daemon) = me.upgrade() else { return };
            if daemon.session(&id).is_err() || daemon.archiving.lock().unwrap().contains(&id) {
                return;
            }
            let runs = names.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join("; ");
            let words = format!(
                "Your run in the background ({runs}) ended. Zero stopped your agent while it ran (to switch account, model \
                 or permissions), so its own notice of the end is lost: read its output and carry on."
            );
            daemon.tell(&id, crate::model::from_line("zero", &words));
        });
    }

    /// Words to a session, with images (their files), resuming it first if it is offline. Mid-turn, the turn takes
    /// them at its next step.
    pub async fn send(&self, id: &str, message: Message<'_>, choice: ModelChoice<'_>) -> Result<(), String> {
        self.send_as(id, message, choice, false).await
    }

    /// The user's own words: mid-turn, for the turn under way now, as Claude Code's Send now has them (it may stop
    /// the command the turn waits on). Never an agent's, which would stop its own command or its worker's.
    pub async fn send_now(&self, id: &str, message: Message<'_>, choice: ModelChoice<'_>) -> Result<(), String> {
        self.send_as(id, message, choice, true).await
    }

    async fn send_as(&self, id: &str, message: Message<'_>, choice: ModelChoice<'_>, now: bool) -> Result<(), String> {
        let session = self.session(id)?;
        if let Some(conversation) = self.summary(id)
            && conversation.terminal.is_some()
        {
            return Err(format!("{} is open in Terminal; type there, or bring it back to Zero", conversation.provider.title()));
        }
        // Paused by the user: the message waits for their Resume, after what was held for it meanwhile.
        if self.is_paused(id) {
            return self.queue_as(id, message.text, message.images, message.sent).map(|_| ());
        }
        // OpenCode takes one message at a time: one sent mid-turn waits for the turn's end, as Return does while it
        // works, rather than being refused (and lost from the box it was written in).
        if session.is_attached()
            && let Some(now) = self.summary(id)
            && now.provider == Provider::Opencode
            && now.turn.is_some()
        {
            return self.queue_as(id, message.text, message.images, message.sent).map(|_| ());
        }
        // A first turn not yet begun (its folder being kept, its CLI given its MCP servers): the message waits for it,
        // so it goes after the prompt, to the same process. Sent unattached, it would start a second one beside it.
        // Slower than that (a server slow to answer), it's queued, for once the first turn ends.
        let begins = tokio::time::Instant::now() + FIRST_TURN_WAIT;
        while self.first_turns.lock().unwrap().contains_key(id) {
            if tokio::time::Instant::now() >= begins {
                return self.queue_as(id, message.text, message.images, message.sent).map(|_| ());
            }
            tokio::time::sleep(Duration::from_millis(50)).await
        }
        // A parked task's: the user's from here, shown as sent, as its CLI starts again and takes its MCP servers before
        // the message can be written to it (seconds, far longer where a server's host doesn't resolve). Not sent after
        // all, it says it never reached the model. Not a running one's, whose reply may still be coming in above it, nor
        // a new thread's (restart), whose conversation is what came before.
        let sent = message.sent.map_or_else(new_id, String::from);
        let message = Message { sent: Some(&sent), ..message };
        let shown = !session.is_attached() && session.summary().thread.is_some();
        // Its agent said to be getting ready meanwhile: a parked task is offline until then.
        if shown {
            session.shown(&message, &sent);
            session.change(Change::Status { status: Status::Starting, turn: None, error: None });
        }
        let delivered = self.write_to(id, &session, message, choice, now).await;
        if shown && delivered.is_err() {
            session.lost(&sent);
            if !session.is_attached() {
                session.change(Change::Status { status: Status::Offline, turn: None, error: session.summary().error });
            }
        }
        delivered
    }

    async fn write_to(&self, id: &str, session: &Session, message: Message<'_>, choice: ModelChoice<'_>, now: bool) -> Result<(), String> {
        // A local server changed since the task was given it starts again before the message (Codex's process stops
        // between turns, and the message starts it again).
        let busy_codex = session.summary().provider == Provider::Codex && session.summary().turn.is_some();
        if session.is_attached()
            && !busy_codex
            && self.mcp_stale(session)
            && let Err(error) = self.push_mcp(id).await
        {
            eprintln!("zerod: couldn't give {id} its MCP servers again: {error}")
        }
        // The folder as it is before the agent reads the message: what rewinding to it brings back.
        let kept = self.keep_folder(session).await;
        let conversation = session.snapshot();
        if !session.is_attached()
            && conversation.thread.is_none()
            && (conversation.items.is_empty() || conversation.provider == Provider::Opencode)
        {
            self.restart(session, message, choice).await?;
        } else if session.is_attached() {
            // Mid-turn, the user's words are for the turn under way, now: Claude Code would hold them until its next
            // step, behind a long command.
            let steering = now && session.summary().turn.is_some();
            session.send(message, choice).await?;
            if steering && let Err(error) = session.send_now() {
                eprintln!("zerod: {id} wasn't asked to take the user's words now: {error}")
            }
        } else {
            self.resume(id).await?;
            // Claude Code takes its message unanswered: one that dies as it starts (it couldn't read its folder) took it
            // to its grave. Under one id, so the message sent again is the same one in the conversation.
            session.send(message, choice).await?;
            if session.summary().provider == Provider::Claude {
                self.again_if_unread(id, message.text, message.images, message.sent.unwrap_or_default());
            }
        }
        if let Some(commit) = kept {
            attach_snapshot(session, commit)
        }
        self.wrote_past_stop(id);
        Ok(())
    }

    /// The user's message reached a task their Stop held: what others say to it (answers, reports, messages) goes
    /// again, and only their own words queued before the Stop stay held, for their Release or next queued message.
    fn wrote_past_stop(&self, id: &str) {
        if !self.held.lock().unwrap().contains(id) {
            return;
        }
        if let Some(list) = self.pending.lock().unwrap().get_mut(id) {
            list.iter_mut().filter(|q| !q.report).for_each(|q| q.held = true)
        }
        self.hold(id, false);
        self.keep_pending(id);
    }

    /// Everything the user's Stop held goes on: the task's hold, and their own messages it held.
    fn let_go(&self, id: &str) {
        if let Some(list) = self.pending.lock().unwrap().get_mut(id) {
            list.iter_mut().for_each(|q| q.held = false)
        }
        self.hold(id, false);
        self.keep_pending(id);
    }

    /// A message whose freshly started process ended without a word goes to a new one, once; its failure is reported.
    fn again_if_unread(&self, id: &str, text: &str, images: &[String], sent: &str) {
        let (me, id, text, images, sent) = (self.me.clone(), id.to_string(), text.to_string(), images.to_vec(), sent.to_string());
        tokio::spawn(async move {
            let Some(session) = me.upgrade().and_then(|d| d.session(&id).ok()) else { return };
            if session.speaks(Duration::from_secs(60)).await {
                return;
            }
            let Some(daemon) = me.upgrade() else { return };
            let message = Message { text: &text, images: &images, context: None, sent: Some(&sent) };
            let again = match daemon.resume(&id).await {
                Ok(()) => session.send(message, ModelChoice::default()).await,
                Err(error) => Err(error),
            };
            if again.is_err() || !session.speaks(Duration::from_secs(60)).await {
                session.report("Claude Code ended as it started, before it read your message: send it again.");
            }
        });
    }

    /// The task's folder kept as it is now (snapshots.rs), off the async threads: git reads the whole folder.
    async fn keep_folder(&self, session: &Session) -> Option<String> {
        let (cwd, name) = (session.summary().cwd, format!("{}/{}", session.id(), now_ms()));
        tokio::task::spawn_blocking(move || crate::snapshots::take(Path::new(&cwd), &name)).await.ok().flatten()
    }

    /// Back from away, a task on a borrowed login waits a little for a linked Mac to give it before its CLI starts and
    /// reads it (signins.rs `wait_current`).
    async fn wait_current_login(&self, session: &Session) {
        if let Some(id) = session.summary().signin {
            self.signins.wait_current(&id, crate::lease::AWAY_WAIT).await;
        }
    }

    /// A new thread for a conversation that has none: rewound to its first message, or (OpenCode, which can't be
    /// handed a conversation) rewound anywhere, the earlier conversation then going with the message as context.
    pub(super) async fn restart(&self, session: &Session, message: Message<'_>, choice: ModelChoice<'_>) -> Result<(), String> {
        // A task from before Zero kept its sign-in with it, its CLI long gone: on the default, said once.
        self.recover_signin(session, None);
        self.wait_current_login(session).await;
        let mut conversation = session.snapshot();
        let context =
            (conversation.provider == Provider::Opencode && !conversation.items.is_empty()).then(|| crate::handoff::context(&conversation));
        if conversation.provider == Provider::Claude {
            let thread = claude::new_session_id();
            session.change(Change::Thread { thread: thread.clone(), model: None, effort: None });
            conversation.thread = Some(thread);
        }
        let (model, effort) = (
            choice.model.or(conversation.model.as_deref()).map(String::from),
            choice.effort.or(conversation.effort.as_deref()).map(String::from),
        );
        conversation.mcp = self.mcp_for(&conversation).inspect_err(|why| session.report(why))?;
        conversation.plain_answers = self.plain_answers(&conversation);
        session.prepare(&conversation);
        let argv = conversation.provider.command(&conversation, false, model.as_deref(), effort.as_deref());
        let transport = self
            .start_cli(&conversation, &self.home.join("sessions").join(&conversation.id), &argv)
            .map_err(|e| format!("{} didn't start: {e}", conversation.provider.title()))?;
        session
            .start(
                transport,
                Message { context: context.as_deref(), ..message },
                ModelChoice { model: model.as_deref(), effort: effort.as_deref() },
            )
            .await
    }

    /// One at a time per session: a second resume (the app warming it as the user types, their message arriving)
    /// waits for the first and finds its agent running, rather than starting another. Run to its end whoever stops
    /// waiting for it (`zero send` gives up at START_WAIT, a client goes): cut short once its agent was attached, the
    /// task sat attached yet offline, between turns to no one, and no word since reached it (2026-12-30).
    pub async fn resume(&self, id: &str) -> Result<(), String> {
        let (Some(daemon), id) = (self.me.upgrade(), id.to_string()) else { return Err("zerod is stopping".into()) };
        tokio::spawn(async move { daemon.resume_whole(&id).await }).await.unwrap_or_else(|error| Err(error.to_string()))
    }

    async fn resume_whole(&self, id: &str) -> Result<(), String> {
        // Nothing starts once a restart is under way (first_turn): a task handed over looks offline here, and words for
        // it would start a second agent beside the one the next zerod takes over.
        if self.restarting.load(Ordering::SeqCst) {
            return Err("Zero is restarting as a new build: it resumes in a moment".into());
        }
        let lock = self.resuming.lock().unwrap().entry(id.to_string()).or_default().clone();
        let _one = lock.lock().await;
        // Looked up once it's this one's turn: put away meanwhile, its folder is in the archive and it isn't resumed.
        let session = self.session(id)?;
        if session.is_attached() {
            return Ok(());
        }
        self.follow_claude(&session);
        // On a model its CLI said takes no advisor (a task from before it said so): without one from the start.
        if self.takes_no_advisor(session.summary().model.as_deref()) {
            self.drop_advisor(&session, "");
        }
        let mut resumed = self.resume_once(id, &session).await;
        // Its CLI won't start with an advisor for its model (moved to one since): once more without one, whoever
        // dropped it (heard.rs leaves a resume's to it).
        if let Err(error) = &resumed
            && super::heard::refuses_advisor(error)
        {
            self.drop_advisor(&session, error);
            resumed = self.resume_once(id, &session).await
        }
        resumed
    }

    async fn resume_once(&self, id: &str, session: &Session) -> Result<(), String> {
        let resumed = self.resume_thread(id, session).await;
        let forgotten = resumed.is_err() && session.snapshot().error.as_deref().is_some_and(|e| e.starts_with(NOT_FOUND));
        let Some((item, text, images, notices)) = forgotten.then(|| self.never_begun(session)).flatten() else { return resumed };
        // Its first start ended before Claude Code kept anything of it: a fresh start with its first message, not a
        // resume of a conversation Claude Code never had. The message shows once, Zero's notes since still there.
        session.change(Change::Rewound { before: item });
        for notice in notices {
            session.change(Change::Item { item: notice })
        }
        let message = Message { text: &text, images: &images, context: None, sent: None };
        let started = match self.restart(session, message, ModelChoice::default()).await {
            Ok(()) => claude::alive(session).await,
            failed => failed,
        };
        if started.is_err() {
            self.take_offline(session).await
        }
        started
    }

    async fn resume_thread(&self, id: &str, session: &Session) -> Result<(), String> {
        self.recover_signin(session, None);
        self.wait_current_login(session).await;
        let mut conversation = session.snapshot();
        // Its workspace's servers as they are now: one moved since, or a server added, applies from this start. What
        // keeps it from starting (no key, no profile) is said in the task, once however often it's tried.
        conversation.mcp = self.mcp_for(&conversation).inspect_err(|why| session.report(why))?;
        conversation.plain_answers = self.plain_answers(&conversation);
        session.prepare(&conversation);
        let argv = conversation.provider.command(&conversation, true, conversation.model.as_deref(), conversation.effort.as_deref());
        let transport = self
            .start_cli(&conversation, &self.home.join("sessions").join(id), &argv)
            .map_err(|e| format!("{} didn't start: {e}", conversation.provider.title()))?;
        let resumed = session.resume(transport).await;
        // A process that didn't get the thread lets go of it; it would otherwise hold it from whoever does.
        if resumed.is_err() {
            self.take_offline(session).await
        }
        resumed
    }

    /// A Claude task whose first turn never began (Zero has its first message alone, and Claude Code said it has no
    /// such conversation): that message, by its item, and Zero's own notes since (not errors).
    fn never_begun(&self, session: &Session) -> Option<(String, String, Vec<String>, Vec<crate::model::Item>)> {
        let conversation = session.snapshot();
        if conversation.provider != Provider::Claude
            || !conversation.items.iter().all(|i| matches!(i.kind, ItemKind::User { .. } | ItemKind::Notice { .. }))
        {
            return None;
        }
        let at = conversation.items.iter().position(|i| matches!(i.kind, ItemKind::User { .. }))?;
        let mut items = conversation.items.into_iter().skip(at);
        let first = items.next()?;
        let ItemKind::User { text, images, .. } = first.kind else { return None };
        let notices = items.filter(|i| matches!(i.kind, ItemKind::Notice { error: false, .. })).collect();
        Some((first.id, text, images, notices))
    }

    /// Moves a task to another provider between turns. Its conversation stays Zero's; the next message starts the new
    /// provider on it (handoff.rs): Claude Code resumes it as one of its own session files, Codex imports that file.
    pub async fn switch(&self, id: &str, provider: Provider, choice: ModelChoice<'_>) -> Result<(), String> {
        let session = self.session(id)?;
        let conversation = session.snapshot();
        // Mid-turn: kept for the next turn (what it has already, dropped from it), applied as this one ends.
        if busy_turn(&conversation) {
            let mut next = self.next(id).unwrap_or_default();
            next.provider = (provider != conversation.provider).then_some(provider);
            if let Some(model) = choice.model {
                next.model = (Some(model) != conversation.model.as_deref() || next.provider.is_some()).then(|| model.to_string())
            }
            if let Some(effort) = choice.effort {
                next.effort = (Some(effort) != conversation.effort.as_deref() || next.provider.is_some()).then(|| effort.to_string())
            }
            self.keep_next(id, next);
            return Ok(());
        }
        if provider == conversation.provider {
            return session.set_model(choice).await;
        }
        if provider == Provider::Opencode {
            return Err(format!("Zero can't hand a task to {} yet", provider.title()));
        }
        if matches!(conversation.status, Status::Working | Status::Waiting) {
            return Err(format!("{} is working; stop its turn first", conversation.provider.title()));
        }
        if conversation.terminal.is_some() {
            return Err(format!("{} is open in Terminal; bring it back to Zero first", conversation.provider.title()));
        }
        self.take_offline(&session).await;
        session.change(Change::Switched { provider, model: choice.model.map(Into::into), effort: choice.effort.map(Into::into) });
        self.rethread(&session)
    }

    /// Moves a task to another account of its CLI between turns, as a usage limit does (heard.rs switch_account): its
    /// process is stopped, and the next message resumes its thread as that account.
    pub async fn move_to_account(&self, id: &str, signin: &str) -> Result<(), String> {
        let session = self.session(id)?;
        let conversation = session.snapshot();
        let to = self.signins.get(signin).filter(|s| !s.pending).ok_or_else(|| format!("No sign-in {signin}"))?;
        if to.cli != conversation.provider {
            return Err(format!("{} is a {} account: this task runs {}", to.label, to.cli.title(), conversation.provider.title()));
        }
        if conversation.signin.as_deref() == Some(signin) {
            return Ok(());
        }
        if busy_turn(&conversation) {
            return Err(format!("{} is working; stop its turn first", conversation.provider.title()));
        }
        if conversation.terminal.is_some() {
            return Err(format!("{} is open in Terminal; bring it back to Zero first", conversation.provider.title()));
        }
        self.take_offline(&session).await;
        self.carry_thread(&conversation, &to, conversation.permissions)?;
        // A limit it stopped at was the account it leaves: nothing of it goes with the task.
        session.change(Change::Usage { usage: crate::model::Usage::default() });
        session.change(Change::SignedIn { signin: Some(to.id) });
        session.change(Change::Status { status: Status::Offline, turn: None, error: None });
        session.change(Change::Failed { failure: None });
        Ok(())
    }

    /// A Codex task's thread, from the home it leaves (its account's, in its mode) into `to`'s in `permissions`
    /// (signins.rs carry_thread).
    pub(super) fn carry_thread(
        &self, conversation: &crate::model::Conversation, to: &crate::signins::SignIn, permissions: crate::model::Permissions,
    ) -> Result<(), String> {
        let (Provider::Codex, Some(thread)) = (conversation.provider, conversation.thread.as_deref()) else { return Ok(()) };
        let from = conversation.signin.as_deref().and_then(|id| self.signins.get(id));
        let from = from.map(|from| self.signins.codex_home(&from, conversation.permissions)).transpose()?;
        let (to, _) = self.signins.codex_home(to, permissions)?;
        self.signins.carry_thread(from.as_ref().map(|(home, _)| home.as_path()), &to, thread)
    }

    /// Changes what the task's agent may do without asking, between turns: its process is stopped, and the next message
    /// resumes its thread started with the new permissions.
    pub async fn set_permissions(&self, id: &str, permissions: crate::model::Permissions) -> Result<(), String> {
        self.unheld(permissions)?;
        let session = self.session(id)?;
        let conversation = session.snapshot();
        // Mid-turn: kept for the next turn, applied as this one ends (the agent starts again with them then).
        if busy_turn(&conversation) {
            let mut next = self.next(id).unwrap_or_default();
            next.permissions = (permissions != conversation.permissions).then_some(permissions);
            self.keep_next(id, next);
            return Ok(());
        }
        if conversation.permissions == permissions {
            return Ok(());
        }
        if conversation.terminal.is_some() {
            return Err(format!("{} is open in Terminal; bring it back to Zero first", conversation.provider.title()));
        }
        self.take_offline(&session).await;
        // Codex keeps a home per mode: its thread goes to the other's.
        if let Some(signin) = conversation.signin.as_deref().and_then(|id| self.signins.get(id)) {
            self.carry_thread(&conversation, &signin, permissions)?;
        }
        // The standalone's OpenCode keeps its sessions per mode: a new one in the other mode's folder.
        let fresh = conversation.provider == Provider::Opencode && crate::seatbelt::armed();
        session.change(Change::Permitted { permissions, fresh });
        Ok(())
    }

    /// Changes the model Claude Code consults (none: no advisor), between turns as permissions are: the next message
    /// resumes its thread with it.
    pub async fn set_advisor(&self, id: &str, advisor: Option<&str>) -> Result<(), String> {
        let session = self.session(id)?;
        let conversation = session.snapshot();
        if busy_turn(&conversation) {
            let mut next = self.next(id).unwrap_or_default();
            next.advisor = (advisor != conversation.advisor.as_deref()).then(|| advisor.unwrap_or_default().to_string());
            self.keep_next(id, next);
            return Ok(());
        }
        if conversation.advisor.as_deref() == advisor {
            return Ok(());
        }
        if advisor.is_some() && self.takes_no_advisor(conversation.model.as_deref()) {
            return Err(format!("{} has no advisor", conversation.model.as_deref().unwrap_or("Its model")));
        }
        if conversation.terminal.is_some() {
            return Err(format!("{} is open in Terminal; bring it back to Zero first", conversation.provider.title()));
        }
        self.take_offline(&session).await;
        session.change(Change::Advised { advisor: advisor.map(Into::into) });
        Ok(())
    }

    /// Busy with something a stop would cut short: a turn, work running in the background, or messages queued (held:
    /// their release only delivers to a running agent). Started again as its next turn ends instead.
    fn mid_turn(&self, session: &crate::session::Session, conversation: &crate::model::Conversation) -> bool {
        let queued = self.pending.lock().unwrap().get(&conversation.id).is_some_and(|list| !list.is_empty());
        busy_turn(conversation) || has_background(session) || queued
    }

    /// The logins whose folder here lost its refresh token (signins.rs `take_lost`): the tasks on each start their CLI
    /// again between turns, as for a new compact window, so none goes on with a refresh token it read as it started.
    pub async fn restart_lost(&self) {
        for signin in self.signins.take_lost() {
            for session in self.sessions() {
                let conversation = session.summary();
                if !session.is_attached() || conversation.signin.as_deref() != Some(signin.as_str()) || conversation.terminal.is_some() {
                    continue;
                }
                if self.mid_turn(&session, &conversation) {
                    let mut next = self.next(&conversation.id).unwrap_or_default();
                    next.restart = true;
                    self.keep_next(&conversation.id, next);
                } else {
                    eprintln!("zerod: {}'s login lost its refresh token here: its agent starts again", conversation.id);
                    self.take_offline(&session).await;
                }
            }
        }
    }

    /// The compact window changed (Settings › Compact context at): Claude Code and Codex read it only as they start, so
    /// each agent started with another is stopped between turns, its next message resuming it with the new one, as
    /// for permissions. One mid-turn, with work still running in the background, or with messages queued (held: their
    /// release only delivers to a running agent), starts again as its next turn ends. OpenCode is given none (it keeps
    /// its own), so it runs on.
    pub async fn compact_window_changed(&self) {
        let window = crate::adapter::compact_window();
        for session in self.sessions() {
            let conversation = session.summary();
            if !session.is_attached() || conversation.provider == Provider::Opencode || conversation.terminal.is_some() {
                continue;
            }
            let stale = session.compact_window() != window;
            if self.mid_turn(&session, &conversation) {
                let mut next = self.next(&conversation.id).unwrap_or_default();
                if next.restart != stale {
                    next.restart = stale;
                    self.keep_next(&conversation.id, next);
                }
            } else if stale {
                self.take_offline(&session).await;
            }
        }
    }

    /// The provider given a thread made from Zero's record (handoff.rs): Claude Code a session file of its own; Codex,
    /// with no thread, imports the record when it next resumes; OpenCode, with none, starts afresh with it as context.
    pub(super) fn rethread(&self, session: &Session) -> Result<(), String> {
        let conversation = session.snapshot();
        if conversation.provider != Provider::Claude || conversation.items.is_empty() {
            return Ok(());
        }
        let thread = claude::new_session_id();
        let folder = crate::handoff::claude_folder(&self.user_home(), &conversation.cwd);
        std::fs::create_dir_all(&folder)
            .and_then(|_| std::fs::write(folder.join(format!("{thread}.jsonl")), crate::handoff::claude_session(&conversation, &thread)))
            .map_err(|e| format!("Couldn't write the conversation for Claude Code: {e}"))?;
        session.change(Change::Thread { thread, model: None, effort: None });
        Ok(())
    }

    /// Stops the turn. What's queued for the session is held: the user stopped it, so nothing of theirs goes on
    /// until they say (queueing again, or releasing).
    pub async fn interrupt(&self, id: &str) -> Result<(), String> {
        let session = self.session(id)?;
        if !self.queued(id).0.is_empty() {
            self.hold(id, true);
            let _ = self.queues.send(());
        }
        let before = session.snapshot();
        let stopped = session.interrupt().await;
        // Reading busy with no turn behind it: nothing the provider could stop, so the task is set right, not refused.
        if before.turn.is_none() && busy_turn(&before) {
            session.change(Change::Status { status: Status::Idle, turn: None, error: before.error.clone() });
            return Ok(());
        }
        stopped
    }

    pub async fn decide(&self, id: &str, approval: &str, choice: &str) -> Result<(), String> {
        self.session(id)?.decide(approval, choice).await
    }

    pub async fn answer(&self, id: &str, question: &str, answers: &crate::adapter::Answers) -> Result<(), String> {
        self.session(id)?.answer(question, answers).await
    }

    /// Words for a session from anywhere (an event source, a script, the user): given when it is between turns, kept
    /// on disk while it is offline.
    pub fn notify(&self, id: &str, text: &str) -> Result<(), String> {
        self.notify_from(id, "zero", text).map(|_| ())
    }

    /// Zero's words that pass the hold of a blocking ask (following::Heard::Urgent).
    pub fn notify_urgent(&self, id: &str, text: &str) -> Result<(), String> {
        self.notify_as(id, "zero", text, true).map(|_| ())
    }

    /// Words from another task (`zero send` inside one), marked as its, as a worker's report is. An archived task
    /// comes back (with its lead, if it went with one) to hear them. Gives why they wait, if something holds them.
    pub fn notify_from(&self, id: &str, from: &str, text: &str) -> Result<Option<String>, String> {
        self.notify_as(id, from, text, false)
    }

    /// `notify_from`, and a parked task its words resume started before it answers: one that can't start (no account
    /// free to take over at a limit, no sandbox) says why to the task that wrote, as it sends. Its log alone had it,
    /// and the task sat offline for minutes unexplained (2026-12-07). The words wait in its queue either way.
    pub async fn notify_and_start(&self, id: &str, from: &str, text: &str) -> Result<Option<String>, String> {
        if let Some(held) = self.notify_from(id, from, text)? {
            return Ok(Some(held));
        }
        if self.session(id)?.summary().terminal.is_some() || self.is_paused(id) {
            return Ok(None);
        }
        // The resume its words started, or this one after it fails: one at a time, and an agent already there is Ok. One
        // that can't start is an error, so `zero send` says so and exits non-zero: the words were not heard. Asked even
        // with a process attached: that may be the start under way, not yet known to take (CI, 2026-12-23).
        match tokio::time::timeout(START_WAIT, self.resume(id)).await {
            Ok(Err(why)) => Err(format!("{id} can't start: {why}. Your words wait in its queue, for when it can")),
            _ => Ok(None),
        }
    }

    fn notify_as(&self, id: &str, from: &str, text: &str, urgent: bool) -> Result<Option<String>, String> {
        let unarchived = self.session(id).is_err() && self.exists(id);
        if unarchived {
            let root = archived_with(&self.home.join("archive").join(id)).unwrap_or_else(|| id.to_string());
            self.unarchive(&root)?;
        }
        let session = self.session(id)?;
        // Its lead's word brings it back past what it left when put away. The user's Stop holds it still: that's theirs
        // to lift. Tasks write to each other as often as they like: nothing counts their messages (the user, 2026-12-06).
        if unarchived && session.summary().parent.as_deref() == Some(from) {
            self.hold(id, false);
        }
        self.tell_as(id, crate::model::from_line(from, text), urgent);
        Ok(self.holding(&session.summary()).reason(Some(from)))
    }

    /// What holds `conversation`'s messages now, read at once: a queue is then sorted under its lock without asking the
    /// inbox or other sessions.
    pub(super) fn holding(&self, conversation: &Conversation) -> Holding {
        let id = conversation.id.as_str();
        let everyone = self.held_signed_out(conversation).then_some("is signed out: it hears this once its account works again");
        let limit = conversation.usage.as_ref().filter(|u| u.limited).map(|u| match u.resets_at {
            Some(at) => format!("is at its usage limit, which resets at {}: it hears this then", crate::ask::Time(at).iso()),
            None => "is at its usage limit: it hears this once the limit resets".into(),
        });
        Holding {
            paused: self.is_paused(id),
            stopped: self.held.lock().unwrap().contains(id),
            everyone,
            asking: self.blocked_by_ask(id),
            limit,
        }
    }

    /// Whether a hold of the user's own keeps other tasks' words from `id` now: paused, its queue held since they stopped
    /// it, or signed out. Not a blocking ask of its own, which the user is asked to lift already.
    pub fn held_by_user(&self, id: &str) -> bool {
        self.session(id).is_ok_and(|session| {
            let holding = self.holding(&session.summary());
            holding.paused || holding.stopped || holding.everyone.is_some()
        })
    }

    /// Whether `waiter`'s last answer ends `[zero: waiting on <task>]`, by `task`'s id or name.
    pub(super) fn waits_on_task(&self, waiter: &Conversation, task: &str) -> bool {
        let Some(on) = waiter.answer().and_then(crate::board::waits_on) else { return false };
        on == task || self.summary(task).is_some_and(|c| on.eq_ignore_ascii_case(&crate::bridge::label(&c)))
    }

    /// Stops a task's running command (the user's Stop it, or Zero's own per Settings › Stuck commands) and tells its
    /// agent why: mid-turn at once, as the user's steering goes (Codex steers, Claude reads it after the failed call),
    /// else between turns.
    pub fn stop_command(&self, id: &str, item: &str) -> Result<(), String> {
        let session = self.session(id)?;
        let (command, note) = session.stop_command(item)?;
        let note = note.unwrap_or_else(|| {
            format!(
                "The user stopped `{}` from Zero. Try another way, and run long commands in the background.",
                crate::stuck::key(&command)
            )
        });
        self.tell_now(id, &note);
        Ok(())
    }

    /// Zero's word for a session now: mid-turn at once, as the user's steering goes (Codex steers, Claude reads it
    /// after its running call), else between turns.
    pub fn tell_now(&self, id: &str, note: &str) {
        let Ok(session) = self.session(id) else { return };
        let words = crate::model::from_line("zero", note);
        let summary = session.summary();
        if summary.status == Status::Working && summary.provider != Provider::Opencode {
            tokio::spawn(async move {
                let message = Message { text: &words, images: &[], context: None, sent: None };
                if let Err(error) = session.send(message, ModelChoice::default()).await {
                    session.report(&format!("Couldn't tell it why: {error}"))
                }
            });
        } else {
            self.tell(id, words)
        }
    }

    /// Zero's word for a session, between its turns (a parked one resumed for it), shown as Zero's, not the user's.
    pub fn tell_from_zero(&self, id: &str, words: &str) {
        if self.session(id).is_ok() {
            self.tell(id, crate::model::from_line("zero", words))
        }
    }

    /// Keeps `words` for `id` until it can take them; a parked (offline) session is resumed for them, and they go
    /// once it's between turns.
    pub(super) fn tell(&self, id: &str, words: String) {
        self.tell_as(id, words, false)
    }

    /// `tell`, `urgent` words passing a blocking ask's hold (and, from a task, a signed-out one).
    pub(super) fn tell_as(&self, id: &str, words: String, urgent: bool) {
        let queued = new_id();
        self.pending.lock().unwrap().entry(id.into()).or_default().push(Queued {
            id: queued.clone(),
            text: words.clone(),
            images: vec![],
            report: true,
            urgent,
            held: false,
        });
        self.keep_pending(id);
        let Ok(session) = self.session(id) else { return };
        // Paused by the user: kept for their Resume, and shown in the conversation meanwhile, so they see what came. The
        // words whole, from-line too, under the queue entry's id: the app draws them as it draws them delivered, and
        // drops them once the message they went in is there (TimelineBlock.of), so each shows once.
        if self.is_paused(id) {
            let item = crate::model::Item {
                at: Some(crate::now_ms()),
                id: format!("held-{queued}"),
                turn: None,
                kind: ItemKind::Notice { text: words, error: false },
                status: crate::model::ItemStatus::Done,
            };
            session.change(Change::Item { item });
            return;
        }
        // At a limit no other account was free for when it stopped: if one is now, it carries on as that one, these
        // words with it.
        let conversation = session.summary();
        if !self.held_signed_out(&conversation)
            && conversation.attention() == Attention::Limited
            && self.switch_account(&conversation, None)
        {
            return;
        }
        // Else words for one whose turn failed at its usage limit are a try, a task's or Zero's: the limit may be gone
        // (a plan raised), and only a turn finds out. Held for it, the words resumed it and never went (2026-12-07). A
        // limit still there ends the turn again. Here, as words come, not in wake: a turn failing that ends its process
        // wakes it, and would try again for ever. One its CLI gave with a reset waits for it (Holding::limit).
        if conversation.failure.as_ref().is_some_and(|f| f.kind == crate::model::FailureKind::Limit) {
            session.change(Change::Failed { failure: None });
        }
        self.wake(id);
    }

    /// What's queued for `id` goes on if any of it may (holds): given now between turns, or a parked task resumed for
    /// it. Gives whether it was resumed.
    pub(super) fn wake(&self, id: &str) -> bool {
        let Ok(session) = self.session(id) else { return false };
        let conversation = session.summary();
        if session.is_attached() || conversation.terminal.is_some() {
            if between_turns(&conversation) {
                self.deliver(id)
            } else {
                self.steer(id, &conversation)
            }
            return false;
        }
        if !self.words_resume(&conversation) {
            return false;
        }
        let (Some(daemon), id) = (self.me.upgrade(), id.to_string()) else { return false };
        tokio::spawn(async move {
            if let Err(error) = daemon.resume(&id).await {
                eprintln!("zerod: couldn't resume {id} for its words: {error}")
            }
        });
        true
    }

    /// Whether words wait for a parked task that resume it: only others' words do; the user's own, queued for it, wait
    /// for them to resume it.
    pub(super) fn words_resume(&self, conversation: &Conversation) -> bool {
        let holding = self.holding(conversation);
        self.pending.lock().unwrap().get(&conversation.id).is_some_and(|queue| queue.iter().any(|q| q.report && holding.may_go(q)))
    }

    /// Once zerod is up: every parked task with words that may go, which nothing woke for them (a hold that went with
    /// the zerod before, a resume that failed), resumed for them. Gives the tasks resumed.
    /// One it doesn't resume, held, says why in zerod's log: none did, and a task sat with its words for hours unseen.
    pub fn deliver_stranded(&self) -> Vec<String> {
        let queued: Vec<String> = self.pending.lock().unwrap().iter().filter(|(_, l)| !l.is_empty()).map(|(id, _)| id.clone()).collect();
        queued
            .into_iter()
            .filter(|id| {
                let woke = !self.is_paused(id) && self.wake(id);
                if !woke && let Some(why) = self.waiting_why(id) {
                    eprintln!("zerod: {id}'s words wait: it {why}")
                }
                woke
            })
            .collect()
    }

    /// Why the words waiting for `id` don't go now (its first in the queue), when some wait and something holds them.
    pub fn waiting_why(&self, id: &str) -> Option<String> {
        let session = self.session(id).ok()?;
        let conversation = session.summary();
        let first = self.pending.lock().unwrap().get(id)?.first()?.clone();
        if session.is_attached() && conversation.status == Status::Offline {
            return Some("has its agent attached yet offline: its start was cut short, or is under way (Restart agent frees it)".into());
        }
        if first.held {
            return Some("has a message of the user's their Stop held: it goes on their Release".into());
        }
        let from = first.report.then(|| crate::model::from(&first.text).unwrap_or("zero"));
        self.holding(&conversation).reason(from).or_else(|| {
            (!first.report && !session.is_attached()).then(|| "has the user's own words, which wait for them to resume it".into())
        })
    }

    /// A worker mid-turn (its turn is often its whole task): its lead's words go at once, taken at its next step as the
    /// user's are, rather than when the task is over. Claude Code and Codex take words mid-turn; OpenCode one at a time.
    fn steer(&self, id: &str, conversation: &Conversation) {
        let Some(lead) = conversation.parent.as_deref() else { return };
        if conversation.turn.is_none() || conversation.provider == Provider::Opencode || self.is_paused(id) {
            return;
        }
        let Ok(session) = self.session(id) else { return };
        let taken: Vec<Queued> = {
            let mut pending = self.pending.lock().unwrap();
            let Some(list) = pending.get_mut(id) else { return };
            let (theirs, rest): (Vec<Queued>, Vec<Queued>) =
                list.drain(..).partition(|q| q.report && crate::model::from(&q.text) == Some(lead));
            *list = rest;
            theirs
        };
        if taken.is_empty() {
            return;
        }
        self.keep_pending(id);
        let text = taken.iter().map(|q| q.text.as_str()).collect::<Vec<_>>().join("\n\n");
        let (me, id) = (self.me.clone(), id.to_string());
        tokio::spawn(async move {
            let message = Message { text: &text, images: &[], context: None, sent: None };
            if let Err(error) = session.send(message, ModelChoice::default()).await
                && let Some(daemon) = me.upgrade()
            {
                daemon.not_passed(&id, &session, taken, &error)
            }
        });
    }

    /// Words taken from a task's queue that its agent didn't take (its process ended as they were sent): back at the
    /// front of the queue, in the order they had, kept as any waiting words, and said in its conversation with when
    /// they go. Its agent gone, it is started again for them, once: words that fail a second time in a row wait for
    /// whatever wakes the task next, so a CLI that ends at every start isn't started for ever.
    fn not_passed(&self, id: &str, session: &crate::session::Session, taken: Vec<Queued>, error: &str) {
        {
            let mut pending = self.pending.lock().unwrap();
            let list = pending.entry(id.into()).or_default();
            let waiting = std::mem::take(list);
            *list = taken.into_iter().chain(waiting).collect();
        }
        self.keep_pending(id);
        let conversation = session.summary();
        let note = format!("Couldn't pass on: {error}. It goes when {} is back.", conversation.provider.title());
        let again = matches!(conversation.items.last().map(|i| &i.kind), Some(ItemKind::Notice { text, .. }) if *text == note);
        if again {
            return;
        }
        session.report(&note);
        if !session.is_attached() {
            self.wake(id);
        }
    }

    /// The next of what may go (Holding::may_go): a message of the user's on its own (one turn each, never joined to anything),
    /// or the reports before the user's next message together. The rest goes when that turn ends; what's held waits.
    pub(super) fn deliver(&self, id: &str) {
        if self.restarting.load(Ordering::Relaxed) || self.is_paused(id) {
            return;
        }
        let Ok(session) = self.session(id) else { return };
        if !session.is_attached() {
            return;
        }
        if !self.delivering.lock().unwrap().insert(id.into()) {
            return;
        }
        let holding = self.holding(&session.summary());
        let mut reporters: Vec<String> = vec![];
        let mut taken: Vec<Queued> = vec![];
        let (text, images, sent) = {
            let mut pending = self.pending.lock().unwrap();
            let Some((list, first)) = pending.get_mut(id).and_then(|l| l.iter().position(|q| holding.may_go(q)).map(|at| (l, at))) else {
                self.delivering.lock().unwrap().remove(id);
                return;
            };
            if list[first].report {
                let end = list[first..].iter().position(|q| !q.report).map_or(list.len(), |n| first + n);
                let given: Vec<Queued> = list[first..end].iter().filter(|q| holding.may_go(q)).cloned().collect();
                list.retain(|q| !given.iter().any(|g| g.id == q.id));
                reporters =
                    given.iter().filter_map(|q| crate::model::from(&q.text)).filter(|who| *who != "zero").map(String::from).collect();
                let text = given.iter().map(|q| q.text.as_str()).collect::<Vec<_>>().join("\n\n");
                taken = given;
                (text, vec![], None)
            } else {
                // The user's words as they wrote them, kept so in the queue; what's open is told as they go.
                let next = list.remove(first);
                taken = vec![next.clone()];
                (self.noted(id, next.text), next.images, Some(next.id))
            }
        };
        self.keep_pending(id);
        let (me, id) = (self.me.clone(), id.to_string());
        tokio::spawn(async move {
            // The folder as the turn before left it, as a message sent at once has it: what rewinding to the user's
            // message brings back. Reports aren't the user's, and aren't gone back to.
            let kept = match me.upgrade().filter(|_| sent.is_some()) {
                Some(daemon) => daemon.keep_folder(&session).await,
                None => None,
            };
            let message = Message { text: &text, images: &images, context: None, sent: sent.as_deref() };
            let sent = session.send(message, ModelChoice::default()).await;
            // Words that didn't go through go back where they were, and go when its agent is back (not_passed).
            if let (Err(error), Some(daemon)) = (&sent, me.upgrade()) {
                daemon.delivering.lock().unwrap().remove(&id);
                daemon.not_passed(&id, &session, taken, error)
            }
            if let (Ok(()), Some(commit)) = (&sent, kept) {
                attach_snapshot(&session, commit)
            }
            let Some(daemon) = me.upgrade() else { return };
            daemon.delivering.lock().unwrap().remove(&id);
            // Its lead has the report of a worker that ended done: the worker leaves the tree, kept in the archive.
            if sent.is_ok() {
                for worker in reporters {
                    daemon.reported(&worker).await
                }
            }
        });
    }

    /// Its lead has the report of `worker`: if the worker ended done, it leaves the tree, kept in the archive. Not while
    /// its lead's (or anyone's) words wait for it: they've begun its next turn.
    pub async fn reported(&self, worker: &str) {
        let done = self.get(worker).is_some_and(|w| w.attention() == crate::model::Attention::Done) && !self.words_wait(worker);
        if self.leaving.lock().unwrap().remove(worker)
            && done
            && let Err(error) = self.archive(worker).await
        {
            eprintln!("zerod: couldn't put away done worker {worker}: {error}");
        }
    }

    /// Signed out: its account as last heard of, from any task on it (its own failure, where nothing was heard). A turn
    /// of Zero's (an event, a watch, a schedule, a report) would fail the same way, so only the user's words go (signed
    /// in again, say) until a turn works on the account.
    pub(super) fn held_signed_out(&self, conversation: &Conversation) -> bool {
        // A sign-in no longer Zero's (removed, or added again under a new id): its start picks a current account
        // (`start_as`), so nothing holds it for the old one, whose turns can never work again.
        if conversation.signin.as_deref().is_some_and(|id| self.signins.get(id).is_none()) {
            return false;
        }
        self.signed_out.lock().unwrap().get(&account(conversation)).copied().unwrap_or_else(|| signed_out(conversation))
    }

    /// Account `id` of `cli` signed in again (Settings' Sign in again): what was held for its tasks goes, as when a turn
    /// on it works.
    pub fn account_signed_in(&self, cli: crate::model::Provider, id: &str) {
        let key = format!("{cli:?}:{id}");
        if self.signed_out.lock().unwrap().insert(key.clone(), false) == Some(false) {
            return;
        }
        self.account_back(&key);
    }

    /// A turn ended: its account found signed out; or working again (`worked`: the turn ran to an answer of the
    /// agent's, not one the user stopped or whose process ended), when what was held for its tasks goes.
    pub(super) fn sign_in_heard(&self, conversation: &Conversation, worked: bool) {
        let key = account(conversation);
        if signed_out(conversation) {
            self.signed_out.lock().unwrap().insert(key, true);
            return;
        }
        // Its login works: a later refusal on it has its try again (heard.rs `renew_copy`).
        if worked && conversation.failure.is_none() {
            self.renewed.lock().unwrap().remove(&conversation.id);
        }
        if !worked || conversation.failure.is_some() || self.signed_out.lock().unwrap().insert(key.clone(), false) == Some(false) {
            return;
        }
        self.account_back(&key);
    }

    /// Account `key` works again: its tasks' held words go.
    fn account_back(&self, key: &str) {
        // zerod ending or becoming a new build: nothing is woken for it (the next zerod finds what waits).
        if self.restarting.load(Ordering::Relaxed) {
            return;
        }
        // Parked ones too: what waited for them resumes them. One that failed at the sign-in and sits between turns
        // starts again first, as its process may hold the sign-in that failed.
        for other in self.sessions() {
            let summary = other.summary();
            if account(&summary) != key {
                continue;
            }
            let Some(daemon) = self.me.upgrade().filter(|_| signed_out(&summary) && summary.status == Status::Idle && other.is_attached())
            else {
                self.wake(&summary.id);
                continue;
            };
            tokio::spawn(async move {
                daemon.take_offline(&other).await;
                daemon.wake(&summary.id);
            });
        }
    }

    /// Holds a session's queue for the user, or lets it go; kept in its folder, so zerod started again still holds it.
    pub(super) fn hold(&self, id: &str, on: bool) {
        let marker = self.home.join("sessions").join(id).join(HELD);
        if on {
            self.held.lock().unwrap().insert(id.into());
            let _ = std::fs::write(marker, b"");
        } else if self.held.lock().unwrap().remove(id) {
            let _ = std::fs::remove_file(marker);
        }
    }

    pub(super) fn keep_pending(&self, id: &str) {
        let words = self.pending.lock().unwrap().get(id).cloned().unwrap_or_default();
        let file = self.home.join("sessions").join(id).join("pending.json");
        let _ = if words.is_empty() {
            std::fs::remove_file(file)
        } else {
            std::fs::write(file, serde_json::to_vec(&words).unwrap_or_default())
        };
        let _ = self.queues.send(());
    }

    pub fn stop(&self, id: &str) -> Result<(), String> {
        let session = self.session(id)?;
        if session.summary().status == Status::Offline {
            return Err(format!("{id} isn't running"));
        }
        // A first turn not yet begun is stopped as it begins (start.rs start_first_turn), not before: its CLI may be
        // taking its MCP servers, and its prompt goes once it has them, so its conversation exists to resume.
        if let Some(stopped) = self.first_turns.lock().unwrap().get_mut(id) {
            *stopped = true;
            return Ok(());
        }
        session.stop_all();
        Ok(())
    }

    /// The user's Restart agent: its CLI's process stopped (a turn under way with it) and a fresh one started at once
    /// on the same conversation, for an agent that's stuck or to pick up a new MCP server, account or plugin.
    pub async fn restart_agent(&self, id: &str) -> Result<(), String> {
        let session = self.session(id)?;
        if session.summary().terminal.is_some() {
            return Err("It's open in Terminal; restart it there, or bring it back to Zero".into());
        }
        self.take_offline(&session).await;
        self.resume(id).await
    }
}

/// A session's queue as kept in its folder. Before queues, pending.json held plain words: reports.
pub(super) fn kept_pending(dir: &Path) -> Vec<Queued> {
    let Ok(data) = std::fs::read(dir.join("pending.json")) else { return vec![] };
    serde_json::from_slice(&data).unwrap_or_else(|_| {
        serde_json::from_slice::<Vec<String>>(&data)
            .unwrap_or_default()
            .into_iter()
            .map(|text| Queued { id: new_id(), text, images: vec![], report: true, urgent: false, held: false })
            .collect()
    })
}

/// Work of its own still running between turns (Session::background), which stopping its process would end.
pub(super) fn has_background(session: &Session) -> bool {
    session.background().is_some_and(|runs| !runs.is_empty())
}

/// A turn under way: a change of model or permissions waits for it to end.
pub(super) fn busy_turn(conversation: &Conversation) -> bool {
    matches!(conversation.status, Status::Working | Status::Waiting | Status::Starting)
}

impl Daemon {
    /// What's kept for a task's next turn (switch, set_permissions mid-turn); none when nothing is.
    pub fn next(&self, id: &str) -> Option<crate::model::Next> {
        if let Some(kept) = self.nexts.lock().unwrap().get(id) {
            return kept.clone();
        }
        let read: Option<crate::model::Next> =
            std::fs::read(self.home.join("sessions").join(id).join(NEXT)).ok().and_then(|data| serde_json::from_slice(&data).ok());
        // Kept only if nothing was kept meanwhile: a `keep_next` while this read the file has the newer word.
        self.nexts.lock().unwrap().entry(id.into()).or_insert(read).clone()
    }

    fn keep_next(&self, id: &str, next: crate::model::Next) {
        let file = self.home.join("sessions").join(id).join(NEXT);
        let _ =
            if next.is_empty() { std::fs::remove_file(file) } else { std::fs::write(file, serde_json::to_vec(&next).unwrap_or_default()) };
        self.nexts.lock().unwrap().insert(id.into(), (!next.is_empty()).then_some(next));
        let _ = self.queues.send(()); // the board, at once
    }

    /// The turn ended: what was kept for the next one applied (the provider, the model and effort, the permissions, a
    /// restart),
    /// then what's queued goes, on it.
    pub(super) async fn apply_next(&self, id: &str) {
        let Some(next) = self.next(id) else { return };
        self.keep_next(id, crate::model::Next::default());
        let Ok(session) = self.session(id) else { return };
        // Permissions first: the agent starts again with them, so the model is then only kept for that start, not
        // asked of an agent about to stop.
        if let Some(permissions) = next.permissions
            && let Err(error) = self.set_permissions(id, permissions).await
        {
            session.report(&format!("Couldn't change its permissions: {error}"));
        }
        if let Some(advisor) = &next.advisor
            && let Err(error) = self.set_advisor(id, Some(advisor.as_str()).filter(|a| !a.is_empty())).await
        {
            session.report(&format!("Couldn't change its advisor: {error}"));
        }
        // A new compact window: started again for it, once nothing of its own runs in the background.
        // Not one started again since it was kept (Restart agent): that has the window already.
        if next.restart && session.compact_window() != crate::adapter::compact_window() {
            if has_background(&session) {
                self.keep_next(id, crate::model::Next { restart: true, ..Default::default() });
            } else {
                self.take_offline(&session).await;
            }
        }
        let provider = next.provider.unwrap_or(session.summary().provider);
        if next.provider.is_some() || next.model.is_some() || next.effort.is_some() {
            let choice = ModelChoice { model: next.model.as_deref(), effort: next.effort.as_deref() };
            if let Err(error) = self.switch(id, provider, choice).await {
                session.report(&format!("Couldn't change its model: {error}"))
            }
        }
    }
}

/// A task's change kept for its next turn, in its folder.
const NEXT: &str = "next.json";

/// How Claude Code's `--resume` of a conversation it doesn't have ends (`startup_failure_reason`
/// `resume_target_not_found`, 2.1.346): the error of its turn.
const NOT_FOUND: &str = "No conversation found with session ID";

/// What holds a task's messages (Daemon::holding). The user's and its lead's words go, unless the user paused or
/// stopped it, it's signed out or blocked on its own ask.
pub(super) struct Holding {
    paused: bool,
    stopped: bool,
    /// Holds every task's words, and Zero's: only the user's go.
    everyone: Option<&'static str>,
    /// Blocked on its own ask: as `everyone`, but urgent words go (Queued::urgent).
    asking: bool,
    /// At its usage limit, which its CLI said: as `everyone`, until the reset tells it to carry on.
    limit: Option<String>,
}

impl Holding {
    /// Why words from `from` (a task's id, "zero"; none, the user's own) wait rather than go between its turns.
    pub(super) fn reason(&self, from: Option<&str>) -> Option<String> {
        self.why(from, false)
    }

    fn why(&self, from: Option<&str>, urgent: bool) -> Option<String> {
        if self.paused {
            return Some("is paused by the user: it hears this when they resume it".into());
        }
        if self.stopped {
            return Some("has its queue held since the user stopped it: it goes on when they write to it".into());
        }
        from?;
        // A task's urgent words pass a signed-out hold (a worker's account signed out, said to its lead on that same
        // account): the lead wakes as another account, or holds with the signed-out notice the user sees.
        if let Some(why) = self.everyone.filter(|_| !urgent || from == Some("zero")) {
            return Some(why.into());
        }
        if let Some(why) = &self.limit {
            return Some(why.clone());
        }
        if self.asking && !urgent {
            return Some("waits on the user's answer to its blocking ask".into());
        }
        None
    }

    pub(super) fn may_go(&self, queued: &Queued) -> bool {
        !queued.held && self.why(queued.report.then(|| crate::model::from(&queued.text).unwrap_or("zero")), queued.urgent).is_none()
    }
}

/// How often runs that outlived their agent are looked at (watch_runs).
const RUNS_WATCHED: Duration = Duration::from_secs(2);

/// A process by its pid and start time: the very one, never another given its pid since.
type Process = (i32, u64);

/// Between turns with commands still running, the processes that outlive its agent's: each leading a process group of
/// its own under it (a run in the background), with its start time, and the commands' first lines. None otherwise.
fn outliving(session: &Session) -> Option<(Vec<String>, Vec<Process>)> {
    let conversation = session.snapshot();
    if conversation.status != Status::Idle {
        return None;
    }
    let names: Vec<String> = conversation
        .items
        .iter()
        .rev()
        .take(200)
        .filter(|i| i.status == crate::model::ItemStatus::Running)
        .filter_map(|i| match &i.kind {
            ItemKind::Command { command, .. } => command.lines().next().map(String::from),
            _ => None,
        })
        .collect();
    let agent = session.pid()?;
    // A fresh read of the processes: Linux keeps one scan of /proc a while, made before a run started just now.
    let (mut pids, mut stack) = (vec![], crate::uses::children_now(agent));
    while let Some(under) = stack.pop() {
        stack.extend(crate::uses::children(under));
        if let Some(info) = crate::uses::info(under).filter(|i| i.pgid == under as u32 && i.status != crate::session::ZOMBIE) {
            pids.push((under, info.start_sec))
        }
    }
    (!names.is_empty() && !pids.is_empty()).then_some((names, pids))
}

/// How long a task's words wait for the parked task they resume to start, to say why it can't (notify_and_start).
const START_WAIT: Duration = Duration::from_secs(15);

/// How long a message waits for its task's first turn to begin: the folder kept and, for Claude, its MCP servers given.
const FIRST_TURN_WAIT: Duration = Duration::from_secs(20);
