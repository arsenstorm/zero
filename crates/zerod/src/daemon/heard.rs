//! What the daemon does as it hears a session change: a worker's end reported to its lead, a turn's ending
//! checked, a read carried on, an account switched or a reset waited for at a usage limit.

use super::*;

/// A time to come as the user's clock shows it: its hour and minute within the day, else its day too. std has no
/// time zones: `date` has, asked as macOS's takes a time (`-r <seconds>`) and then as GNU's does (`-d @<seconds>`).
/// Where neither answers, the time in UTC. The one place a notice's time is written: a test of one asks this.
pub fn clock(at: i64) -> String {
    let format = if (at - now()).abs() < 20 * 3600 { "+%H:%M" } else { "+%-d %b %H:%M" };
    let asked = |date: &str, args: [&str; 2]| {
        let shown = std::process::Command::new(date).args(args).arg(format).output().ok().filter(|out| out.status.success())?;
        Some(String::from_utf8_lossy(&shown.stdout).trim().to_string()).filter(|s| !s.is_empty())
    };
    let (seconds, since) = (at.to_string(), format!("@{at}"));
    asked("/bin/date", ["-r", &seconds]).or_else(|| asked("date", ["-d", &since])).unwrap_or_else(|| crate::ask::Time(at).iso())
}

/// What a task's conversation says when it is carried on as another account, a notice that is no error: which
/// account it is on now (its plan, when one is known), and why it left the one before.
fn switched(old: Option<&crate::signins::SignIn>, next: &crate::signins::SignIn, why: &str) -> String {
    let plan = next.plan.as_deref().filter(|plan| !plan.is_empty()).map(|plan| format!(" ({plan})")).unwrap_or_default();
    format!("Switched to {}{plan}: {} {why}.", next.label, old.map_or("its account", |old| old.label.as_str()))
}

/// Its CLI's words when it won't start with an advisor for the task's model (Claude Code's).
pub(super) fn refuses_advisor(error: &str) -> bool {
    error.contains("does not support the advisor tool")
}

/// That notice, as the change that puts it in `conversation`.
fn notice(conversation: &Conversation, text: String) -> Change {
    let item = crate::model::Item {
        at: None,
        id: format!("account-{}", conversation.seq),
        turn: None,
        kind: ItemKind::Notice { text, error: false },
        status: crate::model::ItemStatus::Done,
    };
    Change::Item { item }
}

impl Daemon {
    /// Each provider's limits as its CLI last reported them, from the session that heard last.
    pub fn usage(&self) -> Vec<(Provider, crate::model::Usage)> {
        let mut latest: Vec<(Provider, crate::model::Usage)> = vec![];
        for conversation in self.sessions().iter().map(|s| s.summary()) {
            let Some(usage) = conversation.usage else { continue };
            latest.retain(|(p, _)| *p != conversation.provider);
            latest.push((conversation.provider, usage));
        }
        latest
    }

    /// A session stopped by a usage limit is told to go on once the limit has reset.
    /// At its account's usage limit: carried on as another of its CLI's accounts, the one the policy picks
    /// (signins.rs choose), its agent started again on the same conversation. False when there's none to go to.
    /// With what it answered before the limit (its lead has that): a turn it ended there isn't carried on, and one it
    /// went on from is told not to say it again.
    pub(super) fn switch_account(&self, conversation: &Conversation, answered: Option<&str>) -> bool {
        if self.switching.lock().unwrap().contains(&conversation.id) {
            return true;
        }
        let reported = conversation.usage.as_ref().is_some_and(|u| u.limited);
        // Or said only in its CLI's error, without figures for the account's windows (a worker's process ending on it).
        let said = conversation.failure.as_ref().is_some_and(|f| f.kind == crate::model::FailureKind::Limit);
        if !reported && !said {
            return false;
        }
        if !reported && let Some(signin) = conversation.signin.as_deref() {
            self.signins.limit_said(signin, now(), conversation.model.as_deref());
        }
        let model = conversation.model.as_deref();
        // Carried on only to an account the user would have used so (signins.rs at_limit); a task on no account of
        // Zero's (its CLI's own) has none it leaves.
        let leaving = conversation.signin.as_deref();
        let next = match leaving {
            Some(leaving) => self.signins.switch_to(conversation.provider, now(), leaving, model),
            None => self.signins.choose_for(conversation.provider, now(), None, model).filter(|next| self.signins.at_limit(next)),
        };
        let Some(next) = next else { return false };
        self.switching.lock().unwrap().insert(conversation.id.clone());
        let carry_on = match answered {
            Some(answer) if crate::board::ending(answer).is_some_and(|e| e != "working") => None,
            Some(_) => Some(
                "Your account reached its usage limit, so Zero carries this task on as another account. Your lead already has what you wrote before the limit: don't repeat it; carry on with what you were doing.",
            ),
            None => Some(
                "Your account reached its usage limit, so Zero carries this task on as another account: carry on with what you were doing.",
            ),
        };
        // Said in the task's own conversation: when the old account's limit resets, by the user's clock, if known.
        let old = leaving.and_then(|id| self.signins.get(id));
        let resets = (conversation.usage.as_ref().and_then(|u| u.resets_at))
            .or_else(|| old.as_ref().and_then(|old| self.signins.usage(&old.id)).and_then(|u| u.resets_at))
            .filter(|at| *at > now());
        // A limit on its model alone is said as that model's, with that window's reset.
        let on_model = model.zip(old.as_ref()).and_then(|(model, old)| Some((model, self.signins.model_limit(&old.id, now(), model)?)));
        let why = match on_model {
            Some((model, at)) => format!("reached its {model} limit, resets {}", clock(at)),
            None => format!("reached its usage limit{}", resets.map(|at| format!(", resets {}", clock(at))).unwrap_or_default()),
        };
        let switched = switched(old.as_ref(), &next, &why);
        let (me, id) = (self.me.clone(), conversation.id.clone());
        tokio::spawn(async move {
            let Some(daemon) = me.upgrade() else { return };
            if let Ok(session) = daemon.session(&id) {
                // Its last rejection still belongs to the old account while its output drains.
                daemon.take_offline(&session).await;
                if session.is_attached() {
                    daemon.switching.lock().unwrap().remove(&id);
                    return;
                }
                // A thread that can't be copied: its start says why, as it looks again (start.rs, carry_thread).
                let snapshot = session.snapshot();
                let _ = daemon.carry_thread(&snapshot, &next, snapshot.permissions);
                session.change(notice(&snapshot, switched));
                session.change(Change::Usage { usage: crate::model::Usage::default() });
                session.change(Change::SignedIn { signin: Some(next.id) });
                session.change(Change::Status { status: Status::Offline, turn: None, error: None });
                session.change(Change::Failed { failure: None });
            }
            if let Some(words) = carry_on {
                daemon.tell(&id, crate::model::from_line("zero", words));
            }
        });
        true
    }

    /// Refused its model by its account's provider (no access), or its account signed out (its CLI couldn't renew the
    /// sign-in): that's kept of the account, and the task carries on as another, as at a limit. False when there's none.
    fn switch_for_failure(&self, conversation: &Conversation) -> bool {
        if self.switching.lock().unwrap().contains(&conversation.id) {
            return true;
        }
        let (Some(failure), Some(signin)) = (conversation.failure.as_ref(), conversation.signin.as_deref()) else { return false };
        // Refused again on the login a linked Mac just gave: signed out after all.
        let again = self.renewed.lock().unwrap().remove(&conversation.id).is_some_and(|given| given == signin);
        if failure.kind == crate::model::FailureKind::SignIn && self.signins.borrowed(signin) && !again {
            self.renew_copy(conversation, signin);
            return true;
        }
        self.switch_away(conversation)
    }

