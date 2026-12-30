//! Pausing turns: for zerod's restart (paused between steps, carried on by the new zerod) and by the user.

use super::*;

/// Said in a task taken over whose own variables couldn't be computed again (its sign-in gone, say).
const WITHOUT_ITS_OWN: &str = "Zero restarted as a new build and couldn't give this task its settings again. What Zero starts \
for it runs without its account until its CLI starts again";

/// Said once in a task from before Zero kept its sign-in with it, whose CLI is gone: nothing says which account it ran as.
const ON_THE_DEFAULT: &str = "Zero couldn't tell which account this task ran on: it started before Zero kept that with the \
task, and its CLI has ended. It now runs on its CLI's default account. If that's the wrong one, switch the account.";

impl Daemon {
    /// Before zerod becomes a new build: every session's running process is handed over (Session::hand_off), kept in
    /// handoff.json for the new zerod to take over, so turns, background commands and subagents run on through the
    /// restart. Gives the sessions handed over; what couldn't be is paused (pause_for_restart).
    pub async fn hand_off(&self) -> Vec<String> {
        self.begin_restart();
        let mut handed = vec![];
        for session in self.sessions() {
            if let Some(handoff) = session.hand_off().await {
                handed.push(handoff)
            }
        }
        let _ = std::fs::write(self.home.join(HANDOFF), serde_json::to_vec(&handed).unwrap_or_default());
        // And the lease held here: the agents on its logins run on with their refresh tokens (SignIns::started).
        self.signins.hand_over();
        handed.into_iter().map(|h| h.session).collect()
    }

    /// Before zerod becomes a new build: what can't be handed over is paused first (its command and first turns waited
    /// for, the agents to hand over still read meanwhile), then every agent's process is handed over, last. A fresh
    /// restart hands nothing: the next zerod has another pid. Gives (handed, paused).
    pub async fn ready_for_restart(&self, fresh: bool) -> (Vec<String>, Vec<String>) {
        let mut paused = self.pause_turns(!fresh).await;
        if fresh {
            return (vec![], paused);
        }
        let handed = self.hand_off().await;
        // One that couldn't be handed after all (its pipes not duplicated, say): paused as it would have been.
        for id in self.pause_turns(false).await {
            if !paused.contains(&id) {
                paused.push(id)
            }
        }
        (handed, paused)
    }

    /// Once zerod is up after a restart: the processes the zerod before handed over, each attached to its session as it
    /// was; any other it left running is ended (Session::end_left), so no task is ever resumed beside its earlier agent. Gives the sessions taken over; a process that can't be is stopped, and its task resumed and told to carry
    /// on, as a restart that pauses tells it.
    pub fn take_over(&self) -> Vec<String> {
        // The lease held before the exec first, before any linked Mac's word: its folders keep their refresh tokens.
        self.signins.carry_over();
        let file = self.home.join(HANDOFF);
        let handed: Vec<crate::session::Handoff> =
            std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        let _ = std::fs::remove_file(&file);
        let mut taken = vec![];
        for handoff in handed {
            let (id, pid) = (handoff.session.clone(), handoff.pid);
            let Ok(session) = self.session(&id) else {
                stop_group(pid);
                continue;
            };
            // Handed to another zerod than this one (the app started one mid-restart, and it won the lock): the
            // numbers are no descriptors of ours, or someone else's, and closing them would cut another agent's pipe.
            if handoff.zerod.is_some_and(|zerod| zerod != std::process::id()) {
                stop_group(pid);
                self.tell(&id, CARRY_ON.into());
                continue;
            }
            self.recover_signin(&session, Some(pid));
            // Its own variables (process::SESSION_ENV) computed again with its servers: memory alone had them, and
            // what zerod starts for it (a watch, a server, a run's review) runs with them. Never kept in a file.
            let own = self.get(&id).ok_or_else(|| "it isn't here".to_string()).and_then(|c| self.mcp_for(&c));
            if let Ok(servers) = &own {
                session.set_mcp(servers.clone())
            }
            match session.adopt(handoff) {
                Ok(()) => {
                    // Running, yet offline as its transcript last said: a resume cut short before it was between
                    // turns (2026-12-30). Its agent waits for a message: between turns, so what waits for it goes.
                    if session.summary().status == Status::Offline {
                        eprintln!("zerod: took over {id} attached yet offline (a resume cut short): between turns now");
                        session.change(Change::Status { status: Status::Idle, turn: None, error: None });
                    }
                    if let Err(why) = own {
                        eprintln!("zerod: took over {id} without its own variables: {why}");
                        self.notice(&id, &format!("{WITHOUT_ITS_OWN} ({why})."));
                    }
                    taken.push(id)
                }
                Err(error) => {
                    eprintln!("zerod: couldn't take over {id}'s process: {error}");
                    stop_group(pid);
                    self.tell(&id, CARRY_ON.into());
                }
            }
        }
        // And those no one handed over: left by a zerod that was killed or crashed, ended before anything is resumed.
        for session in self.sessions() {
            if let Some((pid, there)) = session.left() {
                self.recover_signin(&session, there.then_some(pid));
            }
            if session.end_left() {
                eprintln!("zerod: ended the agent an earlier zerod left running for {}", session.id())
            }
        }
        taken
    }

