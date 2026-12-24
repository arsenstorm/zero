//! A task moving to another machine (moving.rs): whether it may go now, and on the other side, the task it becomes.

use super::send::{busy_turn, has_background};
use super::*;

/// What a moved task brings: its record and how it ran, not its process or its provider's thread.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Moved {
    pub provider: Provider,
    pub items: Vec<crate::model::Item>,
    pub label: Option<String>,
    pub ticket: Option<String>,
    pub permissions: crate::model::Permissions,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub advisor: Option<String>,
    pub workspace: Option<String>,
    /// The addresses it had (urls.rs): its short, then those it had before. None from an older build.
    #[serde(default)]
    pub shorts: Vec<String>,
}

impl Daemon {
    /// The lead `id` as it moves, if it may go now: between turns, nothing of its own running, no worker working.
    pub fn may_move(&self, id: &str) -> Result<Conversation, String> {
        let session = self.session(id)?;
        let conversation = session.snapshot();
        if conversation.is_worker() {
            return Err("A worker moves with its lead: move the lead".into());
        }
        if busy_turn(&conversation) {
            return Err("It's in a turn: move it once the turn ends".into());
        }
        if has_background(&session) {
            return Err("A command of its own is still running: move it once that ends".into());
        }
        if let Some(busy) =
            self.team(id).into_iter().skip(1).find(|w| busy_turn(w) || self.session(&w.id).is_ok_and(|s| has_background(&s)))
        {
            return Err(format!("Its worker {} is working: move it once its workers are between turns", crate::bridge::label(&busy)));
        }
        Ok(conversation)
    }

    /// The idle task `id` pointed at `folder` on this machine (`zero move --path` with no machine): the same repo at the
    /// same commit as its own folder, so nothing is copied. Claude Code's session and memory go with it (`carry_claude`).
    pub async fn repoint(&self, id: &str, folder: &str) -> Result<(), String> {
        let session = self.session(id)?;
        let conversation = session.snapshot();
        let (old, new) = (Path::new(&conversation.cwd), Path::new(folder));
        if !new.is_absolute() || !new.is_dir() {
            return Err(format!("{folder} isn't a folder here"));
        }
        if std::fs::canonicalize(old).ok() == std::fs::canonicalize(new).ok() {
            return Err(format!("It's in {folder} already"));
        }
        if busy_turn(&conversation) {
            return Err("It's in a turn: point it elsewhere once the turn ends".into());
        }
        if has_background(&session) {
            return Err("A command of its own is still running: point it elsewhere once that ends".into());
        }
        // The same place in the repo too: a folder inside it is pointed at the same folder inside the other.
        let place = crate::moving::in_repo(old);
        if place.is_none() || crate::moving::in_repo(new) != place {
            return Err(format!("{folder} isn't the same repo at the same commit and place as {}: nothing changed", conversation.cwd));
        }
        let branch = match (crate::moving::branch_of(old), crate::moving::branch_of(new)) {
            (ours, theirs) if ours == theirs => String::new(),
            (ours, theirs) => format!(
                " It has {} checked out, not {}: check out the branch you need.",
                theirs.unwrap_or_default(),
                ours.unwrap_or_default()
            ),
        };
        let left: Vec<String> = crate::moving::changed(old).unwrap_or_default().into_iter().collect();
        self.take_offline(&session).await;
        self.carry_claude(&conversation, folder)?;
        session.change(Change::Moved { cwd: folder.into(), git: Some(crate::run_rules::start_repo(folder)) });
        let left = match left.len() {
            0 => String::new(),
            n => format!(
                " Its {n} uncommitted change(s) stay in {}, not copied: {}{}.",
                conversation.cwd,
                left[..n.min(5)].join(", "),
                if n > 5 { ", …" } else { "" }
            ),
        };
        self.notify(
            id,
            &format!(
                "Your folder is now {folder}, the same repo at the same commit as {}.{branch}{left} Work there from now on.",
                conversation.cwd
            ),
        )
    }