    /// A task on a borrowed login (a copy of one held on another Mac, Claude's or Codex's), refused as signed out: its
    /// CLI ran on an older token than its holder's (it ran out, or the holder renewed it since). The linked Macs are
    /// asked for it (signins.rs `want_fresh`); once one gives it (`gifts`), or this machine holds it, the task carries
    /// on as the same account, once (`renewed`), its agent told why. None within a minute (the holder away, or signed
    /// out itself): as any account signed out (`switch_away`).
    fn renew_copy(&self, conversation: &Conversation, signin: &str) {
        let signin = signin.to_string();
        self.switching.lock().unwrap().insert(conversation.id.clone());
        let asked = self.signins.gifts(&signin);
        self.signins.want_fresh();
        // A login under a lease: the witness is asked to give it to this machine, whose CLI then refreshes it.
        self.signins.want_take(&signin);
        let (me, conversation) = (self.me.clone(), conversation.clone());
        tokio::spawn(async move {
            // ponytail: looked at each second for a minute; a notice from take_shared if a quicker carry-on matters.
            let mut renewed = false;
            for _ in 0..60 {
                let Some(daemon) = me.upgrade() else { return };
                if daemon.signins.gifts(&signin) > asked || daemon.signins.holds(&signin) {
                    renewed = true;
                    break;
                }
                drop(daemon);
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
            let Some(daemon) = me.upgrade() else { return };
            let id = conversation.id.clone();
            daemon.switching.lock().unwrap().remove(&id);
            // The task as it is now: one that moved on meanwhile (to another account, or a turn since that worked) is
            // left alone. A second refusal there (the user sent it again) has a wait of its own.
            let now = daemon.session(&id).ok().map(|s| s.summary());
            let Some(conversation) = now.filter(|c| c.signin.as_deref() == Some(signin.as_str()) && signed_out(c)) else { return };
            if !renewed {
                if !daemon.switch_away(&conversation) {
                    daemon.couldnt_sign_in(&id);
                }
                return;
            }
            daemon.switching.lock().unwrap().insert(id.clone());
            daemon.renewed.lock().unwrap().insert(id.clone(), signin);
            if let Ok(session) = daemon.session(&id) {
                daemon.take_offline(&session).await;
                if session.is_attached() {
                    daemon.switching.lock().unwrap().remove(&id);
                    return;
                }
                session.change(Change::Status { status: Status::Offline, turn: None, error: None });
                session.change(Change::Failed { failure: None });
            }
            // Signed in again: Zero's words for its tasks go again (`held_signed_out`); the others' at its next turn.
            daemon.signed_out.lock().unwrap().insert(account(&conversation), false);
            let why = "Your account's sign-in was renewed on the machine that holds it: carry on with what you were doing.";
            daemon.tell(&id, crate::model::from_line("zero", why));
        });
    }

    /// Whether Claude Code said `model` takes no advisor.
    pub(super) fn takes_no_advisor(&self, model: Option<&str>) -> bool {
        model.is_some_and(|model| self.no_advisor.lock().unwrap().contains(model))
    }

    /// Claude's models as its CLI lists them, each one it said takes no advisor marked so (`advisor: false`).
    pub fn with_advisor(&self, mut models: serde_json::Value) -> serde_json::Value {
        for model in models.as_array_mut().into_iter().flatten() {
            if self.takes_no_advisor(model["value"].as_str().or(model["id"].as_str())) {
                model["advisor"] = false.into();
            }
        }
        models
    }

    /// A task's advisor dropped, said once in its conversation, and the failure it caused cleared; its model, as the task
    /// names it and as the CLI's `error` does, kept as one that takes none. False when it had none (dropped already).
    pub(super) fn drop_advisor(&self, session: &crate::session::Session, error: &str) -> bool {
        let conversation = session.summary();
        // ponytail: kept for good; forgotten by hand (no-advisor.json) if a later Claude Code gives the model one.
        let named = [conversation.model.as_deref(), error.split('"').nth(1)];
        let mut kept = self.no_advisor.lock().unwrap();
        if named.iter().flatten().filter(|model| kept.insert(model.to_string())).count() > 0 {
            let _ = std::fs::write(self.home.join(NO_ADVISOR), serde_json::to_vec(&*kept).unwrap_or_default());
        }
        drop(kept);
        if conversation.advisor.is_none() {
            return false;
        }
        session.change(Change::Advised { advisor: None });
        let model = conversation.model.as_deref().unwrap_or("Its model");
        session.change(notice(&session.summary(), format!("{model} has no advisor: Zero runs this task without one.")));
        session.change(Change::Failed { failure: None });
        true
    }

    /// Its CLI refused to start with an advisor for its model (Claude Code: "does not support the advisor tool"): started
    /// again without one, and without the words that tell its agent it has one, said once on the task. Its CLI's words
    /// decide, not a list of models. False when that isn't why it failed.
    fn without_advisor(&self, conversation: &Conversation) -> bool {
        let Some(error) = conversation.failure.as_ref().map(|f| f.message.as_str()).filter(|m| refuses_advisor(m)) else { return false };
        let Ok(session) = self.session(&conversation.id) else { return false };
        // A resume under way owns it: it starts once more without one itself (send.rs resume).
        let resuming = self.resuming.lock().unwrap().get(&conversation.id).is_some_and(|one| one.try_lock().is_err());
        if resuming {
            return true;
        }
        if !self.drop_advisor(&session, error) {
            return false;
        }
        // Its first start, then: started again, its first message with it (resume starts a never-begun task fresh).
        let (me, id) = (self.me.clone(), conversation.id.clone());
        tokio::spawn(async move {
            let Some(daemon) = me.upgrade() else { return };
            match daemon.resume(&id).await {
                Ok(()) => {
                    daemon.wake(&id);
                }
                // Its CLI's own words, said as it ended, stay its failure: the start's error only repeats them.
                Err(error) => daemon.session(&id).into_iter().filter(|s| s.summary().failure.is_none()).for_each(|s| s.report(&error)),
            }
        });
        true
    }

    /// The task carried on as another account: this one signed out, or refused its model. False when there's none.
    /// A task whose sign-in failed, no new token come and no other account to carry on as: its row says to sign in
    /// again (no longer that it carries on), and its lead hears it failed, as its turn's end held back while it waited.
    fn couldnt_sign_in(&self, id: &str) {
        let Ok(session) = self.session(id) else { return };
        let conversation = session.summary();
        if conversation.attention() != Attention::Failed {
            return;
        }
        self.say_again(&session, &conversation, None, false);
        let said = report(&conversation, Attention::Failed);
        // Once per sign-out, past a signed-out hold of the lead's own (`told_signed_out`).
        if !self.told_signed_out.lock().unwrap().insert(id.to_string()) {
            return;
        }
        if let Some(lead) = conversation.parent.as_ref() {
            self.tell_as(lead, crate::model::from_line(id, &said), true);
        } else if conversation.reports_to.is_some()
            && let Some(report) = self.reports_elsewhere.get()
        {
            report(&conversation, &said, false)
        }
    }

    fn switch_away(&self, conversation: &Conversation) -> bool {
        if self.switching.lock().unwrap().contains(&conversation.id) {
            return true;
        }
        let (Some(failure), Some(signin)) = (conversation.failure.as_ref(), conversation.signin.as_deref()) else { return false };
        let model = conversation.model.as_deref();
        let (why, said) = if failure.kind == crate::model::FailureKind::SignIn {
            self.signins.signed_out(signin);
            let why = "Your account is signed out, so Zero carries this task on as another account: carry on with what you were doing.";
            (why.to_string(), "is signed out".to_string())
        } else if let Some(model) = model.filter(|_| crate::signins::refuses_model(&failure.message)) {
            self.signins.refuse(signin, model);
            let why = format!(
                "Your account can't use {model}, so Zero carries this task on as another account that can: carry on with what you were doing."
            );
            (why, format!("can't use {model}"))
        } else {
            return false;
        };
        let Some(next) = self.signins.switch_to(conversation.provider, now(), signin, model) else { return false };
        let switched = switched(self.signins.get(signin).as_ref(), &next, &said);
        self.switching.lock().unwrap().insert(conversation.id.clone());
        let (me, id) = (self.me.clone(), conversation.id.clone());
        tokio::spawn(async move {
            let Some(daemon) = me.upgrade() else { return };
            if let Ok(session) = daemon.session(&id) {
                daemon.take_offline(&session).await;
                if session.is_attached() {
                    daemon.switching.lock().unwrap().remove(&id);
                    return;
                }
                let snapshot = session.snapshot();
                let _ = daemon.carry_thread(&snapshot, &next, snapshot.permissions);
                session.change(notice(&snapshot, switched));
                session.change(Change::Usage { usage: crate::model::Usage::default() });
                session.change(Change::SignedIn { signin: Some(next.id) });
                session.change(Change::Status { status: Status::Offline, turn: None, error: None });
                session.change(Change::Failed { failure: None });
            }
            daemon.told_signed_out.lock().unwrap().remove(&id);
            daemon.tell(&id, crate::model::from_line("zero", &why));
        });
        true
    }

    /// A turn its CLI ended on a server or network error, past its own retries: carried on, three turns in a row at
    /// most (then it's the user's to see). A turn that ends otherwise starts the count again. Some(n): carried on the
    /// nth time; Some(0): not again.
    fn carry_on_after_error(&self, conversation: &Conversation) -> Option<u32> {
        if self.restarting.load(Ordering::Relaxed) {
            return None;
        }
        let mut carried = self.carried_on.lock().unwrap();
        if conversation.failure.as_ref().is_none_or(|f| f.kind != crate::model::FailureKind::Network) {
            carried.remove(&conversation.id);
            return None;
        }
        let times = carried.entry(conversation.id.clone()).or_insert(0);
        if *times >= CARRIES_AFTER_ERROR {
            return Some(0);
        }
        *times += 1;
        let times = *times;
        drop(carried);
        self.tell(&conversation.id, crate::model::from_line("zero", CARRY_ON_AFTER_ERROR));
        Some(times)
    }

    /// A failed turn says what Zero does next, where the user sent it and on its row: tries again (how often), carries
    /// on as another account, or leaves it to them, with their step.
    fn say_again(&self, session: &crate::session::Session, conversation: &Conversation, carried: Option<u32>, switched: bool) {
        use crate::model::FailureKind;
        let Some(failure) = conversation.failure.as_ref().filter(|f| f.kind != FailureKind::Limit) else { return };
        let again = match (carried, switched, failure.kind) {
            (Some(0), ..) => {
                format!("Zero tried again {CARRIES_AFTER_ERROR} times. Send a message to try again.")
            }
            (Some(n), ..) => format!("Zero tries again now ({n} of {CARRIES_AFTER_ERROR})."),
            (_, true, _) => "Zero carries it on as another account now.".into(),
            (_, _, FailureKind::SignIn) => {
                "Sign in to its account again in Zero's Settings, then send a message. Zero holds its events until then.".into()
            }
            _ => "Zero doesn't try again by itself. Send a message to try again.".into(),
        };
        if failure.again.as_deref() != Some(again.as_str()) {
            session.change(Change::Failed { failure: Some(crate::model::Failure { again: Some(again), ..failure.clone() }) });
        }
    }

    /// Tasks stopped at a limit while no other account was free: carried on as one that's free now (a read of the
    /// accounts' usage found it). One still without a free account waits for its reset.
    pub fn carry_on_limited(&self) {
        for conversation in self.sessions().iter().map(|s| s.summary()).filter(|c| c.attention() == Attention::Limited) {
            self.switch_account(&conversation, None);
        }
    }

    /// The models a task at its model's limit on every account could carry on as now: those other tasks of its CLI run
    /// on, of another family, with an account free for them.
    // ponytail: the models tasks run on, not the CLI's whole list (an async read of it); read it if one's missed.
    pub fn models_instead(&self, conversation: &Conversation) -> Vec<String> {
        let own = conversation.model.as_deref().map(crate::model::family);
        let mut models: Vec<String> = vec![];
        for other in self.sessions().iter().map(|s| s.summary()).filter(|c| c.provider == conversation.provider) {
            let Some(model) = other.model.filter(|m| Some(crate::model::family(m)) != own) else { continue };
            if models.iter().any(|m| crate::model::family(m) == crate::model::family(&model)) {
                continue;
            }
            if self.signins.choose_for(conversation.provider, now(), None, Some(&model)).is_some() {
                models.push(model)
            }
        }
        models
    }

    /// A task at its model's limit carried on as `model` (the user chose it), as an account free for it, its history
    /// kept: started again on it and told to go on.
    pub async fn carry_on_as(&self, id: &str, model: &str) -> Result<(), String> {
        let session = self.session(id)?;
        let conversation = session.summary();
        let next = self
            .signins
            .choose_for(conversation.provider, now(), None, Some(model))
            .ok_or_else(|| format!("No account has {} free", crate::model::pretty(model)))?;
        self.take_offline(&session).await;
        self.carry_thread(&session.snapshot(), &next, conversation.permissions)?;
        let thread = conversation.thread.clone().unwrap_or_default();
        session.change(Change::Thread { thread, model: Some(model.into()), effort: None });
        session.change(Change::Usage { usage: crate::model::Usage::default() });
        session.change(Change::SignedIn { signin: Some(next.id) });
        session.change(Change::Status { status: Status::Offline, turn: None, error: None });
        session.change(Change::Failed { failure: None });
        let words = format!(
            "Your model's usage limit was reached on every account, so the user had Zero carry this task on as {}: carry on \
             with what you were doing.",
            crate::model::pretty(model)
        );
        self.tell(id, crate::model::from_line("zero", &words));
        Ok(())
    }

    fn after_reset(&self, conversation: &Conversation) {
        let Some(usage) = conversation.usage.clone().filter(|u| u.limited) else { return };
        let Some(at) = usage.resets_at else { return };
        if self.resets.lock().unwrap().insert(conversation.id.clone(), at) == Some(at) {
            return;
        }
        let (me, id, signin) = (self.me.clone(), conversation.id.clone(), conversation.signin.clone());
        let wait = Duration::from_secs((at - now()).max(0) as u64 + 60);
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let Some(daemon) = me.upgrade() else { return };
            let Ok(session) = daemon.session(&id) else { return };
            // Carried on as another account meanwhile: this reset isn't its.
            let now = session.summary();
            if now.signin != signin || now.attention() != Attention::Limited {
                return;
            }
            // The provider says nothing when a limit resets; the clock does.
            session.change(Change::Usage { usage: crate::model::Usage { limited: false, resets_at: None, ..usage } });
            daemon.tell(&id, crate::model::from_line("zero", "The usage limit has reset: carry on with what you were doing."));
        });
    }

    /// How `id` stood when zerod last heard from it: what its next change is weighed against (a turn under way that
    /// ends is reported, and so on). For checks to wait on, as zerod hears a busy machine's changes in its own time.
    pub fn heard_as(&self, id: &str) -> Option<Attention> {
        self.attention.lock().unwrap().get(id).copied()
    }

    /// Something changed in `id`: a worker that has come to an end (or just got stuck) tells its lead, and a session
    /// between turns gets the word waiting for it. The session is read as it is now, which may be several events on
    /// from the one heard, so a worker can seem to go straight from waiting on the user to done: anything still under
    /// way counts as before, anything ended as now.
    pub(super) fn heard(&self, id: &str) {
        let Ok(session) = self.session(id) else { return };
        // Every piece of a streaming turn is heard here: its conversation without its items, unless its turn ended.
        let mut conversation = session.summary();
        let now = session.attention();
        let before = self.attention.lock().unwrap().insert(id.into(), now);
        let under_way = |a: Attention| matches!(a, Attention::Starting | Attention::Working | Attention::NeedsYou | Attention::Stuck);
        // Or between turns on a question in its reply (needs the user, with nothing of the provider's open).
        let asking = now == Attention::NeedsYou
            && conversation.status == Status::Idle
            && conversation.questions.is_empty()
            && conversation.approvals.is_empty();
        // Kept as between turns, not as needing the user under way: every later event of a worker sitting on its ask
        // (a pending change, a restart's resume) would otherwise end its turn again, and report it again.
        if asking {
            self.attention.lock().unwrap().insert(id.into(), Attention::Idle);
        }
        let ended = asking
            || matches!(
                now,
                Attention::Done
                    | Attention::Answered
                    | Attention::Blocked
                    | Attention::Failed
                    | Attention::Limited
                    | Attention::Offline
                    | Attention::Idle
            );
        let came_to_an_end = before.is_some_and(under_way) && ended;
        let spawner = came_to_an_end.then(|| self.spawners.lock().unwrap().remove(id)).flatten();
        self.stop_if_stuck(&conversation);
        let got_stuck = now == Attention::Stuck && before != Some(Attention::Stuck);
        if came_to_an_end || got_stuck {
            conversation = session.snapshot()
        }
        // Before its lead hears of it: a lead on the same account holds the report rather than failing on it.
        if came_to_an_end {
            self.sign_in_heard(&conversation, false)
        }
        let mut carried = None;
        if came_to_an_end {
            self.unplant(&conversation);
            self.carry_read(&conversation);
            self.check_ending(&conversation);
            self.check_waiting(&conversation);
            self.check_issue_row(&conversation);
            carried = self.carry_on_after_error(&conversation);
            if let Some(ended) = self.ended.get() {
                ended(&conversation)
            }
        }
        // A turn finished counts for the account it ran as (its own, else its CLI's default, else its CLI's own sign-in):
        // that account's activity.
        // Once per answer, by its item: the session's state passing through an end more than once a turn (it counted
        // six times the turns there were) is still the one turn.
        let answer = conversation
            .items
            .iter()
            .rev()
            .find(|i| matches!(i.kind, crate::model::ItemKind::Agent { final_answer: true, .. }))
            .map(|i| i.id.clone());
        if came_to_an_end
            && conversation.failure.is_none()
            && let Some(answer) = answer
            && self.counted.lock().unwrap().insert(id.to_string(), answer.clone()) != Some(answer)
        {
            let account = conversation
                .signin
                .clone()
                .or_else(|| self.signins.default_for(conversation.provider).map(|s| s.id))
                .unwrap_or_else(|| crate::signins::name(conversation.provider));
            self.signins.record_turn(&account, crate::now());
            // And its account works: what was held for its tasks as signed out goes, and a sign-out later is news again.
            self.sign_in_heard(&conversation, true);
            self.told_signed_out.lock().unwrap().remove(id);
        }
        // While zerod restarts, a turn ending is the pause for it: the new zerod carries it on, so its lead hears nothing.
        let restarting = self.restarting.load(Ordering::Relaxed);
        // Nor while it's paused by the user: its turn ending is the pause.
        // Nor while it's being archived (its lead closed it): its end is the closing. Nor when it stopped without an
        // answer while workers of its own still work: it's waiting on them, and reports once it hears from them.
        let archiving = self.archiving.lock().unwrap().contains(id);
        let unanswered = !matches!(
            now,
            Attention::Done | Attention::Failed | Attention::Stuck | Attention::Limited | Attention::Blocked | Attention::Offline
        );
        // Asked only once its turn has come to an end: it reads every session.
        let waiting_on_workers = || {
            unanswered
                && self.workers(id).iter().any(|w| {
                    matches!(w.attention(), Attention::Starting | Attention::Working | Attention::NeedsYou)
                        || self.background(&w.id).is_some()
                })
        };
        // Nor the turn it was just sent back from (no Zero ending): its lead hears the turn as it ends properly, once.
        let sent_back = self.sent_back.lock().unwrap().contains(id);
        // What its CLI says of its account's usage is the account's, for choosing accounts by: a limit it hit, its
        // model's alone (a provider may limit one model and not the others).
        if let (Some(signin), Some(usage)) = (&conversation.signin, &conversation.usage) {
            self.signins.record_usage(signin, &crate::model::Usage::heard_on(usage, conversation.model.as_deref()))
        }
        // Carried on as another account (at a limit, refused its model): it hasn't stopped, so its lead hears
        // nothing, nor of its process stopped for the switch. Only with no account left is the limit news.
        // Unless it had answered before the limit: that answer is its turn's end, for its lead as any.
        let answered = (now == Attention::Limited)
            .then(|| {
                this_turn(&conversation).iter().rev().find_map(|i| match &i.kind {
                    ItemKind::Agent { text, final_answer: true } => Some(text.as_str()),
                    _ => None,
                })
            })
            .flatten();
        let advisor_dropped = now == Attention::Failed && before != Some(Attention::Failed) && self.without_advisor(&conversation);
        let switched = advisor_dropped
            || match now {
                Attention::Limited => {
                    self.switch_account(&conversation, answered) || {
                        self.after_reset(&conversation);
                        if let Some(offer) = self.offer.get() {
                            offer(&conversation)
                        }
                        false
                    }
                }
                Attention::Failed if before != Some(Attention::Failed) => self.switch_for_failure(&conversation),
                Attention::Offline => self.switching.lock().unwrap().remove(id),
                _ => false,
            };
        if came_to_an_end && !advisor_dropped {
            self.say_again(&session, &conversation, carried, switched);
        }
        let reported_answer = switched && answered.is_some();
        let now = if reported_answer { Attention::Done } else { now };
        // A turn that only says it waits (on CI, on a verifier) is no news for its lead while something will wake it; a
        // blocked one is, one waiting on the lead itself, and one nothing will wake (the work would stall unseen).
        let quiet_wait = now == Attention::Blocked
            && conversation.answer().is_some_and(|a| {
                !crate::board::says_blocked(a)
                    && crate::board::without_ending(a).trim().is_empty()
                    && conversation
                        .parent
                        .as_ref()
                        .or(conversation.reports_to.as_ref())
                        .is_none_or(|lead| crate::board::waits_on(a) != Some(lead))
            })
            && self.can_wake(&conversation);
        // Not for a turn the user paused, one being put away (archive wakes them), or one carried on as another account.
        if came_to_an_end && !restarting && !sent_back && !archiving && !self.is_paused(id) && (!switched || reported_answer) {
            self.wake_waiting_on(&conversation, now);
        }
        // Its process ended (done, or crashed) with words that came mid-turn still queued: they resume it, as words for a
        // parked task do; otherwise they waited for zerod's next start. Not when stopped for an account switch (that
        // starts it again itself).
        if now == Attention::Offline && before != Some(Attention::Offline) && !restarting && !archiving && !switched && !self.is_paused(id)
        {
            self.wake(id);
        }
        // A lead on another linked machine (`zero spawn --on`): its report goes over the link.
        let elsewhere = conversation.parent.is_none() && conversation.reports_to.is_some();
        if let Some(lead) = conversation.parent.as_ref().or(conversation.reports_to.as_ref())
            && !quiet_wait
            && (!switched || reported_answer)
            && (came_to_an_end || got_stuck)
            && !restarting
            && !self.is_paused(id)
            && !archiving
            && !waiting_on_workers()
            && !sent_back
        {
            // Its turn ended (finished or not) with a run of its own still going in the background, which its CLI
            // wakes it for: waiting on that, not stopped. Its next turn's end is the news.
            let background = self.background(id).filter(|_| matches!(now, Attention::Idle | Attention::Done));
            // Done is done-done: once the lead has this report, the worker leaves its tree (deliver).
            // Only said so: a report without an ending is a turn finished, which may not be the work.
            let said_done = conversation.answer().is_some_and(|answer| crate::board::ending(answer) == Some("done"));
            if now == Attention::Done && said_done && background.is_none() {
                self.leaving.lock().unwrap().insert(conversation.id.clone());
            } else {
                self.leaving.lock().unwrap().remove(&conversation.id);
            }
            // Kept through a turn that ends without an answer (a failure, a limit): the one that answers takes it.
            let kept = matches!(now, Attention::Done | Attention::NeedsYou | Attention::Blocked)
                .then(|| self.kept_reports.lock().unwrap().remove(id))
                .flatten();
            let said = match (background, kept) {
                (Some(runs), _) => waiting_on_background(&conversation, &runs),
                (None, Some(kept)) => report(&with_kept_report(&conversation, &kept), now),
                (None, None) => report(&conversation, now),
            };
            // Its pull requests are the lead's to act on too (a merge): followed by it, said so before the report.
            for topic in self.following.get().filter(|_| !elsewhere).map(|f| f.pass(id, lead)).unwrap_or_default() {
                self.say_following(lead, &topic)
            }
            // Nothing changed since its last report (still on the same ask; woken by its background commands, a
            // restart's resume): no news for its lead.
            // Unless the turn failed (at a limit still there, say) on its lead's own words: it tried, and hears it didn't
            // go, the same news or not.
            // Its account signed out: its lead hears it once per sign-out, whatever each retry says, past a signed-out
            // hold of its own (on the same account, say: seen 2027-01-02, eight workers' reports held for six hours).
            let sign_out = now == Attention::Failed && signed_out(&conversation);
            let first_sign_out = sign_out && self.told_signed_out.lock().unwrap().insert(id.to_string());
            let tried = matches!(now, Attention::Limited | Attention::Failed)
                && this_turn(&conversation)
                    .first()
                    .is_some_and(|i| matches!(&i.kind, ItemKind::User { text, .. } if text.contains(&crate::model::from_line(lead, ""))));
            if sign_out && !first_sign_out {
                // Said already for this sign-out.
            } else if elsewhere {
                // ponytail: the last report in memory; a restart may give the same one once more.
                let same = self.reported_elsewhere.lock().unwrap().get(id).is_some_and(|last| same_report(last, &said));
                if let Some(report) = self.reports_elsewhere.get().filter(|_| first_sign_out || tried || !same) {
                    self.reported_elsewhere.lock().unwrap().insert(id.to_string(), said.trim().to_string());
                    report(&conversation, &said, false)
                }
            } else if first_sign_out {
                self.tell_as(lead, crate::model::from_line(&conversation.id, &said), true);
            } else if tried || !self.last_report(lead, id).is_some_and(|last| same_report(&last, &said)) {
                self.tell(lead, crate::model::from_line(&conversation.id, &said));
            }
        }
        // A task of its own an agent started, failed before its first turn ended: that agent hears why, as a lead would.
        // Started again (without its advisor, as another account): its spawner waits on that start's end.
        match spawner {
            Some(spawner) if switched => drop(self.spawners.lock().unwrap().insert(id.to_string(), spawner)),
            Some(spawner) if now == Attention::Failed && !restarting => {
                let said = report(&conversation, now).replacen("Worker ", "Task ", 1);
                self.tell(&spawner, crate::model::from_line(id, &said));
            }
            _ => {}
        }
        // Read again: the copy above can be from before a stop and a start under way since, whose process may yet die
        // of an option it refuses, taking the words given it (a busy machine, 2026-12-24).
        if between_turns(&session.summary()) {
            // A change kept for this moment first (a model, permissions picked mid-turn), then what's queued, on it.
            match (self.next(id).is_some() && !self.restarting.load(Ordering::Relaxed), self.me.upgrade()) {
                (true, Some(daemon)) => {
                    let id = id.to_string();
                    tokio::spawn(async move {
                        daemon.apply_next(&id).await;
                        // Stopped to start again with new permissions: started again for what's queued.
                        let waiting = daemon.pending.lock().unwrap().get(&id).is_some_and(|words| !words.is_empty());
                        let attached = daemon.session(&id).is_ok_and(|s| s.is_attached());
                        if waiting && !attached {
                            if let Err(error) = daemon.resume(&id).await {
                                eprintln!("zerod: couldn't resume {id} after its change: {error}")
                            }
                        } else {
                            daemon.deliver(&id)
                        }
                    });
                }
                _ => self.deliver(id),
            }
        }
    }

    /// The user saw a task's reply: its latest answer unless one is named, now unless a time is given (a client
    /// passing on what it recorded before zerod kept this).
    /// A command that looks stuck, stopped when the user's settings say so: not one they said never to stop. Once: a
    /// command stopped can't be stopped again.
    fn stop_if_stuck(&self, conversation: &Conversation) {
        let Some(item) = conversation.stuck.as_deref() else { return };
        if crate::stuck::settings().when != crate::stuck::When::Stop {
            return;
        }
        let Ok(session) = self.session(&conversation.id) else { return };
        let Some(crate::model::ItemKind::Command { command, .. }) = session.snapshot().item(item).map(|i| i.kind.clone()) else { return };
        if crate::stuck::settings().may_stop(&command) {
            let _ = self.stop_command(&conversation.id, item);
        }
    }

    pub fn mark_seen(&self, id: &str, answer: Option<&str>, at: Option<i64>) -> Result<(), String> {
        self.session(id)?;
        let Some(answer) = answer.map(String::from).or_else(|| self.latest_answer(id)) else { return Ok(()) };
        let mut seen = self.seen.lock().unwrap();
        if seen.get(id).is_some_and(|(kept, _)| *kept == answer) && at.is_none() {
            return Ok(());
        }
        seen.insert(id.to_string(), (answer, at.unwrap_or_else(now)));
        let _ = std::fs::write(self.home.join(SEEN), serde_json::to_vec(&*seen).unwrap_or_default());
        // Its row greys now, on every client: the board is worked out again at once, as for a queue the user changed.
        let _ = self.queues.send(());
        Ok(())
    }

    /// A task's turn has ended: if it doesn't say where it left the task (Zero's ending), or ends on a question it
    /// never asked the user, it's sent back once to end properly. A worker reports to its lead and needs none.
    /// Every task's turns end on Zero's ending from now on (zerod, as it starts).
    pub fn require_endings(&self) {
        self.endings.store(true, Ordering::Relaxed)
    }

    fn check_ending(&self, conversation: &Conversation) {
        if !self.endings.load(Ordering::Relaxed) {
            return;
        }
        // A worker too: its row says where it left its work, and its lead hears how it ended.
        let worker = conversation.is_worker();
        // Its ending after being sent back: taken as it is.
        if self.sent_back.lock().unwrap().remove(&conversation.id) {
            return;
        }
        let turn = this_turn(conversation);
        // Stopped (its "Interrupted", or a restart pausing it): what it said so far isn't how it ended.
        if self.restarting.load(Ordering::Relaxed) || turn.last().is_some_and(|i| matches!(i.kind, ItemKind::Notice { .. })) {
            return;
        }
        // Started by the user's own words: they're in the conversation, and a question in the reply is how one goes.
        // The rule is for turns they aren't in (an event, a worker's report, a wake-up), where words reach no one.
        // A worker's first words are its brief, from its lead: no conversation with the user.
        if !worker && turn_origin(conversation).is_some_and(users_own) {
            return;
        }
        let Some(answer) = turn.iter().rev().find_map(|i| match &i.kind {
            ItemKind::Agent { text, final_answer: true } => Some(text.as_str()),
            _ => None,
        }) else {
            return;
        };
        let ending = crate::board::ending(answer);
        // A worker's question in prose is its lead's to take up: any ending will do.
        let ended = ending.is_some() && (worker || ending == Some("asked") || !crate::board::asks_in_prose(answer));
        // Its ending checked against what Zero knows: the ask it waits on open and its own (or a worker's), a done
        // confirmed (an agent took the user's silence on "Is this task done?" for a yes). A worker's done is its lead's.
        let owners =
            || std::iter::once(conversation.id.clone()).chain(self.workers(&conversation.id).into_iter().map(|w| w.id)).collect::<Vec<_>>();
        let words = if !ended {
            if worker { END_A_WORKERS_TURN } else { END_YOUR_TURN }.to_string()
        } else if worker {
            return;
        } else if let Some(id) = crate::board::asked(answer)
            && self.open_ask.get().is_some_and(|open| !open(id, &owners()))
        {
            asked_not_open(id)
        } else if ending == Some("done") && self.done_confirmed.get().is_some_and(|done| !done(conversation)) {
            DONE_UNCONFIRMED.to_string()
        } else {
            return;
        };
        self.sent_back.lock().unwrap().insert(conversation.id.clone());
        // Its report, which the turn that ends it ("the answer above has it") would otherwise stand in for.
        if worker {
            self.kept_reports.lock().unwrap().insert(conversation.id.clone(), answer.to_string());
        }
        self.pending.lock().unwrap().entry(conversation.id.clone()).or_default().push(Queued {
            id: new_id(),
            text: words,
            images: vec![],
            report: true,
            urgent: false,
            held: false,
        });
        self.keep_pending(&conversation.id);
        if between_turns(conversation) {
            self.deliver(&conversation.id)
        }
    }

    /// A task's turn ended waiting (`[zero: waiting]`) or working (`[zero: working]`) with nothing to wake it: it follows nothing, has nothing
    /// running in the background, no worker of its own working or waiting on the user's answer, nothing watched or due, and no note of its own saying
    /// who it waits on (`--waiting`, `--needs`). It's told so once, not again until something could wake it: its reply,
    /// and turns after, are taken as they are. A worker isn't: its lead hears how it ended, and acts.
    fn check_waiting(&self, conversation: &Conversation) {
        let id = conversation.id.as_str();
        if self.following.get().is_none() {
            return;
        }
        if !self.endings.load(Ordering::Relaxed)
            || self.restarting.load(Ordering::Relaxed)
            || conversation.is_worker()
            || self.sent_back.lock().unwrap().contains(id)
        {
            return;
        }
        let turn = this_turn(conversation);
        let told = |i: &crate::model::Item| matches!(&i.kind, ItemKind::User { text, .. } if text.contains(NOTHING_WAKES_MARK));
        if turn.first().is_some_and(told) || turn.last().is_some_and(|i| matches!(i.kind, ItemKind::Notice { .. })) {
            return;
        }
        // [zero: working] too: a CLI can't pause and go on by itself, so it's true only if something wakes the task.
        let ending = turn.iter().rev().find_map(|i| match &i.kind {
            ItemKind::Agent { text, final_answer: true } => text.trim_end().lines().last().map(|l| l.trim().to_string()),
            _ => None,
        });
        let working = match ending.as_deref() {
            Some(l) if l.starts_with("[zero: waiting") => false,
            Some(l) if l.starts_with("[zero: working") => true,
            _ => return,
        };
        // The user's message queued for after the turn starts the next one.
        let queued = self.pending.lock().unwrap().get(id).is_some_and(|list| list.iter().any(|q| !q.report));
        if queued || self.can_wake(conversation) {
            self.told_nothing_wakes.lock().unwrap().remove(id);
            return;
        }
        if !self.told_nothing_wakes.lock().unwrap().insert(id.to_string()) {
            return;
        }
        self.tell(id, crate::model::from_line("zero", if working { NOTHING_WAKES_WORKING } else { NOTHING_WAKES }));
    }

    /// Something will wake the task between turns: what it follows, a note saying who it waits on, a task it waits on, a
    /// run in the background, a worker under way (or waiting on something that will wake it), a watch or a reminder.
    /// A task waited on counts while it's under way or can itself be woken: it will end a turn again. What it follows
    /// counts while it may still have news, not once it has all ended.
    fn can_wake(&self, conversation: &Conversation) -> bool {
        self.can_wake_within(conversation, 4)
    }

    /// `depth`: how far down a chain of waits it looks (two tasks waiting on each other would go round for ever).
    fn can_wake_within(&self, conversation: &Conversation, depth: u8) -> bool {
        let id = conversation.id.as_str();
        let under_way = |w: &Conversation| {
            matches!(w.attention(), Attention::Starting | Attention::Working | Attention::NeedsYou)
                || self.background(&w.id).is_some()
                || self.asking.get().is_some_and(|asking| asking(&w.id))
                || (depth > 0 && matches!(w.attention(), Attention::Idle | Attention::Blocked) && self.can_wake_within(w, depth - 1))
        };
        self.following.get().is_some_and(|following| following.wakes(id))
            || self.says_who.get().is_some_and(|says| says(conversation))
            || conversation.answer().and_then(crate::board::waits_on).is_some_and(|on| {
                // A task on a linked machine: its machine tells this one when its turn ends.
                self.waits_elsewhere.get().is_some_and(|elsewhere| elsewhere(on))
                    || self
                        .list()
                        .iter()
                        .any(|c| c.id != id && (c.id == on || crate::bridge::label(c).eq_ignore_ascii_case(on)) && under_way(c))
            })
            || self.background(id).is_some()
            || self.workers(id).iter().any(under_way)
            || self.workers_elsewhere.get().is_some_and(|elsewhere| elsewhere(id))
            || !self.watches(Some(id)).is_empty()
            || self.next_wake(id).is_some()
    }

    /// `ended` has come to the end of a turn (`now`, how): every session waiting on it is woken (wake_waiters). Not for
    /// a limit: it carries on as another account, or after the reset.
    fn wake_waiting_on(&self, ended: &Conversation, now: Attention) {
        let said = ended.answer().map(clipped).filter(|s| !s.is_empty());
        let what = match now {
            Attention::Failed => {
                let why = ended.failure.as_ref().map(|f| f.message.as_str()).or(ended.error.as_deref()).unwrap_or("no reason given");
                format!("failed: {why}")
            }
            Attention::Offline => "stopped: its process ended".into(),
            Attention::Limited => return,
            _ => format!("ended its turn: {}", said.as_deref().unwrap_or("nothing")),
        };
        let quiet = said.is_none() && !matches!(now, Attention::Failed | Attention::Offline);
        if let Some(elsewhere) = self.ended_elsewhere.get() {
            elsewhere(ended, &what, quiet)
        }
        self.wake_waiters(ended, &format!("{what}\n\n{}", reply_to(ended)), quiet)
    }

    /// A task on another machine (`id`, suffixed with it; `name`, with the machine's) came to the end of a turn: every
    /// session here waiting on it, by its id, bare or suffixed, or its name, is told `what`, as `wake_waiters` tells of
    /// one here. A `quiet` end doesn't wake the one it itself `waits` on.
    /// Not its lead here (`lead`; it hears a report), nor its own workers here (`reports_to`), as in wake_waiters.
    #[allow(clippy::too_many_arguments)]
    pub fn wake_waiting_elsewhere(
        &self, id: &str, label: &str, name: &str, what: &str, quiet: bool, waits: Option<&str>, lead: Option<&str>,
    ) {
        let bare = id.split('@').next().unwrap_or(id);
        for session in self.sessions() {
            let waiter = session.summary();
            if lead == Some(waiter.id.as_str()) || waiter.reports_to.as_deref() == Some(id) {
                continue;
            }
            let waiter_name = crate::bridge::label(&waiter);
            let waited_on =
                waits.is_some_and(|on| on.split('@').next() == Some(waiter.id.as_str()) || on.eq_ignore_ascii_case(&waiter_name));
            let Some(on) = waiter.answer().and_then(crate::board::waits_on) else { continue };
            // A task here by that id or name is the one it waits on: the other machine's is named by its suffixed id.
            let here = || self.list().iter().any(|c| c.id == on || crate::bridge::label(c).eq_ignore_ascii_case(on));
            if (quiet && waited_on) || !(on == id || ((on == bare || on.eq_ignore_ascii_case(label)) && !here())) {
                continue;
            }
            let words = if matches!(waiter.status, Status::Working | Status::Waiting) {
                format!("While your turn ran, {name} {what}")
            } else {
                format!("{name}, which you wait on, {what}")
            };
            let reply = format!("(It is session {id}: `zero send {id} \"…\"` to reply to it.)");
            self.tell(&waiter.id, crate::model::from_line(id, &format!("{words}\n\n{reply}")));
        }
    }

    /// Every session whose last answer ends `[zero: waiting on <ended>]` (its id or name) is told `what` became of it,
    /// a parked one resumed for it; one at work hears at its turn's end, as what happened (its wait may be over). Not
    /// its lead: it hears it as a report already. Nor a worker of `ended`'s: its lead writes to it with zero send, so
    /// the lead's turns are no news to it (waiting on it is plain waiting). A `quiet` end (a turn that said nothing)
    /// doesn't wake the one `ended` itself waits on: two waiting on each other would wake each other forever.
    pub(super) fn wake_waiters(&self, ended: &Conversation, what: &str, quiet: bool) {
        let name = crate::bridge::label(ended);
        for session in self.sessions() {
            let waiter = session.summary();
            if waiter.id == ended.id
                || ended.parent.as_deref() == Some(waiter.id.as_str())
                || (quiet && self.waits_on_task(ended, &waiter.id))
                || waiter.parent.as_deref() == Some(ended.id.as_str())
            {
                continue;
            }
            let Some(on) = waiter.answer().and_then(crate::board::waits_on) else { continue };
            if on == ended.id || on.eq_ignore_ascii_case(&name) {
                let words = if matches!(waiter.status, Status::Working | Status::Waiting) {
                    format!("While your turn ran, {name} {what}")
                } else {
                    format!("{name}, which you wait on, {what}")
                };
                self.tell(&waiter.id, crate::model::from_line(&ended.id, &words));
            }
        }
    }

    /// A step of `id`'s opened the pull request at `url`: followed, said so in its conversation, and its PR unless it
    /// has one.
    pub(super) fn follow_opened(&self, id: &str, url: &str) {
        let Some(topic) = self.following.get().and_then(|f| f.adopt(id, url)) else { return };
        self.say_following(id, &topic);
        if self.summary(id).is_some_and(|c| !c.attributes.keys().any(|k| k.eq_ignore_ascii_case("PR"))) {
            let _ = self.set_attribute(id, "PR", Some(url));
        }
    }

    /// The last report `lead` had, or has waiting, from `worker`: kept with the lead, so it holds across restarts.
    fn last_report(&self, lead: &str, worker: &str) -> Option<String> {
        let marker = crate::model::from_line(worker, "");
        let after = |text: &str| {
            let at = text.rfind(&marker)?;
            Some(text[at + marker.len()..].split(crate::model::FROM).next().unwrap_or("").trim().to_string())
        };
        let waiting = self.pending.lock().unwrap().get(lead).and_then(|queue| queue.iter().rev().find_map(|q| after(&q.text)));
        waiting.or_else(|| {
            self.get(lead)?.items.iter().rev().find_map(|i| match &i.kind {
                ItemKind::User { text, .. } => after(text),
                _ => None,
            })
        })
    }

    /// A quiet line in `id`'s conversation: Zero follows `topic` for it.
    pub(super) fn say_following(&self, id: &str, topic: &str) {
        self.say_quietly(id, &format!("Following {}", crate::following::short(topic)))
    }

    /// A line in `id`'s conversation that starts no turn: its own change on what it follows, heard back.
    pub fn say_quietly(&self, id: &str, text: &str) {
        if let Ok(session) = self.session(id) {
            super::archive::quiet_notice(&session, text)
        }
    }

    /// A turn Zero started (an event it follows, a worker's report, a wake-up) has come to an end: its reply is nothing
    /// new for the user if they had read the one before it, so it's read too. One to their own message stays new.
    fn carry_read(&self, conversation: &Conversation) {
        let items = &conversation.items;
        let Some(asked) = items.iter().rposition(|i| matches!(i.kind, ItemKind::User { .. })) else { return };
        let ItemKind::User { text, .. } = &items[asked].kind else { return };
        if !text.starts_with(crate::model::FROM) {
            return;
        }
        let answer = |range: &[crate::model::Item]| {
            range.iter().rev().find(|i| matches!(i.kind, ItemKind::Agent { final_answer: true, .. })).map(|i| i.id.clone())
        };
        let (Some(before), Some(latest)) = (answer(&items[..asked]), answer(&items[asked..])) else { return };
        let read_before = self.seen.lock().unwrap().get(&conversation.id).is_some_and(|(seen, _)| *seen == before);
        if read_before {
            let _ = self.mark_seen(&conversation.id, Some(&latest), None);
        }
    }

    /// Whether the user has read the task's reply (board::read).
    pub fn has_read(&self, id: &str) -> bool {
        let seen = self.seen.lock().unwrap().get(id).cloned();
        seen.is_some() && crate::board::read(seen.as_ref().map(|(a, at)| (a.as_str(), *at)), self.latest_answer(id).as_deref(), now())
    }

    /// From its summary, which keeps the latest answer: the board asks for every task, and a whole conversation copied
    /// (or a parked one replayed into memory) each time cost most of zerod's time.
    fn latest_answer(&self, id: &str) -> Option<String> {
        self.summary(id)?.items.iter().rev().find(|i| matches!(i.kind, ItemKind::Agent { final_answer: true, .. })).map(|i| i.id.clone())
    }
}

