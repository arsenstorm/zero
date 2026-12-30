//! Archiving tasks and parking idle ones: an archived task's folder moves to the archive, with the lead it went
//! with; a parked one's process stops until it's written to.

use super::*;

impl Daemon {
    /// Puts a task away with the workers it still has: stopped, out of the list, their files moved to archive/. Each
    /// worker is marked as gone with it, so unarchiving the task brings back those and no others (one put away on its
    /// own before stays put away).
    pub async fn archive(&self, id: &str) -> Result<(), String> {
        let root = self.session(id)?.summary();
        let mut team = vec![];
        let mut i = 0;
        let mut leads = vec![id.to_string()];
        while i < leads.len() {
            let lead = leads[i].clone();
            for member in self.list().into_iter().filter(|c| c.parent.as_deref() == Some(lead.as_str())) {
                leads.push(member.id.clone());
                team.push(member.id);
            }
            i += 1;
        }
        let gone: Vec<Conversation> = team.iter().filter_map(|m| self.session(m).ok()).map(|s| s.summary()).chain([root.clone()]).collect();
        for member in team.iter().rev() {
            self.archive_one(member, Some(id)).await?
        }
        let workspace = self.workspace_of(&root);
        self.archive_one(id, None).await?;
        self.team_elsewhere("archive", &gone.iter().map(|c| c.id.clone()).collect::<Vec<_>>());
        // Who waited on them hears they went: nothing else will wake it. Once they're all gone, so none of them is.
        for conversation in &gone {
            self.wake_waiters(conversation, "was put away.", false)
        }
        let _ = std::fs::write(
            self.home.join("archive").join(id).join(ARCHIVED),
            serde_json::to_vec(&serde_json::json!({
                "with": null, "at": archived_at(), "task": crate::bridge::label(&root), "workspace": workspace, "workers": team.len(),
                "parent": root.parent,
            }))
            .unwrap_or_default(),
        );
        self.reindex(id);
        Ok(())
    }

    async fn archive_one(&self, id: &str, with: Option<&str>) -> Result<(), String> {
        let session = self.session(id)?;
        if session.summary().terminal.is_some() {
            self.close_terminal(id).await?
        }
        // A worker's pull requests passed to its lead with its report: the lead carries on with them.
        if let (Some(following), Some(lead)) = (self.following.get(), session.summary().parent) {
            following.drop_shared(id, &lead)
        }
        // Everything it follows has ended (issue done, pull request merged): nothing more will come of them.
        if let Some(following) = self.following.get()
            && following.finished(id)
        {
            following.unfollow(id, None);
        }
        self.archiving.lock().unwrap().insert(id.into());
        self.take_offline(&session).await;
        self.archiving.lock().unwrap().remove(id);
        // Its temporary folders on Linux (bwrap::temporary), now that nothing of it runs.
        #[cfg(unix)]
        crate::bwrap::forget(&self.home.join("tmp"), id);
        let (seq, parent) = (session.summary().seq, session.summary().parent);
        self.sessions.lock().unwrap().retain(|s| !s.is(id));
        self.attention.lock().unwrap().remove(id);
        self.pending.lock().unwrap().remove(id);
        self.held.lock().unwrap().remove(id);
        let archive = self.home.join("archive");
        {
            let _settled = session.settled();
            std::fs::create_dir_all(&archive).map_err(|e| e.to_string())?;
            std::fs::rename(self.home.join("sessions").join(id), archive.join(id)).map_err(|e| e.to_string())?;
        }
        drop(session);
        if let Some(with) = with {
            let _ = std::fs::write(
                archive.join(id).join(ARCHIVED),
                serde_json::to_vec(&serde_json::json!({"with": with, "at": archived_at(), "parent": parent})).unwrap_or_default(),
            );
        }
        self.reindex(id);
        let _ = self.events.send(Event { session: id.into(), seq: seq + 1, change: Change::Archived });
        Ok(())
    }

    /// Brings a task back from the archive, and the workers that went with it: offline, as they were, under it.
    pub fn unarchive(&self, id: &str) -> Result<Vec<String>, String> {
        let archive = self.home.join("archive");
        if !archive.join(id).join("meta.json").exists() {
            return Err(format!("Nothing archived as {id}"));
        }
        if self.session(id).is_ok() {
            return Err(format!("{id} isn't archived"));
        }
        let with: Vec<String> =
            self.archive_index(|index| index.iter().filter(|a| a.with.as_deref() == Some(id)).map(|a| a.id.clone()).collect());
        let mut back = vec![];
        for member in std::iter::once(id.to_string()).chain(with) {
            let (from, to) = (archive.join(&member), self.home.join("sessions").join(&member));
            std::fs::rename(&from, &to).map_err(|e| e.to_string())?;
            self.reindex(&member);
            let _ = std::fs::remove_file(to.join(ARCHIVED));
            let _ = std::fs::remove_file(to.join(HELD)); // held again below if it still has words waiting
            let session = Session::load(&to, self.events.clone()).map_err(|e| e.to_string())?;
            self.add(session);
            // What it was waiting to say comes back held: put away a while, it goes on only when the user says so.
            let words = kept_pending(&to);
            if !words.is_empty() {
                self.pending.lock().unwrap().insert(member.clone(), words);
                self.hold(&member, true);
            }
            back.push(member);
        }
        let _ = self.queues.send(());
        // The board and the apps hear of it: the task's back, its workers under it.
        if let Ok(session) = self.session(id) {
            session.announce()
        }
        Ok(back)
    }

