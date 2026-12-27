//! Workspaces: the user's work split by who it's for (personal projects, a company). Each is a name and a glyph for the
//! sidebar; a task belongs to the workspace it was started in (or moved to), else to Zero, the workspace that is always
//! there. A worker is its lead's. Switching workspaces
//! in the app changes what is shown, nothing about what runs: zerod runs every workspace's sessions alike.
//! Kept in workspaces.json in zerod's home, a projection of the state every paired machine shares (shared.rs): each
//! workspace's record, their order and each one's Manual sort, one key each.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::shared::Shared;

/// The workspace that is always there, and the one a task is in when nothing says otherwise.
pub const DEFAULT: &str = "zero";

/// The shared keys: `workspace/<id>` its record (no tasks), `workspace-tasks/<id>` its Manual sort with every id as
/// the other machines know it (`<id>@<machine>`), and the order.
const RECORD: &str = "workspace/";
const TASKS: &str = "workspace-tasks/";
const ORDER: &str = "workspaces/order";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    /// A Nucleo icon's name, or an emoji.
    #[serde(default)]
    pub glyph: String,
    /// A colour's name ("teal"), or "" for none.
    #[serde(default)]
    pub color: String,
    /// Its tasks' agents follow the answer rules (adapter::ANSWERS); unset, as Settings say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_answers: Option<bool>,
    /// Its tasks in the user's own order (the sidebar's Manual sort, `arrange`), its leads and each one's workers in one
    /// list; empty until they arrange them. A task not in it is new since: the page shows a lead on top, a worker last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<String>,
}

impl Workspace {
    fn zero() -> Workspace {
        Workspace {
            id: DEFAULT.into(),
            name: "Zero".into(),
            glyph: String::new(),
            color: String::new(),
            plain_answers: None,
            tasks: vec![],
        }
    }
}

pub struct Workspaces {
    file: PathBuf,
    list: Mutex<Vec<Workspace>>,
    shared: Arc<Shared>,
}

fn record(workspace: &Workspace) -> Value {
    json!(Workspace { tasks: vec![], ..workspace.clone() })
}

/// A Manual sort as every machine knows it: this machine's own tasks suffixed with its short id, `here`.
fn global(tasks: &[String], here: &str) -> Vec<String> {
    tasks.iter().map(|t| if t.contains('@') { t.clone() } else { format!("{t}@{here}") }).collect()
}

/// And back: this machine's own as their bare ids.
fn local(tasks: Vec<String>, here: &str) -> Vec<String> {
    let mine = format!("@{here}");
    tasks.into_iter().map(|t| t.strip_suffix(&mine).map(str::to_string).unwrap_or(t)).collect()
}

impl Workspaces {
    pub fn open(home: &Path) -> Workspaces {
        Workspaces::open_with(home, Arc::new(Shared::open(home)))
    }

    pub fn open_with(home: &Path, shared: Arc<Shared>) -> Workspaces {
        let file = home.join("workspaces.json");
        let mut list: Vec<Workspace> = std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        if !list.iter().any(|w| w.id == DEFAULT) {
            list.insert(0, Workspace::zero())
        }
        let workspaces = Workspaces { file, list: Mutex::new(list), shared };
        workspaces.import(None);
        workspaces
    }

    /// What this machine's file holds that the shared state never had (the first sync's union, an older build's new
    /// workspace) written into it, then the file made its projection again. Only keys never written: a key the state
    /// has, deleted or changed elsewhere, is never stamped again from a file that may be behind it. A Manual sort
    /// waits for `here`, this machine's short id.
    pub fn import(&self, here: Option<&str>) {
        for workspace in self.list() {
            let key = format!("{RECORD}{}", workspace.id);
            if !self.shared.knows(&key) {
                let _ = self.shared.write(&key, Some(record(&workspace)));
            }
            let tasks = format!("{TASKS}{}", workspace.id);
            if let Some(here) = here
                && !workspace.tasks.is_empty()
                && !self.shared.knows(&tasks)
            {
                let _ = self.shared.write(&tasks, Some(json!(global(&workspace.tasks, here))));
            }
        }
        if !self.shared.knows(ORDER) {
            let _ = self.shared.write(ORDER, Some(json!(self.list().iter().map(|w| &w.id).collect::<Vec<_>>())));
        }
        self.project(here);
    }