/// A worker as its lead's report names it: its name, and its ticket.
fn named(worker: &Conversation) -> String {
    let name = worker.label.clone().unwrap_or_else(|| worker.id.clone());
    match &worker.ticket {
        Some(ticket) => format!("{name} ({ticket})"),
        None => name,
    }
}

/// How a lead is told to answer a worker's report.
fn reply_to(worker: &Conversation) -> String {
    format!("(It is session {}: `zero send {} \"…\"` to reply to it, `zero wait {}` to wait on it.)", worker.id, worker.id, worker.id)
}

const BACKGROUND_WAIT: &str = "is waiting on a background run";

/// What a lead is told when a worker's turn ends with a run of its own still going in the background (`runs`: what
/// runs, as far as its steps say), and what it said so far.
fn waiting_on_background(worker: &Conversation, runs: &[String]) -> String {
    let running = if runs.is_empty() { String::new() } else { format!(" (running: {})", runs.join("; ")) };
    // Its answer, if this turn ended on one (an earlier turn's isn't news).
    let said =
        worker.answer().filter(|_| worker.ended() == Attention::Done).map(|a| format!(" It said: {}", clipped(a))).unwrap_or_default();
    format!("Worker {} {BACKGROUND_WAIT}: it carries on when it finishes{running}.{said}\n\n{}", named(worker), reply_to(worker))
}

