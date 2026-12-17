//! A conversation and the adapter for its provider: every line each way goes through here and comes out as
//! applied `Change`s, the same live and on replay.

use serde_json::Value;

use crate::adapter::{Adapter, Answers, Effects};
use crate::model::{Change, Conversation, Delivery, Failure, Item, ItemKind, ItemStatus, Status};

pub struct Core {
    conversation: Conversation,
    adapter: Box<dyn Adapter>,
    /// The time the line being read arrived (ms since 1970): new items are stamped with it. None leaves them unstamped.
    clock: Option<i64>,
    /// Images sent with the message on its way: they go on the next message of yours seen, however its provider
    /// echoes it (at once, or when the turn starts).
    attach: Vec<String>,
    /// The app's id for the message on its way: it goes on the next message of yours seen, as its images do.
    sent: Option<String>,
    /// Being paused for Zero's update: the agent's own note of the stop says so.
    pausing: bool,
    /// The process attached now says when its model receives a message (Claude Code's echo): marked as Zero starts it.
    echoes: bool,
    /// Messages written to the process and not yet received: the id written with them, when, and their item if any.
    waiting: Vec<(String, i64, Option<String>)>,
}

impl Core {
    pub fn new(conversation: Conversation) -> Self {
        let adapter = conversation.provider.adapter();
        Core { conversation, adapter, clock: None, attach: vec![], sent: None, pausing: false, echoes: false, waiting: vec![] }
    }

    /// The images sent with the next message of yours.
    pub fn attach(&mut self, images: Vec<String>) {
        self.attach = images;
    }

    /// The app's id for the next message of yours; none clears it (a send that failed).
    pub fn mark(&mut self, sent: Option<String>) {
        self.sent = sent;
    }

    /// Sets the time of what's read next: now when live, the transcript's record on replay.
    pub fn at(&mut self, ms: i64) {
        self.clock = Some(ms);
    }

    /// An item keeps the time it was first seen; a new one takes the clock's, as does a usage figure (when it was read).
    fn stamp(&mut self, change: &mut Change) {
        if let Change::Usage { usage } = change {
            for window in usage.windows.iter_mut().filter(|w| w.read_at.is_none()) {
                window.read_at = self.clock.map(|ms| ms / 1000)
            }
        }
        let Change::Item { item } = change else { return };
        let known = self.conversation.item(&item.id);
        if item.at.is_none() {
            item.at = known.and_then(|known| known.at).or(self.clock)
        }
        if let ItemKind::User { images, sent, delivery, .. } = &mut item.kind {
            match known.map(|k| &k.kind) {
                Some(ItemKind::User { images: kept, sent: was, delivery: had, .. }) => {
                    if images.is_empty() {
                        images.clone_from(kept)
                    }
                    if sent.is_none() {
                        sent.clone_from(was)
                    }
                    if delivery.is_none() {
                        delivery.clone_from(had)
                    }
                }
                None => {
                    if images.is_empty() && !self.attach.is_empty() {
                        *images = std::mem::take(&mut self.attach)
                    }
                    if sent.is_none() {
                        *sent = self.sent.take()
                    }
                }
                _ => {}
            }
        }
        // Sent again under its id (to a process started anew, the one before having ended before reading it): the same
        // message, not another.
        if let ItemKind::User { sent: Some(id), .. } = &item.kind
            && let Some(same) = self
                .conversation
                .items
                .iter()
                .rev()
                .find(|i| i.id != item.id && matches!(&i.kind, ItemKind::User { sent: Some(was), .. } if was == id))
        {
            item.id = same.id.clone();
            item.at = same.at;
        }
    }

    /// Numbered on from at least `seq`: a replay counts fewer changes than the live session made (streamed pieces aren't
    /// kept), and clients holding the higher number would drop what follows as already seen.
    pub fn number_from(&mut self, seq: u64) {
        self.conversation.seq = self.conversation.seq.max(seq);
    }

    /// Numbered exactly `seq`, as the live session was when the record being read back was made.
    pub fn number_at(&mut self, seq: u64) {
        self.conversation.seq = seq;
    }

    /// The MCP servers its CLI was given: what the adapter may sign in to.
    pub fn set_mcp(&mut self, servers: Vec<crate::mcp_servers::Resolved>) {
        self.conversation.mcp = servers;
    }

    pub fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    /// A line written to the process. A message of the user's on it is written now: waiting in the CLI on a process that
    /// echoes, received at once where the provider takes it as it's written, and with no state on any other.
    pub fn sent(&mut self, message: &Value) -> Vec<Change> {
        let mut changes = self.adapter.sent(&self.conversation, message);
        let (Some(id), Some(at)) = (self.adapter.written(message), self.clock) else { return self.apply(changes) };
        let at_once = self.adapter.received(message).as_ref() == Some(&id);
        if (self.echoes || at_once)
            && let Some(delivery) = user_delivery(&mut changes)
        {
            *delivery = Some(Delivery { written: at, received: at_once.then_some(at), lost: None })
        }
        // Its item as applied: Zero's own line (a carry-on) has none, and a message sent again keeps its first item.
        let changes = self.apply(changes);
        // Given again (Codex's steers after a stop): it waits as the message first written.
        if !at_once && !self.waiting.iter().any(|(waiting, ..)| *waiting == id) {
            let item = changes.iter().find_map(|c| match c {
                Change::Item { item } if matches!(item.kind, ItemKind::User { .. }) => Some(item.id.clone()),
                _ => None,
            });
            self.waiting.push((id, at, item));
        }
        changes
    }