    /// The file made what the shared state says: the workspaces in its order (any it leaves out after, by id), each
    /// one's Manual sort as this machine names its tasks. Zero always there.
    pub fn project(&self, here: Option<&str>) {
        let mut records: Vec<Workspace> =
            self.shared.under(RECORD).into_iter().filter_map(|(_, value, _)| serde_json::from_value(value).ok()).collect();
        records.sort_by(|a, b| a.id.cmp(&b.id));
        let order: Vec<String> = self.shared.get(ORDER).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        let mut projected = vec![];
        for id in order {
            if let Some(i) = records.iter().position(|w| w.id == id) {
                projected.push(records.remove(i))
            }
        }
        projected.extend(records);
        if !projected.iter().any(|w| w.id == DEFAULT) {
            projected.insert(0, Workspace::zero())
        }
        let mut list = self.list.lock().unwrap();
        for workspace in projected.iter_mut() {
            let shared = here.and_then(|here| {
                let tasks = self.shared.get(&format!("{TASKS}{}", workspace.id))?;
                Some(local(serde_json::from_value(tasks).ok()?, here))
            });
            let kept = || list.iter().find(|w| w.id == workspace.id).map(|w| w.tasks.clone()).unwrap_or_default();
            workspace.tasks = shared.unwrap_or_else(kept);
        }
        if *list != projected && self.keep(&projected).is_ok() {
            *list = projected
        }
    }

    fn share_order(&self, list: &[Workspace]) -> Result<(), String> {
        self.shared.write(ORDER, Some(json!(list.iter().map(|w| &w.id).collect::<Vec<_>>())))
    }

    /// In the user's order: Zero first and the others as made, until they're put in another.
    pub fn list(&self) -> Vec<Workspace> {
        self.list.lock().unwrap().clone()
    }

    /// Adds a workspace (no id: one from its name), or changes the one with its id. Zero keeps its name.
    pub fn save(&self, workspace: Workspace) -> Result<Workspace, String> {
        self.save_as(workspace, false)
    }