/// Two reports with the same news: the same words, both waiting on the user's answer to the same ask, or both
/// waiting on a background run of its own (its CLI wakes it for each; another run is no news) with nothing said.
fn same_report(last: &str, now: &str) -> bool {
    let ask = |report: &str| report.split_once(WAITS_ON_ASK).and_then(|(_, rest)| rest.split_once(')')).map(|(id, _)| id.to_string());
    let background = |report: &str| report.contains(BACKGROUND_WAIT);
    last == now.trim()
        || ask(last).is_some_and(|id| ask(now) == Some(id))
        || (background(last) && background(now) && !now.contains(" It said: "))
}

const WAITS_ON_ASK: &str = "is waiting on the user's answer (ask ";

/// A worker's answer for its report: without its ending, its first 4,000 characters.
fn clipped(answer: &str) -> String {
    let answer = crate::board::without_ending(answer).trim();
    if answer.chars().count() > 4000 { answer.chars().take(4000).collect::<String>() + "…" } else { answer.to_string() }
}

/// What a lead is told when a worker stops working, and how to answer it.
pub fn report(worker: &Conversation, attention: Attention) -> String {
    let name = named(worker);
    let what = match attention {
        // Between turns on its ask to the user (`[zero: asked <id>]`): its answer says so, as a done one does.
        Attention::Done | Attention::NeedsYou => {
            let full = worker.answer().unwrap_or("");
            let answer = clipped(full);
            // How it ended its turn says what its answer is: a worker waiting on the user, or blocked, isn't finished.
            match crate::board::ending(full) {
                Some("asked") => {
                    let id =
                        full.trim_end().lines().last().and_then(|l| l.trim().trim_end_matches(']').split_whitespace().nth(2)).unwrap_or("");
                    format!("{WAITS_ON_ASK}{id}): {answer}")
                }
                Some("waiting") => format!("is waiting: {answer}"),
                _ => format!("finished: {answer}"),
            }
        }
        Attention::Failed => match worker.failure.as_ref() {
            Some(failure) if failure.kind == crate::model::FailureKind::SignIn => format!(
                "failed: {} couldn't sign in: {}. Sign in to it again in Settings › Agents.",
                worker.provider.title(),
                failure.message.trim_end_matches('.')
            ),
            Some(failure) => format!("failed: {}", failure.message),
            None => "failed: no reason given".into(),
        },
        Attention::Stuck => format!("looks stuck: {}", worker.stalled.as_deref().unwrap_or("no progress")),
        Attention::Limited => match worker.usage.as_ref().and_then(|u| u.resets_at) {
            Some(at) => format!("hit a usage limit (it resets at {})", crate::ask::Time(at).iso()),
            None => "hit a usage limit".into(),
        },
        Attention::Blocked => {
            let answer = worker.answer().unwrap_or("");
            let said = Some(crate::board::without_ending(answer)).filter(|s| !s.trim().is_empty()).unwrap_or("no reason given");
            if crate::board::says_blocked(answer) { format!("is blocked: {said}") } else { format!("is waiting: {said}") }
        }
        Attention::Offline => format!("stopped: its process ended mid-turn.{}", last_known(worker, &[])),
        _ => "stopped without an answer".into(),
    };
    format!("Worker {name} {what}\n\n{}", reply_to(worker))
}