    /// A line from the process. One saying the model has a message sets when, on its item; where the provider makes the
    /// item only now (Codex), on the item it makes.
    pub fn receive(&mut self, message: &Value) -> Effects {
        let dropped = self.adapter.dropped(message);
        let mut effects = self.adapter.receive(&self.conversation, message);
        if let (Some(id), Some(at)) = (self.adapter.received(message), self.clock)
            && let Some(found) = self.waiting.iter().position(|(waiting, ..)| *waiting == id)
        {
            let (_, written, item) = self.waiting.remove(found);
            self.echoes = true;
            match item.and_then(|item| self.conversation.item(&item).cloned()) {
                Some(mut item) => {
                    if let ItemKind::User { delivery: Some(delivery), .. } = &mut item.kind {
                        delivery.received = Some(at);
                        effects.changes.push(Change::Item { item });
                    }
                }
                None => {
                    if let Some(delivery) = user_delivery(&mut effects.changes) {
                        *delivery = Some(Delivery { written, received: Some(at), lost: None })
                    }
                }
            }
        }
        if !dropped.is_empty() {
            let lost = self.lose_waiting(Some(&dropped));
            effects.changes.extend(lost);
        }
        effects.changes = self.apply(std::mem::take(&mut effects.changes));
        effects
    }

    /// A process Zero started that echoes each message as its model receives it. One before it that ended unrecorded (a
    /// restart's failed hand-over, a crash) lost what it hadn't received.
    pub fn echoing(&mut self) -> Vec<Change> {
        let lost = self.lose_waiting(None);
        self.echoes = true;
        self.apply(lost)
    }

    /// Each message written to the process that its model never received (of `only`, those) is lost, now.
    fn lose_waiting(&mut self, only: Option<&[String]>) -> Vec<Change> {
        let at = self.clock;
        let (gone, kept) = std::mem::take(&mut self.waiting).into_iter().partition(|(id, ..)| only.is_none_or(|only| only.contains(id)));
        self.waiting = kept;
        gone.into_iter()
            .filter_map(|(_, written, item)| {
                let mut item = self.conversation.item(&item?)?.clone();
                let ItemKind::User { delivery: Some(delivery), .. } = &mut item.kind else { return None };
                if delivery.received.is_some() || delivery.lost.is_some() {
                    return None;
                }
                delivery.lost = Some(at.unwrap_or(written));
                Some(Change::Item { item })
            })
            .collect()
    }

    pub fn answers(&self, message: &Value) -> Option<(String, Result<Value, String>)> {
        self.adapter.answers(message)
    }

    /// The line that answers an open approval with one of the choices it offers.
    /// What Stop sends to stop the provider's background work (Adapter::stops).
    pub fn stops(&self) -> Vec<Value> {
        self.adapter.stops()
    }

    /// The line that has the provider take the message just written now (Adapter::send_now).
    pub fn send_now(&self) -> Option<Value> {
        self.adapter.send_now()
    }

    pub fn answer(&self, approval: &str, choice: &str) -> Result<Value, String> {
        let open = self.conversation.approvals.iter().find(|a| a.id == approval).ok_or_else(|| format!("No open approval {approval}"))?;
        if !open.choices.iter().any(|c| c.id == choice) {
            return Err(format!("{} doesn't offer {choice} for \"{}\"", self.conversation.provider.title(), open.title));
        }
        self.adapter.answer(open, choice)
    }

    /// The line that answers an open question, once every field has an answer.
    pub fn reply(&self, question: &str, answers: &Answers) -> Result<Value, String> {
        let open = self.conversation.questions.iter().find(|q| q.id == question).ok_or_else(|| format!("No open question {question}"))?;
        if let Some(missing) = open.fields.iter().find(|f| answers.get(&f.id).is_none_or(|a| a.iter().all(|s| s.trim().is_empty()))) {
            return Err(format!("\"{}\" has no answer", missing.question));
        }
        self.adapter.reply(open, answers)
    }

    /// Applies a change Zero makes itself and returns it for the clients. A switch brings the new provider's adapter, so
    /// its lines are read its way from here on, live and on replay.
    /// The turn's being paused for Zero's update: its stop, as the agent notes it, says that.
    pub fn pausing(&mut self, on: bool) {
        self.pausing = on
    }

    fn paused_for_update(&self, change: &mut Change) {
        if self.pausing
            && let Change::Item { item } = change
            && let ItemKind::Notice { text, error: false } = &mut item.kind
            && text == "Interrupted"
        {
            *text = crate::daemon::PAUSED_FOR_UPDATE.into();
        }
    }