    /// A task from before Zero kept its sign-in with it (session.rs Meta): the account its CLI runs as, read once from
    /// that CLI's environment (`pid`), and kept from then on. With no CLI to read, it stays on its CLI's default, said
    /// once in its conversation.
    pub(super) fn recover_signin(&self, session: &Session, pid: Option<i32>) {
        if session.signin_kept() {
            return;
        }
        let id = session.id().to_string();
        let Some(conversation) = self.get(&id) else { return };
        let mut signin = conversation.signin.clone();
        if signin.is_none() {
            let env: Option<Vec<(String, String)>> = pid.and_then(crate::uses::arguments).map(|(_, env)| {
                env.iter().filter_map(|pair| pair.split_once('=')).map(|(name, value)| (name.into(), value.into())).collect()
            });
            // An empty environment is none read (another user's process, a kernel that refused): not a CLI on the
            // default.
            match env.filter(|env| !env.is_empty()) {
                Some(env) => {
                    signin = self.signins.of_environment(conversation.provider, &env);
                    if signin.is_some() {
                        session.change(Change::SignedIn { signin: signin.clone() })
                    }
                }
                None if self.signins.list().iter().any(|s| s.cli == conversation.provider) => self.notice(&id, ON_THE_DEFAULT),
                None => {}
            }
        }
        session.keep_signin(signin);
    }

    /// zerod is ending, not becoming a new build: every agent's process ends with it, and everything under it (its
    /// group, and its commands in groups of their own). Its input closing is no end: a CLI mid-turn goes on with the
    /// turn, and a build goes on writing, with no zerod to see them. Nothing is reported, resumed or started for it.
    pub fn stop_agents(&self) {
        self.begin_restart();
        // The turns it cuts short, for the next zerod to tell their leads (report_cut_short): whether their ends reach
        // the transcripts before this one is gone is a race.
        let cut: Vec<(String, crate::session::Cut)> = self
            .sessions()
            .iter()
            .filter(|s| s.is_attached())
            .filter_map(|s| Some((s.id(), crate::session::cut(&s.snapshot())?)))
            .collect();
        let _ = std::fs::write(self.home.join(STOPPED), serde_json::to_vec(&cut).unwrap_or_default());
        for session in self.sessions() {
            if session.is_attached() {
                session.stop_all();
                session.forget_kept()
            }
        }
    }

    /// Before zerod becomes a new build: every turn under way is paused between steps (a command running is left to
    /// finish, up to COMMAND_WAIT), its session told to carry on once the new zerod is up. All at once, so one long
    /// command holds up only its own turn. Gives the sessions paused.
    pub async fn pause_for_restart(&self) -> Vec<String> {
        self.pause_turns(false).await
    }