/// What a lead is told of a worker whose turn went with the zerod under it (killed, crashed, the machine restarted), with
/// nothing to pause or hand it over: the next zerod finds it so, and carries it on or says why not
/// (Daemon::report_cut_short).
pub fn cut_short(worker: &Conversation, runs: &[String], carried: bool) -> String {
    format!(
        "Worker {} stopped mid-turn: Zero went down under it (zerod or the machine stopped, with nothing to pause its turn), \
         and its turn went with it.{} {}\n\n{}",
        named(worker),
        last_known(worker, runs),
        carried_on(carried, "told to check what its last step left half done"),
        reply_to(worker)
    )
}

/// What a lead is told of a worker between turns whose run in the background (which would have woken it) went with
/// the zerod under it: its lead was told it carries on when the run finishes.
pub fn run_cut_short(worker: &Conversation, runs: &[String], carried: bool) -> String {
    let runs: Vec<String> = runs.iter().map(|run| format!("`{run}`")).collect();
    let running = if runs.is_empty() { String::new() } else { format!(" (running: {})", runs.join("; ")) };
    format!(
        "Worker {}'s background run was cut short{running}: Zero went down under it (zerod or the machine stopped) while it \
         waited on the run between turns. {}\n\n{}",
        named(worker),
        carried_on(carried, "told to start the run again"),
        reply_to(worker)
    )
}