    /// What only confirms a finished task's end (following::Heard::Settled), noted in its conversation without waking
    /// it: archived, it stays archived and the archive shows it as what it last heard; live, only once it's `done`.
    /// False when it isn't finished (or isn't there): it's told as news.
    pub fn settle(&self, id: &str, text: &str, done: impl FnOnce() -> bool) -> bool {
        if let Ok(session) = self.session(id) {
            let done = done();
            if done {
                quiet_notice(&session, text)
            }
            return done;
        }
        let dir = self.home.join("archive").join(id);
        // Loaded on its own, its change heard by no client: none has a row for it.
        let Some(session) = dir.join("meta.json").exists().then(|| Session::load(&dir, broadcast::channel(1).0).ok()).flatten() else {
            return false;
        };
        quiet_notice(&session, text);
        drop(session);
        let mut kept = marker(&dir).unwrap_or_else(|| serde_json::json!({}));
        kept["quiet"] = text.into();
        kept["quietAt"] = now_ms().into();
        let _ = std::fs::write(dir.join(ARCHIVED), serde_json::to_vec(&kept).unwrap_or_default());
        self.reindex(id);
        true
    }

    /// What's archived that was put away itself (not with its lead), newest first: its name, when, its workspace and
    /// how many workers went with it.
    pub fn archived(&self, limit: usize) -> Vec<serde_json::Value> {
        self.archive_index(|index| {
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for with in index.iter().filter_map(|a| a.with.as_deref()) {
                *counts.entry(with).or_insert(0) += 1
            }
            let mut roots: Vec<&Archived> = index.iter().filter(|a| a.with.is_none()).collect();
            roots.sort_by_key(|a| std::cmp::Reverse(a.at));
            roots
                .into_iter()
                .take(limit)
                .map(|a| {
                    serde_json::json!({"id": a.id, "task": a.task, "at": a.at, "workspace": a.workspace,
                "workers": counts.get(a.id.as_str()).copied().unwrap_or(0), "parent": a.parent, "quiet": a.quiet, "quietAt": a.quiet_at})
                })
                .collect()
        })
    }

    /// Whether `id` is put away, and no longer a task on the board.
    pub fn is_archived(&self, id: &str) -> bool {
        self.session(id).is_err() && self.archive_index(|index| index.iter().any(|a| a.id == id))
    }

    /// Every archived task as (id, name, the lead it had): for whose a task named by an agent is (Daemon::own).
    pub(crate) fn archived_leads(&self) -> Vec<(String, String, Option<String>)> {
        self.archive_index(|index| index.iter().map(|a| (a.id.clone(), a.task.clone(), a.parent.clone().or(a.with.clone()))).collect())
    }

    /// Every archived task, workers put away with their lead too: its id and name.
    pub(crate) fn archived_tasks(&self) -> Vec<(String, String)> {
        self.archive_index(|index| index.iter().map(|a| (a.id.clone(), a.task.clone())).collect())
    }

    /// The archived tasks called `name` (whatever the case).
    pub(super) fn archived_named(&self, name: &str) -> Vec<String> {
        self.archive_index(|index| index.iter().filter(|a| a.task.eq_ignore_ascii_case(name)).map(|a| a.id.clone()).collect())
    }

    /// An archived task as it was put away, read from its folder: what `zero wait` finds of it.
    pub(crate) fn archived_summary(&self, id: &str) -> Option<Conversation> {
        let dir = self.home.join("archive").join(id);
        dir.join("meta.json").exists().then(|| Session::load(&dir, self.events.clone()).ok().map(|s| s.summary()))?
    }