    pub fn change(&mut self, mut change: Change) -> Change {
        self.paused_for_update(&mut change);
        if let Change::Switched { provider, .. } = &change {
            self.adapter = provider.adapter()
        }
        self.stamp(&mut change);
        self.conversation.apply(change.clone());
        change
    }

    /// The runtime's process is gone: no turn, and nothing left to approve.
    pub fn offline(&mut self) -> Vec<Change> {
        self.adapter.ended();
        let mut changes = self.lose_waiting(None);
        self.echoes = false;
        changes.extend(self.conversation.approvals.iter().map(|a| Change::Resolved { approval: a.id.clone() }));
        changes.extend(self.conversation.questions.iter().map(|q| Change::Answered { question: q.id.clone() }));
        // What it left running (a command in the background, a subagent) went with it, or runs on unseen: nothing will
        // say it ended, so it isn't said to be running, or waited on.
        changes.extend(
            self.conversation
                .items
                .iter()
                .filter(|i| i.status == ItemStatus::Running && matches!(i.kind, ItemKind::Command { .. } | ItemKind::Tool { .. }))
                .map(|i| Change::Item { item: crate::model::Item { status: ItemStatus::Failed, ..i.clone() } }),
        );
        changes.push(Change::Status { status: Status::Offline, turn: None, error: self.conversation.error.clone() });
        if self.conversation.stalled.is_some() {
            changes.push(Change::Stalled { reason: None, command: None })
        }
        self.apply(changes)
    }

    /// Something went wrong that the runtime didn't report itself (it didn't answer, say).
    pub fn report(&mut self, text: &str) -> Vec<Change> {
        let mut effects = Effects::default();
        effects.fail(&self.conversation, text);
        self.apply(effects.changes)
    }

    /// The user's message, theirs before its process takes it: the item its CLI's line makes later is this one, by its
    /// `sent` id (stamp).
    pub fn shown(&mut self, text: &str, images: &[String], sent: &str) -> Vec<Change> {
        let kind = ItemKind::User { text: text.into(), images: images.to_vec(), sent: Some(sent.into()), delivery: None };
        let item = Item { at: None, id: format!("shown-{}", crate::ask::new_id()), turn: None, kind, status: ItemStatus::Done };
        self.apply(vec![Change::Item { item }])
    }

    /// Applies the changes, then classifies the session's error if it changed: the same for every provider.
    fn apply(&mut self, mut changes: Vec<Change>) -> Vec<Change> {
        // Zero's own words to the agent (the restart's carry-on) aren't a message of yours: no item for them.
        changes.retain_mut(|change| match change {
            Change::Item { item } => match &mut item.kind {
                ItemKind::User { text, .. } => match without_carry_on(text) {
                    Some(rest) => {
                        *text = rest;
                        true
                    }
                    None => false,
                },
                _ => true,
            },
            _ => true,
        });
        for change in &mut changes {
            self.paused_for_update(change)
        }
        // A loop named in a message of yours: the agent got its words, the record keeps the name (loops.rs).
        for change in &mut changes {
            if let Change::Item { item } = change
                && let ItemKind::User { text, .. } = &mut item.kind
                && text.contains("<!-- loop: ")
            {
                *text = crate::loops::collapse(text)
            }
        }
        for change in &mut changes {
            self.stamp(change);
            self.conversation.apply(change.clone());
        }
        let failure = self.conversation.error.as_deref().map(Failure::of);
        // What Zero does next is the daemon's, set once the turn ended: kept while the failure is the same.
        let same = |f: Option<&Failure>| f.map(|f| (f.kind, f.message.clone()));
        if same(failure.as_ref()) != same(self.conversation.failure.as_ref()) {
            let change = Change::Failed { failure };
            self.conversation.apply(change.clone());
            changes.push(change);
        }
        changes
    }
}

/// Where a message of the user's among `changes` keeps its delivery.
fn user_delivery(changes: &mut [Change]) -> Option<&mut Option<Delivery>> {
    changes.iter_mut().find_map(|c| match c {
        Change::Item { item } => match &mut item.kind {
            ItemKind::User { delivery, .. } => Some(delivery),
            _ => None,
        },
        _ => None,
    })
}

/// A message's text without Zero's carry-on (delivered with what else was waiting, or more than once, it's still not
/// the user's); none when nothing else is left.
pub fn without_carry_on(text: &str) -> Option<String> {
    let zeros = |part: &str| {
        crate::daemon::CARRIES.contains(&part)
            || part.starts_with(crate::daemon::END_YOUR_TURN_MARK)
            || part.starts_with(crate::daemon::OPEN_ASKS_MARK)
    };
    if !text.split("\n\n").any(|part| zeros(part.trim())) {
        return Some(text.to_string());
    }
    let rest = text.split("\n\n").filter(|part| !zeros(part.trim())).collect::<Vec<_>>().join("\n\n");
    let rest = rest.trim();
    (!rest.is_empty()).then(|| rest.to_string())
}