    /// The same; `new`, the caller's id is for a workspace not yet there (a-z, 0-9 and -, as zerod's own), refused if
    /// taken rather than saved over.
    pub fn save_as(&self, mut workspace: Workspace, new: bool) -> Result<Workspace, String> {
        let ours = (1..=64).contains(&workspace.id.len()) && workspace.id.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'));
        if new && !ours {
            return Err("Not an id zerod makes: 1 to 64 of a-z, 0-9 and -".into());
        }
        workspace.name = workspace.name.trim().to_string();
        if workspace.name.is_empty() {
            return Err("A workspace needs a name".into());
        }
        let mut list = self.list.lock().unwrap();
        if new && (workspace.id == DEFAULT || list.iter().any(|w| w.id == workspace.id)) {
            return Err(crate::ID_TAKEN.into());
        }
        if workspace.id.is_empty() {
            let base: String = workspace
                .name
                .to_lowercase()
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '-' })
                .collect::<String>()
                .trim_matches('-')
                .to_string();
            let base = if base.is_empty() { "workspace".to_string() } else { base };
            let mut id = base.clone();
            let mut n = 2;
            while list.iter().any(|w| w.id == id) {
                id = format!("{base}-{n}");
                n += 1;
            }
            workspace.id = id;
        }
        if workspace.id == DEFAULT {
            workspace.name = "Zero".into()
        }
        let added = match list.iter_mut().position(|w| w.id == workspace.id) {
            // Its tasks' order is `arrange`'s alone: a save (its name, its glyph) keeps it, whatever the page sent.
            Some(i) => {
                workspace.tasks = std::mem::take(&mut list[i].tasks);
                list[i] = workspace.clone();
                false
            }
            None => {
                workspace.tasks = vec![];
                list.push(workspace.clone());
                true
            }
        };
        self.keep(&list)?;
        self.shared.write(&format!("{RECORD}{}", workspace.id), Some(record(&workspace)))?;
        if added {
            self.share_order(&list)?;
        }
        Ok(workspace)
    }

    /// Puts them in the user's order, Zero included: those named first, as named (an id that isn't one passed over),
    /// then any left out, as they were.
    pub fn reorder(&self, order: &[String]) -> Result<Vec<Workspace>, String> {
        let mut list = self.list.lock().unwrap();
        let mut ordered: Vec<Workspace> = Vec::new();
        for id in order {
            if !ordered.iter().any(|w| &w.id == id)
                && let Some(w) = list.iter().find(|w| &w.id == id)
            {
                ordered.push(w.clone())
            }
        }
        let rest: Vec<Workspace> = list.iter().filter(|w| !ordered.iter().any(|o| o.id == w.id)).cloned().collect();
        ordered.extend(rest);
        self.keep(&ordered)?;
        *list = ordered.clone();
        self.share_order(&ordered)?;
        Ok(ordered)
    }

    /// A workspace's tasks in the user's order, replaced whole by `tasks` (each once, as given), and shared once this
    /// machine has its short id, `here`, to name its own tasks to the others by (`import` shares it then).
    pub fn arrange(&self, id: &str, tasks: Vec<String>, here: Option<&str>) -> Result<(), String> {
        let mut list = self.list.lock().unwrap();
        let mut arranged = list.clone();
        let workspace = arranged.iter_mut().find(|w| w.id == id).ok_or_else(|| format!("No workspace {id}"))?;
        workspace.tasks = vec![];
        for task in tasks {
            if !workspace.tasks.contains(&task) {
                workspace.tasks.push(task)
            }
        }
        self.keep(&arranged)?;
        let tasks = arranged.iter().find(|w| w.id == id).map(|w| w.tasks.clone()).unwrap_or_default();
        *list = arranged;
        match here {
            Some(here) => self.shared.write(&format!("{TASKS}{id}"), Some(json!(global(&tasks, here)))),
            None => Ok(()),
        }
    }

    /// Removes a workspace; its tasks are Zero's again (they keep no record of it). Zero stays.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        if id == DEFAULT {
            return Err("Zero is always there".into());
        }
        let mut list = self.list.lock().unwrap();
        let before = list.len();
        list.retain(|w| w.id != id);
        if list.len() == before {
            return Err(format!("No workspace {id}"));
        }
        self.keep(&list)?;
        self.shared.write(&format!("{RECORD}{id}"), None)
    }

    pub fn exists(&self, id: &str) -> bool {
        self.list.lock().unwrap().iter().any(|w| w.id == id)
    }

    /// A workspace's id from its id or its name (case aside); else what there is, to say so.
    pub fn find(&self, id_or_name: &str) -> Result<String, String> {
        let list = self.list.lock().unwrap();
        let wanted = id_or_name.trim();
        match list.iter().find(|w| w.id == wanted || w.name.eq_ignore_ascii_case(wanted)) {
            Some(found) => Ok(found.id.clone()),
            None => Err(format!("No workspace {wanted}: {}", list.iter().map(|w| w.name.as_str()).collect::<Vec<_>>().join(", "))),
        }
    }

    /// Which workspace a task is in: the one it was put in, if that still exists; else Zero.
    pub fn of(&self, placed: Option<&str>) -> String {
        match placed {
            Some(id) if self.list.lock().unwrap().iter().any(|w| w.id == id) => id.to_string(),
            _ => DEFAULT.into(),
        }
    }

    fn keep(&self, list: &[Workspace]) -> Result<(), String> {
        std::fs::write(&self.file, serde_json::to_vec(list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }
}