    /// `lead` and the workers under it, at any depth: the lead first, each worker after the one it works for.
    pub fn team(&self, lead: &str) -> Vec<Conversation> {
        let mut team: Vec<Conversation> = self.get(lead).into_iter().collect();
        let mut at = 0;
        while at < team.len() {
            let next = self.workers(&team[at].id);
            team.extend(next);
            at += 1;
        }
        team
    }

    /// Holds what's sent to `id` while it moves (as the user's Stop does), or lets it go: whether it was held before.
    pub fn hold_for_move(&self, id: &str, on: bool) -> bool {
        let was = self.held.lock().unwrap().contains(id);
        self.hold(id, on);
        was
    }

    /// A notice in `id`'s conversation, Zero's own line.
    pub fn notice(&self, id: &str, text: &str) {
        if let Ok(session) = self.session(id) {
            let item = crate::model::Item {
                at: None,
                id: format!("notice-{}", session.summary().seq),
                turn: None,
                kind: crate::model::ItemKind::Notice { text: text.into(), error: false },
                status: crate::model::ItemStatus::Done,
            };
            session.change(Change::Item { item })
        }
    }

    /// Every word waiting for `id`, Zero's and other tasks' too, as kept.
    pub fn waiting_words(&self, id: &str) -> Vec<crate::model::Queued> {
        self.pending.lock().unwrap().get(id).cloned().unwrap_or_default()
    }

    /// Words that waited for a task elsewhere, waiting for `id` here as they were.
    pub fn carry_words(&self, id: &str, words: Vec<crate::model::Queued>) {
        if words.is_empty() {
            return;
        }
        self.pending.lock().unwrap().entry(id.into()).or_default().extend(words);
        self.keep_pending(id);
    }

    /// The user's home folder here: where a moved folder lands by default.
    pub fn user_folder(&self) -> PathBuf {
        self.user_home()
    }

    /// What `id` brings when it moves.
    pub fn moving(&self, id: &str) -> Result<Moved, String> {
        let conversation = self.session(id)?.snapshot();
        Ok(Moved {
            provider: conversation.provider,
            items: conversation.items,
            // Named by its title (no label of the user's): that name, kept there as its label.
            label: conversation.label.or(conversation.title),
            ticket: conversation.ticket,
            permissions: conversation.permissions,
            model: conversation.model,
            effort: conversation.effort,
            advisor: conversation.advisor,
            workspace: conversation.workspace,
            shorts: conversation.short.into_iter().chain(conversation.aliases).collect(),
        })
    }

    /// A task moved here, in `cwd` (a worker under `parent`): its record taken in, offline, and a Claude Code session
    /// made from it for this folder. Its first words start it.
    pub fn take_moved(&self, moved: Moved, cwd: &str, parent: Option<&str>) -> Result<String, String> {
        let mut conversation = Conversation::new(&own_id(&self.home)?, moved.provider, cwd);
        conversation.parent = parent.map(String::from);
        conversation.permissions = moved.permissions;
        conversation.model = moved.model;
        conversation.effort = moved.effort;
        conversation.advisor = moved.advisor;
        conversation.branch = branch(Path::new(cwd));
        conversation.git_start = Some(self.believed_start(cwd, None));
        // Kept even where this machine hasn't the workspace yet: it reads as Zero's until it comes (workspaces.of).
        conversation.workspace = moved.workspace;
        // A sign-in of this machine's, as a new task gets one: its lead's, else the default. None ran it signed out.
        let lead = parent.and_then(|lead| self.get(lead)).filter(|lead| lead.provider == moved.provider).and_then(|lead| lead.signin);
        conversation.signin = lead.or_else(|| self.signins.default_for(moved.provider).map(|s| s.id));
        let options = Options { label: moved.label, ticket: moved.ticket, ..Default::default() };
        let id = self.take_in(conversation, moved.items, options)?;
        self.codes.alias(&moved.shorts, &id);
        self.stamp(&[self.session(&id)?]);
        self.rethread(&self.session(&id)?)?;
        Ok(id)
    }
}