    /// The archive's index, read from archive.json the first time, or rebuilt from the folders when that's missing or
    /// older than the archive (a zerod that kept none put something away).
    fn archive_index<T>(&self, then: impl FnOnce(&mut Vec<Archived>) -> T) -> T {
        then(self.archive_index.lock().unwrap().get_or_insert_with(|| {
            let (file, archive) = (self.home.join(INDEX), self.home.join("archive"));
            let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
            let fresh = modified(&file).is_some_and(|kept| modified(&archive).is_none_or(|changed| kept >= changed));
            let read: Option<Vec<Archived>> = std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok());
            // One an older zerod wrote is read again: its leads came from meta.json, which has none set after the start.
            if fresh && let Some(index) = read.filter(|index| index.iter().all(|a| a.version == INDEX_VERSION)) {
                return index;
            }
            let index: Vec<Archived> =
                std::fs::read_dir(&archive).into_iter().flatten().flatten().filter_map(|e| Archived::of(&e.path())).collect();
            write_index(&self.home, &index);
            index
        }))
    }

    /// Reads one archived folder into the index again (gone, it leaves it), and keeps the index.
    fn reindex(&self, id: &str) {
        self.archive_index(|index| {
            index.retain(|a| a.id != id);
            index.extend(Archived::of(&self.home.join("archive").join(id)));
            write_index(&self.home, index);
        })
    }

    /// Stops the process of every session idle for PARK_AFTER with nothing waiting for it.
    pub(super) fn park(&self) {
        let pending = self.pending.lock().unwrap().clone();
        for session in self.sessions() {
            if session.unwanted_for().is_some_and(|unwanted| unwanted >= UNLOAD_AFTER) {
                session.unload();
            }
            if !session.is_loaded() {
                continue;
            }
            let conversation = session.summary();
            if conversation.terminal.is_some() {
                continue;
            }
            if pending.get(&conversation.id).is_some_and(|words| !words.is_empty()) {
                continue;
            }
            if session.idle_for().is_some_and(|idle| idle >= PARK_AFTER) {
                session.stop()
            }
        }
    }
}

/// When something's archived, in milliseconds, never the same twice: two put away in one millisecond still list in
/// the order they went.
fn archived_at() -> i64 {
    static LAST: AtomicI64 = AtomicI64::new(0);
    let now = now_ms();
    let mut last = LAST.load(Ordering::Relaxed);
    loop {
        let next = now.max(last + 1);
        match LAST.compare_exchange(last, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(seen) => last = seen,
        }
    }
}

/// A quiet row in a task's conversation: noted, nothing sent to its agent.
pub(super) fn quiet_notice(session: &Session, text: &str) {
    let conversation = session.summary();
    session.change(Change::Item {
        item: crate::model::Item {
            at: None,
            id: format!("following-{}", conversation.seq + 1),
            turn: conversation.turn.clone(),
            kind: ItemKind::Notice { text: text.into(), error: false },
            status: crate::model::ItemStatus::Done,
        },
    });
}

fn marker(dir: &Path) -> Option<serde_json::Value> {
    std::fs::read(dir.join(ARCHIVED)).ok().and_then(|data| serde_json::from_slice(&data).ok())
}

/// The lead an archived task went with, if it went with one.
pub(super) fn archived_with(dir: &Path) -> Option<String> {
    marker(dir).and_then(|m| m["with"].as_str().map(String::from))
}

const INDEX: &str = "archive.json";
/// What an index entry is read as: 1, its lead as it was put away (Archived::of), not as it started.
const INDEX_VERSION: u8 = 1;

/// An archived task as the index keeps it.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Archived {
    id: String,
    task: String,
    at: i64,
    workspace: Option<String>,
    parent: Option<String>,
    /// The lead it went with; none, it was put away itself.
    with: Option<String>,
    /// The last thing it heard that only confirmed its end (Daemon::settle), and when, in milliseconds.
    #[serde(default)]
    quiet: Option<String>,
    #[serde(default)]
    quiet_at: Option<i64>,
    #[serde(default)]
    version: u8,
}

impl Archived {
    fn of(dir: &Path) -> Option<Archived> {
        let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("meta.json")).ok()?).ok()?;
        let id = dir.file_name()?.to_string_lossy().to_string();
        let kept = marker(dir);
        let field = |key: &str| kept.as_ref().and_then(|m| m[key].as_str().map(String::from));
        Some(Archived {
            task: field("task").or_else(|| parked_label(dir)).unwrap_or_else(|| id.clone()),
            at: kept.as_ref().and_then(|m| m["at"].as_i64()).unwrap_or_else(|| modified_ms(dir)),
            workspace: field("workspace"),
            with: field("with"),
            quiet: field("quiet"),
            quiet_at: kept.as_ref().and_then(|m| m["quietAt"].as_i64()),
            // As it was put away: a lead set after its start (an adopt, the user's move) is in no meta.json. Put away
            // before the marker kept it, its parked summary has it.
            parent: field("parent")
                .or_else(|| parked_summary(dir).and_then(|s| s.parent))
                .or_else(|| meta["parent"].as_str().map(String::from)),
            version: INDEX_VERSION,
            id,
        })
    }
}

/// Written whole, through a file beside it: read half-written, it would be rebuilt rather than trusted.
fn write_index(home: &Path, index: &[Archived]) {
    let (file, partial) = (home.join(INDEX), home.join("archive.json.partial"));
    if std::fs::write(&partial, serde_json::to_vec(index).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&partial, &file);
    }
}

fn modified_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// An archived task's name from its parked summary (archived before archive markers were kept).
fn parked_label(dir: &Path) -> Option<String> {
    parked_summary(dir).map(|summary| crate::bridge::label(&summary))
}

fn parked_summary(dir: &Path) -> Option<Conversation> {
    let parked: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("parked.json")).ok()?).ok()?;
    serde_json::from_value(parked["summary"].clone()).ok()
}