/// Whether the zerod after carried a worker on, and how; or why not, and what the lead can do.
fn carried_on(carried: bool, how: &str) -> String {
    if carried {
        format!("Zero is carrying it on: resuming it, {how}. Its next report comes when that turn ends.")
    } else {
        "Zero didn't carry it on: it went down under it again soon after carrying it on, and its own work may be what \
         brings Zero down. Nothing of it runs now: `zero send` it to carry on."
            .into()
    }
}

/// What a lead told a worker is carried on after zerod went down hears when its resume fails.
pub fn not_carried_on(worker: &Conversation, error: &str) -> String {
    format!(
        "Worker {} stopped: Zero went down under it and couldn't carry it on: {}. Nothing of it runs now: `zero send` it \
         to try again.\n\n{}",
        named(worker),
        error.trim_end_matches('.'),
        reply_to(worker)
    )
}

/// What's known of a turn that ended under a worker: what it said last, and the commands it had running (`runs`, as
/// read before its end), else its turn's last command (its end marks what ran ended, Core::offline).
fn last_known(worker: &Conversation, runs: &[String]) -> String {
    let turn = this_turn(worker);
    let said = turn.iter().rev().find_map(|i| match &i.kind {
        ItemKind::Agent { text, .. } if !text.trim().is_empty() => Some(format!(" It last said: {}", clipped(text))),
        _ => None,
    });
    let commands = if runs.is_empty() {
        turn.iter()
            .rev()
            .find_map(|i| match &i.kind {
                ItemKind::Command { command, .. } => Some(format!(" Its last command was `{command}`.")),
                _ => None,
            })
            .unwrap_or_default()
    } else {
        format!(" It was running {}.", runs.iter().map(|run| format!("`{run}`")).collect::<Vec<_>>().join("; "))
    };
    said.unwrap_or_default() + &commands
}