    /// pause_for_restart, leaving out the agents `handed_next` is to hand over (ready_for_restart).
    async fn pause_turns(&self, handed_next: bool) -> Vec<String> {
        self.begin_restart();
        // A task just started is paused as one working, once its first turn has begun.
        self.first_turns_begun(None, COMMAND_WAIT).await;
        let mut pausing = tokio::task::JoinSet::new();
        for session in self.sessions() {
            let conversation = session.summary();
            // Only a turn with a process behind it: an offline session's last status may still say it was working. Or
            // one between turns with a run still going in the background (to wake it when done): the restart ends its
            // process and the run with it.
            let under_way =
                matches!(conversation.status, Status::Working | Status::Waiting | Status::Starting) || session.running_command();
            if !session.is_attached() || !under_way || (handed_next && session.can_hand_off()) {
                continue;
            }
            // Told after, as what the restart cut short: a turn, a question to the user, or a run in the background.
            let words = match conversation.status {
                Status::Waiting => CARRY_ON_WAITING,
                Status::Working | Status::Starting => CARRY_ON,
                _ => CARRY_ON_BACKGROUND,
            };
            let me = self.me.clone();
            pausing.spawn(async move {
                let deadline = tokio::time::Instant::now() + COMMAND_WAIT;
                // What it's waiting for, for the app to show while it waits.
                let (recent, _) = session.recent(50);
                let running = recent.items.iter().rev().find_map(|i| match (&i.kind, i.status) {
                    (ItemKind::Command { command, .. }, crate::model::ItemStatus::Running) => Some(command.clone()),
                    _ => None,
                });
                if let (Some(command), Some(daemon)) = (running, me.upgrade()) {
                    daemon.held_up.lock().unwrap().insert(conversation.id.clone(), command);
                }
                // A session closed or gone offline meanwhile has no command to wait for, whatever its last item says.
                while session.is_attached()
                    && (session.running_command() || session.summary().status == Status::Starting)
                    && tokio::time::Instant::now() < deadline
                {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                session.pause_for_update();
                if session.is_attached() {
                    let _ = tokio::time::timeout(Duration::from_secs(5), session.interrupt()).await;
                }
                // The agent's own note of the stop says it's paused for the update; a moment for it, else Zero's.
                let noted = || {
                    session.recent(5).0.items.iter().any(|i| matches!(&i.kind, ItemKind::Notice { text, .. } if text == PAUSED_FOR_UPDATE))
                };
                for _ in 0..10 {
                    if noted() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await
                }
                if !noted() {
                    note_pause(&session, PAUSED_FOR_UPDATE)
                }
                if let Some(daemon) = me.upgrade() {
                    daemon.held_up.lock().unwrap().remove(&conversation.id);
                    daemon.updating.lock().unwrap().insert(conversation.id.clone());
                    let _ = daemon.queues.send(());
                }
                (conversation.id, words)
            });
        }
        let mut paused = vec![];
        let mut told = vec![];
        while let Some(done) = pausing.join_next().await {
            if let Ok((id, words)) = done {
                paused.push(id.clone());
                told.push((id, words))
            }
        }
        for (id, words) in &told {
            // Once, however many restarts paused it before it carried on.
            let mut pending = self.pending.lock().unwrap();
            let list = pending.entry(id.clone()).or_default();
            if list.iter().any(|q| CARRIES.contains(&q.text.as_str())) {
                continue;
            }
            list.push(Queued { id: new_id(), text: (*words).into(), images: vec![], report: true, urgent: false, held: false });
            drop(pending);
            self.keep_pending(id);
        }
        // Which turns to carry on: these, and only these. Words left for a parked task are deliver_stranded's.
        let _ = std::fs::write(self.home.join("paused.json"), serde_json::to_vec(&paused).unwrap_or_default());
        paused
    }

    /// Once zerod is up after a restart: the turns it paused resume, and are told to carry on as soon as they're between
    /// turns. Nothing else is resumed. Gives the sessions resumed.
    pub fn carry_on(&self) -> Vec<String> {
        let file = self.home.join("paused.json");
        let paused: Vec<String> = std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        let _ = std::fs::remove_file(&file);
        let mut resumed = vec![];
        for id in paused {
            let Ok(session) = self.session(&id) else { continue };
            if session.is_attached() || session.summary().terminal.is_some() || self.is_paused(&id) {
                continue;
            }
            // The turn was paused for the update and carried on, not stopped: said in the conversation, in place of the
            // pause's "Interrupted" when that was noted, on a line of its own when it wasn't (the old zerod may have
            // gone before the interrupt's result was recorded).
            note_pause(&session, CARRIED);
            let Some(daemon) = self.me.upgrade() else { break };
            resumed.push(id.clone());
            tokio::spawn(async move {
                if let Err(error) = daemon.resume(&id).await {
                    eprintln!("zerod: couldn't resume {id} to carry on: {error}")
                }
            });
        }
        resumed
    }

    /// Once zerod is up after one that went down mid-turn (OOM, killed, crashed, stopped, the machine restarted: nothing
    /// paused or handed over): each task whose turn went with it, or the run it waited on between turns, is carried on
    /// as a restart's pause would have it, told it was cut off mid-step (2026-12-24: an OOM took five workers, and
    /// nothing brought them back). Once: one cut short again within CARRY_AGAIN of being carried on stays offline,
    /// saying why, as its own work may be what brings Zero down. Each worker's lead, here or on another machine, hears
    /// at once what became of it (2026-12-07). Not one taken over, told to carry on (a restart's pause, a handover that
    /// failed), paused by the user or finished. Gives the workers reported.
    pub fn report_cut_short(&self) -> Vec<String> {
        let file = self.home.join(STOPPED);
        let stopped: Vec<(String, crate::session::Cut)> =
            std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        let _ = std::fs::remove_file(&file);
        // When each task was last carried on after a zerod went down, kept only while it counts.
        let now = crate::now_ms();
        let mut carried: HashMap<String, i64> =
            std::fs::read(self.home.join(CARRIED_AFTER_DOWN)).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        carried.retain(|_, at| now - *at < CARRY_AGAIN.as_millis() as i64);
        let mut reported = vec![];
        for session in self.sessions() {
            let id = session.id();
            // Both read, so neither is left for a later start.
            let found = session.take_cut();
            let Some(cut) = found.or_else(|| stopped.iter().find(|(s, _)| *s == id).map(|(_, cut)| cut.clone())) else { continue };
            if session.is_attached() {
                continue;
            }
            let task = session.snapshot();
            if self.is_paused(&id) || task.terminal.is_some() {
                continue;
            }
            let again = carried.contains_key(&id);
            let carrying = self.carrying_on(&id);
            // Words a restart's pause left carry it on (carry_on, deliver_stranded); but not after this carried it on
            // once already, words given or not.
            if carrying && !again {
                continue;
            }
            if again {
                if let Some(list) = self.pending.lock().unwrap().get_mut(&id) {
                    list.retain(|q| !CARRIES.contains(&q.text.as_str()))
                }
                self.keep_pending(&id);
                note_pause(&session, WENT_DOWN_AGAIN);
            } else {
                carried.insert(id.clone(), now);
                let words = if cut.turn { CARRY_ON_AFTER_DOWN } else { CARRY_ON_BACKGROUND };
                self.pending.lock().unwrap().entry(id.clone()).or_default().push(Queued {
                    id: new_id(),
                    text: words.into(),
                    images: vec![],
                    report: true,
                    urgent: false,
                    held: false,
                });
                self.keep_pending(&id);
                note_pause(&session, WENT_DOWN_CARRIED);
                if let Some(daemon) = self.me.upgrade() {
                    let id = id.clone();
                    // Told it's carried on, its lead hears if that fails: else it waits on a report that never comes.
                    tokio::spawn(async move {
                        let Err(error) = daemon.resume(&id).await else { return };
                        eprintln!("zerod: couldn't resume {id} to carry on after zerod went down: {error}");
                        let Ok(session) = daemon.session(&id) else { return };
                        note_pause(&session, &format!("{WENT_DOWN_NOT_CARRIED}: {error}"));
                        let task = session.snapshot();
                        let said = super::heard::not_carried_on(&task, &error);
                        if let Some(lead) = task.parent.as_ref() {
                            daemon.tell(lead, crate::model::from_line(&id, &said));
                        } else if task.reports_to.is_some() {
                            daemon.report_elsewhere(&task, &said);
                        }
                    });
                }
            }
            let said = if cut.turn {
                super::heard::cut_short(&task, &cut.runs, !again)
            } else {
                super::heard::run_cut_short(&task, &cut.runs, !again)
            };
            if let Some(lead) = task.parent.as_ref() {
                self.tell(lead, crate::model::from_line(&id, &said));
            } else if task.reports_to.is_some() {
                self.report_elsewhere(&task, &said);
            } else {
                continue;
            }
            reported.push(id)
        }
        let _ = std::fs::write(self.home.join(CARRIED_AFTER_DOWN), serde_json::to_vec(&carried).unwrap_or_default());
        reported
    }

    /// Whether a restart is under way, and the turns it's waiting on: each one's task and the command it lets finish
    /// (at most COMMAND_WAIT), for the app to say what Zero is waiting for.
    pub fn restart_status(&self) -> serde_json::Value {
        let waiting: Vec<serde_json::Value> = self
            .held_up
            .lock()
            .unwrap()
            .iter()
            .map(|(id, command)| {
                let task = self
                    .session(id)
                    .map(|s| {
                        let c = s.summary();
                        c.label.or(c.title).unwrap_or_default()
                    })
                    .unwrap_or_default();
                serde_json::json!({"session": id, "task": task, "command": command})
            })
            .collect();
        serde_json::json!({"restarting": self.restarting.load(Ordering::Relaxed), "waiting": waiting, "most": COMMAND_WAIT.as_secs()})
    }

    /// A restart's pause left words to carry it on, not given yet: its turn isn't over.
    pub fn carrying_on(&self, id: &str) -> bool {
        self.pending.lock().unwrap().get(id).is_some_and(|l| l.iter().any(|q| CARRIES.contains(&q.text.as_str())))
    }

    /// Paused by a restart, until the new zerod carries it on: Zero's own, so the board doesn't call it paused.
    pub fn is_paused_for_update(&self, id: &str) -> bool {
        self.updating.lock().unwrap().contains(id)
    }

    pub fn is_paused(&self, id: &str) -> bool {
        self.paused.lock().unwrap().contains(id)
    }

    /// How many events (follows, reports, watches, other tasks' words) wait for a paused task's Resume: the user's
    /// own words and Zero's carry-on for the pause left out.
    pub fn held_while_paused(&self, id: &str) -> usize {
        if !self.is_paused(id) {
            return 0;
        }
        let resumed = crate::model::from_line("zero", RESUMED);
        self.pending.lock().unwrap().get(id).map_or(0, |list| list.iter().filter(|q| q.report && q.text != resumed).count())
    }

    /// Puts `ids` and their workers (every lead's, `ids` empty) on hold: each working one is asked to wrap up, given
    /// `wait` to end its turn, then stopped (a running command left to finish first, as for a restart); then parked.
    /// Words for them wait until they're resumed. Gives the sessions paused.
    pub async fn pause(&self, ids: &[String], wait: Duration) -> Vec<String> {
        let targets =
            if ids.is_empty() { self.list().into_iter().filter(|c| c.parent.is_none()).map(|c| c.id).collect() } else { ids.to_vec() };
        let targets = self.with_workers(targets);
        self.team_elsewhere("pause", &targets);
        // Marked first: the turns ending now are the pause, not word for a lead or a reason to deliver.
        self.paused.lock().unwrap().extend(targets.iter().cloned());
        self.keep_paused();
        // A task just started is wrapped up and parked as one working, once its first turn has begun.
        self.first_turns_begun(Some(&targets), wait).await;
        let mut pausing = tokio::task::JoinSet::new();
        for id in &targets {
            let Ok(session) = self.session(id) else { continue };
            let Some(daemon) = self.me.upgrade() else { break };
            let id = id.clone();
            pausing.spawn(async move {
                if session.is_attached() && busy(session.summary().attention()) {
                    // Told to carry on when resumed, since its turn is cut short.
                    daemon.pending.lock().unwrap().entry(id.clone()).or_default().push(Queued {
                        id: new_id(),
                        text: crate::model::from_line("zero", RESUMED),
                        images: vec![],
                        report: true,
                        urgent: false,
                        held: false,
                    });
                    daemon.keep_pending(&id);
                    // Steered where the provider allows it; where it doesn't (OpenCode), the wait runs out and it's stopped.
                    let _ = session.send(Message::text(&crate::model::from_line("zero", WRAP_UP)), ModelChoice::default()).await;
                    let deadline = tokio::time::Instant::now() + wait;
                    while session.is_attached() && busy(session.summary().attention()) && tokio::time::Instant::now() < deadline {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                    let deadline = tokio::time::Instant::now() + COMMAND_WAIT;
                    while session.is_attached() && session.running_command() && tokio::time::Instant::now() < deadline {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                    if session.is_attached() && busy(session.summary().attention()) {
                        let _ = tokio::time::timeout(Duration::from_secs(5), session.interrupt()).await;
                    }
                }
                daemon.take_offline(&session).await;
            });
        }
        while pausing.join_next().await.is_some() {}
        let _ = self.queues.send(()); // the board shows it paused, though nothing of the session's changed
        targets
    }

    pub fn is_saved(&self, id: &str) -> bool {
        self.saved.lock().unwrap().contains(id)
    }

    /// Saves a task for later, whole: off the board and on hold (paused, with its workers), not archived. Marked at
    /// once; its turns wrap up behind, as a pause's do.
    pub fn save_for_later(&self, id: &str) -> Result<(), String> {
        self.session(id)?;
        self.saved.lock().unwrap().insert(id.into());
        self.keep_saved();
        self.paused.lock().unwrap().extend(self.with_workers(vec![id.into()]));
        self.keep_paused();
        let _ = self.queues.send(());
        if let Some(daemon) = self.me.upgrade() {
            let id = id.to_string();
            tokio::spawn(async move { daemon.pause(&[id], Duration::from_secs(5 * 60)).await });
        }
        Ok(())
    }

    /// A task saved for later back on the board, off hold.
    pub async fn bring_back(&self, id: &str) -> Vec<String> {
        self.saved.lock().unwrap().remove(id);
        self.keep_saved();
        self.unpause(&[id.to_string()]).await
    }

    fn keep_saved(&self) {
        let saved: Vec<String> = self.saved.lock().unwrap().iter().cloned().collect();
        let _ = std::fs::write(self.home.join(SAVED), serde_json::to_vec(&saved).unwrap_or_default());
    }

    /// Takes `ids` (every paused session, `ids` empty) off hold. Those with words waiting are resumed for them; the
    /// rest stay parked until they're written to, as any finished task. Gives the sessions taken off hold.
    pub async fn unpause(&self, ids: &[String]) -> Vec<String> {
        self.unpause_saying(ids).await.0
    }

    /// `unpause`, and why each resumed for its words that couldn't start, as "<id> can't start: <why>".
    pub async fn unpause_saying(&self, ids: &[String]) -> (Vec<String>, Vec<String>) {
        let (named, asked) = (!ids.is_empty(), ids);
        let ids: Vec<String> = if named { self.with_workers(ids.to_vec()) } else { self.paused.lock().unwrap().iter().cloned().collect() };
        // Named, a task the user stopped goes on too, as their Release (a lead lifting its worker's Stop: the user,
        // 2026-12-30), and only the tasks named, never their workers' Stops with them; with none named, only what was
        // paused.
        let stopped: Vec<String> = if named { asked.iter().filter(|id| self.queued(id).1).cloned().collect() } else { vec![] };
        let mut resumed: Vec<String> = {
            let mut paused = self.paused.lock().unwrap();
            ids.into_iter().filter(|id| paused.remove(id)).collect()
        };
        for id in stopped {
            if self.release(&id).is_ok() && !resumed.contains(&id) {
                resumed.push(id);
            }
        }
        // Named, neither paused nor stopped, with words that may go that nothing woke it for: resumed for them (below);
        // one with its agent there is given them.
        for id in asked {
            let Some(conversation) = self.summary(id).filter(|_| !resumed.contains(id)) else { continue };
            if self.session(id).is_ok_and(|s| s.is_attached()) || conversation.terminal.is_some() {
                self.wake(id);
            } else if self.words_resume(&conversation) {
                resumed.push(id.clone());
            }
        }
        self.keep_paused();
        self.team_elsewhere("unpause", &resumed);
        // What was held for them goes first, in one wake, then the user's own words (deliver joins the reports at the
        // queue's head).
        for id in &resumed {
            if let Some(list) = self.pending.lock().unwrap().get_mut(id) {
                list.sort_by_key(|q| !q.report)
            }
            self.keep_pending(id);
        }
        let waiting = self.pending.lock().unwrap().clone();
        let mut failed = vec![];
        for id in &resumed {
            // One still attached (a released Stop's) has its words from `release` already.
            let attached = self.session(id).is_ok_and(|s| s.is_attached());
            if attached || !waiting.get(id).is_some_and(|words| !words.is_empty()) {
                continue;
            }
            if let Err(error) = self.resume(id).await {
                eprintln!("zerod: couldn't resume {id} after its pause: {error}");
                failed.push(format!("{id} can't start: {error}"));
            }
        }
        let _ = self.queues.send(());
        (resumed, failed)
    }

    /// `ids` and their workers, theirs too, through every level.
    fn with_workers(&self, mut ids: Vec<String>) -> Vec<String> {
        let all = self.list();
        let mut i = 0;
        while i < ids.len() {
            let id = ids[i].clone();
            let more: Vec<String> =
                all.iter().filter(|c| c.parent.as_deref() == Some(&id) && !ids.contains(&c.id)).map(|c| c.id.clone()).collect();
            ids.extend(more);
            i += 1;
        }
        ids.retain(|id| self.session(id).is_ok());
        ids
    }

    fn keep_paused(&self) {
        let paused: Vec<String> = self.paused.lock().unwrap().iter().cloned().collect();
        let _ = std::fs::write(self.home.join(PAUSED), serde_json::to_vec(&paused).unwrap_or_default());
    }
}

/// The turns a zerod that ended (not a restart) stopped under way.
const STOPPED: &str = "stopped.json";
/// When each task was last carried on after a zerod went down under it (Daemon::report_cut_short).
const CARRIED_AFTER_DOWN: &str = "carried-after-down.json";
/// Down again this soon under a task it carried on, zerod leaves the task offline.
// ponytail: a fixed window; count the downs per task if a slow loop (a build that takes longer to run out) shows up.
const CARRY_AGAIN: Duration = Duration::from_secs(30 * 60);

/// A turn paused for an update says so: in place of the pause's "Interrupted" (or the line saying it's paused, once
/// it's carried on), else on a line of its own (the old zerod may have gone before the interrupt was recorded).
fn note_pause(session: &Session, words: &str) {
    let conversation = session.snapshot();
    let item = match conversation.items.last().cloned() {
        Some(mut last) if matches!(&last.kind, ItemKind::Notice { text, error: false } if text == "Interrupted" || text == PAUSED_FOR_UPDATE) =>
        {
            last.kind = ItemKind::Notice { text: words.into(), error: false };
            last
        }
        _ => crate::model::Item {
            at: None,
            id: format!("paused-{}", conversation.seq + 1),
            turn: None,
            kind: ItemKind::Notice { text: words.into(), error: false },
            status: crate::model::ItemStatus::Done,
        },
    };
    session.change(Change::Item { item });
}

/// A handed-over process nothing takes over: stopped, with what it started, so it doesn't run on unseen.
fn stop_group(pid: i32) {
    crate::session::end_tree(pid);
}