/// How long a row set by its lead still stands for the issue, whatever reports come.
const ROW_FRESH_MS: i64 = 10 * 60 * 1000;

impl Daemon {
    /// A lead's turn started by its worker's report on a ticket: the issue's row is what the user reads coming back,
    /// so a turn that heard of it and left a stale row alone is told, once until the row is set (the reminder's own turn
    /// is Zero's, not a report). A row set in the last ten minutes still says it: most reports change nothing.
    fn check_issue_row(&self, conversation: &Conversation) {
        // A turn that failed had no chance to set it.
        if !self.endings.load(Ordering::Relaxed)
            || conversation.is_worker()
            || self.restarting.load(Ordering::Relaxed)
            || conversation.failure.is_some()
        {
            return;
        }
        let Some(first) = conversation.items.iter().rev().find(|i| matches!(i.kind, ItemKind::User { .. })) else { return };
        let ItemKind::User { text, .. } = &first.kind else { return };
        let Some(worker) = text.strip_prefix(crate::model::FROM).and_then(|rest| rest.split_once(" -->")).map(|(id, _)| id) else { return };
        let Some(ticket) = self.summary(worker).filter(|w| w.parent.as_deref() == Some(conversation.id.as_str())).and_then(|w| w.ticket)
        else {
            return;
        };
        let started = first.at.unwrap_or(0);
        let set = conversation.issues.iter().find(|i| i.ticket == ticket).map_or(0, |i| i.updated);
        if set >= started || crate::now_ms() - set < ROW_FRESH_MS {
            return;
        }
        let key = (conversation.id.clone(), ticket.clone());
        let mut reminded = self.reminded_rows.lock().unwrap();
        if reminded.get(&key).is_some_and(|&at| set < at) {
            return;
        }
        reminded.insert(key, crate::now_ms());
        drop(reminded);
        self.tell(
            &conversation.id,
            crate::model::from_line(
                "zero",
                &format!(
                    "{ISSUE_ROW_MARK} after {ticket}'s report: it's what the user reads \
            coming back. Set it with `zero issue {ticket} you|over|working|waiting|parked|done \"…\"` (on the user: what it needs from \
            them; over: their step to take, such as a review or merge; waiting: on whom; parked: why), then end your turn."
                ),
            ),
        );
    }
}

/// A worker's answer as its report after it was sent back for its ending: the answer kept from that turn, then what
/// its new answer adds, ending as the new one does. A new answer that repeats the kept one stands alone.
fn with_kept_report(worker: &Conversation, kept: &str) -> Conversation {
    let mut worker = worker.clone();
    let kept = kept.trim();
    if let Some(ItemKind::Agent { text, .. }) =
        worker.items.iter_mut().rev().map(|i| &mut i.kind).find(|k| matches!(k, ItemKind::Agent { final_answer: true, .. }))
        && !text.contains(kept)
    {
        *text = format!("{kept}\n\n{}", text.trim());
    }
    worker
}

/// This turn's own items (since the last message to it): a turn stopped before it answered (by the user, by a restart)
/// didn't end, and an earlier turn's answer isn't this one's.
fn this_turn(conversation: &Conversation) -> &[crate::model::Item] {
    let at = conversation.items.iter().rposition(|i| matches!(i.kind, ItemKind::User { .. }));
    at.map_or(&conversation.items[..], |at| &conversation.items[at..])
}

/// The words that started the turn now ending: Zero carrying a turn on (past a limit, an error, a restart, a compaction)
/// goes on with the one it interrupted, whoever started that. Not one that had ended where it stood: that was over.
fn turn_origin(conversation: &Conversation) -> Option<&str> {
    let at = conversation.items.iter().rposition(|i| matches!(i.kind, ItemKind::User { .. }))?;
    for item in conversation.items[..=at].iter().rev() {
        match &item.kind {
            ItemKind::User { text, .. } if !carries_on(text) => return Some(text),
            ItemKind::Agent { text, final_answer: true } if crate::board::ending(text).is_some_and(|e| e != "working") => {
                return None;
            }
            _ => {}
        }
    }
    None
}

fn carries_on(text: &str) -> bool {
    let text = text.strip_prefix(&crate::model::from_line("zero", "")).unwrap_or(text);
    [CARRY_ON, CARRY_ON_WAITING, CARRY_ON_AFTER_ERROR, RESUMED, crate::recap::HEAD].iter().any(|zeros| text.starts_with(zeros))
        || text.contains("Zero carries this task on as another account")
}

/// Words the user wrote themselves, not ones Zero gave the task (an event, a report, a send-back, a carry-on).
pub(crate) fn users_own(text: &str) -> bool {
    !text.starts_with(crate::model::FROM)
        && ![END_YOUR_TURN_MARK, WRAP_UP].iter().chain(CARRIES.iter()).any(|zeros| text.starts_with(zeros))
}
