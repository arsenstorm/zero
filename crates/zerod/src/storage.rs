//! Settings › Storage and Worktrees: what Zero keeps on disk, by kind, and clearing a kind of what no live task needs;
//! the worktrees in the repos Zero's tasks ran in, and removing one an archived task worked in. Walked off the request
//! path: `storage` and `worktrees` answer at once with the last walk, `walking` while a new one runs.
//!
//! What a clear takes is decided again when it's asked, never from the last walk. It never takes a live task's
//! transcript, log or the files its words name, and of the snapshots (refs/zero/<task>/… in each project's own repo,
//! which every Zero on this Mac writes) only those of this zerod's archived tasks: another id may be another Zero's.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};

use crate::daemon::Daemon;

/// A walk is taken as current this long: a page opened again soon after is answered from it.
const FRESH: Duration = Duration::from_secs(30);
/// How long a walk may take: past it, sizes not reached are left out and the answer says `partial`.
const BOUND: Duration = Duration::from_secs(20);
/// An upload or a picture this new may be on its way into a message: kept.
const RECENT: Duration = Duration::from_secs(60 * 60);
/// A log of Zero's own untouched this long is an old one.
const OLD_LOG: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The kinds, in the order the page shows them.
pub const KINDS: [&str; 6] = ["transcripts", "archived", "snapshots", "uploads", "media", "logs"];

#[derive(Default, Clone)]
struct Walked {
    storage: Option<Value>,
    worktrees: Option<Value>,
    at: Option<Instant>,
    walking: bool,
    /// Something changed while a walk ran (a clear, a removal): it walks again when done.
    again: bool,
}

// ponytail: one cache per zerod home in a static, not a field of Zerod (whose constructors every test repeats).
static WALKS: Mutex<Option<HashMap<PathBuf, Walked>>> = Mutex::new(None);

fn walked(home: &Path) -> Walked {
    WALKS.lock().unwrap().get_or_insert_with(HashMap::new).get(home).cloned().unwrap_or_default()
}

fn keep(home: &Path, change: impl FnOnce(&mut Walked)) {
    change(WALKS.lock().unwrap().get_or_insert_with(HashMap::new).entry(home.to_path_buf()).or_default())
}

/// The last walk of what Zero keeps, and a new one started when it's older than FRESH (or `again`, after a change).
pub fn storage(daemon: &Daemon, again: bool) -> Value {
    let now = walk(daemon, again);
    let mut answer = now.storage.unwrap_or_else(|| json!({"kinds": []}));
    answer["walking"] = json!(now.walking);
    answer
}

/// The last walk's worktrees, as `storage`.
pub fn worktrees(daemon: &Daemon) -> Value {
    let now = walk(daemon, false);
    let mut answer = now.worktrees.unwrap_or_else(|| json!({"worktrees": []}));
    answer["walking"] = json!(now.walking);
    answer
}

fn walk(daemon: &Daemon, again: bool) -> Walked {
    let home = daemon.home().to_path_buf();
    let now = walked(&home);
    let stale = again || now.at.is_none_or(|at| at.elapsed() > FRESH);
    if stale && now.walking {
        keep(&home, |w| w.again |= again);
    } else if stale {
        keep(&home, |w| w.walking = true);
        let live = Live::of(daemon);
        tokio::task::spawn_blocking(move || {
            loop {
                keep(&home, |w| w.again = false);
                let mut place = Place::new(&home, Live(live.0.clone()));
                let storage = place.survey();
                let worktrees = place.worktrees(true).iter().map(Tree::json).collect::<Vec<_>>();
                let worktrees = json!({"worktrees": worktrees, "walkedAt": now_ms(), "partial": place.partial});
                let mut done = true;
                keep(&home, |w| {
                    done = !w.again;
                    *w = Walked {
                        storage: Some(storage),
                        worktrees: Some(worktrees),
                        at: Some(Instant::now()),
                        walking: !done,
                        again: false,
                    };
                });
                if done {
                    break;
                }
            }
        });
    }
    walked(daemon.home())
}

/// Removes the worktree at `path`, as it is now: only one an archived task of this Zero's worked in and no live task
/// does; with work only it has (uncommitted, or commits no other branch, tag or remote has), only with `force`. Its
/// branch, and so its commits, stay.
pub async fn remove(daemon: &Daemon, path: &str, force: bool) -> Result<Value, String> {
    let (home, live, path) = (daemon.home().to_path_buf(), Live::of(daemon), PathBuf::from(path));
    let removed = tokio::task::spawn_blocking(move || {
        let path = std::fs::canonicalize(&path).map_err(|_| NOT_ONE.to_string())?;
        let tree = Place::new(&home, live).worktrees(false).into_iter().find(|t| t.path == path).ok_or(NOT_ONE)?;
        if !tree.removable {
            return Err(tree.why.unwrap_or(NOT_ONE).to_string());
        }
        if tree.force && !force {
            return Err(tree.why.unwrap_or(NOT_ONE).to_string());
        }
        let mut args = vec!["worktree", "remove"];
        if tree.dirty {
            args.push("--force")
        }
        let target = tree.path.to_string_lossy().into_owned();
        args.extend(["--", &target]);
        git(&tree.project, &args).ok_or("Git could not remove the worktree")?;
        Ok(json!({"removed": target, "branch": tree.branch}))
    })
    .await
    .map_err(|e| e.to_string())??;
    storage(daemon, true);
    Ok(removed)
}

const NOT_ONE: &str = "This folder is not a worktree that this Zero's tasks used";
const NO_TASK: &str = "No task of this Zero used it, and another app or person can use it";
const LIVE: &str = "An active task uses it";
const FORCE: &str = "It has changes that are not committed or not pushed";
const UNKNOWN: &str = "Zero cannot tell if it has commits that are not pushed";

/// A worktree as the page lists it.
struct Tree {
    path: PathBuf,
    project: PathBuf,
    branch: Option<String>,
    tasks: Vec<Value>,
    size: Option<u64>,
    dirty: bool,
    /// None when git couldn't count them.
    unpushed: Option<u64>,
    removable: bool,
    force: bool,
    why: Option<&'static str>,
}

impl Tree {
    fn json(&self) -> Value {
        json!({
            "path": self.path, "project": self.project, "branch": self.branch, "tasks": self.tasks, "size": self.size,
            "dirty": self.dirty, "unpushed": self.unpushed, "removable": self.removable, "force": self.force, "why": self.why,
        })
    }
}

/// Clears `kind` of what no live task needs, as it is now: what went, and what was kept and why.
pub async fn clear(daemon: &Daemon, kind: &str) -> Result<Value, String> {
    if !KINDS.contains(&kind) {
        return Err(format!("There is no storage kind {kind:?}"));
    }
    let (home, live, kind) = (daemon.home().to_path_buf(), Live::of(daemon), kind.to_string());
    let cleared = tokio::task::spawn_blocking(move || Place::new(&home, live).clear(&kind)).await.map_err(|e| e.to_string())??;
    storage(daemon, true);
    Ok(cleared)
}

/// The live tasks, as a walk needs them: their ids and folders.
struct Live(Vec<(String, String)>);

impl Live {
    fn of(daemon: &Daemon) -> Live {
        Live(daemon.list().into_iter().map(|c| (c.id, c.cwd)).collect())
    }
}

/// `folder` is `tree` or in it, both as real paths (a /var folder is /private/var's): never a prefix of a longer name.
fn within(folder: &str, tree: &Path) -> bool {
    std::fs::canonicalize(folder).is_ok_and(|folder| folder.starts_with(tree))
}

#[derive(Default, Clone, Copy)]
struct Tally {
    count: u64,
    size: u64,
}

impl Tally {
    fn add(&mut self, size: u64) {
        self.count += 1;
        self.size += size;
    }

    fn json(self, sized: bool) -> Value {
        json!({"count": self.count, "size": sized.then_some(self.size)})
    }
}

/// What a clear of a kind would take: files, or refs in a repo's git folder.
enum Target {
    File(PathBuf),
    Ref(PathBuf, String),
}

/// One kind as it is now: all of it, what a clear takes, what it keeps and why.
struct Kind {
    name: &'static str,
    all: Tally,
    takes: Option<(Tally, Vec<Target>)>,
    keeps: Tally,
    why: &'static str,
    /// Whether sizes are known (a snapshot's isn't: its objects are shared with the repo's).
    sized: bool,
    loses: Option<&'static str>,
}

impl Kind {
    fn json(&self) -> Value {
        json!({
            "kind": self.name,
            "count": self.all.count,
            "size": self.sized.then_some(self.all.size),
            "clear": self.takes.as_ref().map(|(tally, _)| {
                let mut clear = tally.json(self.sized);
                if let Some(loses) = self.loses { clear["loses"] = json!(loses) }
                clear
            }),
            "keeps": {"count": self.keeps.count, "size": self.sized.then_some(self.keeps.size), "why": self.why},
        })
    }
}

/// Zerod's home and what's live in it, for one walk.
struct Place {
    home: PathBuf,
    live: Live,
    archived: BTreeMap<String, String>,
    until: Instant,
    partial: bool,
}

impl Place {
    fn new(home: &Path, live: Live) -> Place {
        // This zerod's archived tasks and the folders they started in.
        let archived = dirs(&home.join("archive"))
            .into_iter()
            .filter_map(|dir| {
                let meta: Value = serde_json::from_slice(&std::fs::read(dir.join("meta.json")).ok()?).ok()?;
                Some((name(&dir), meta["cwd"].as_str().unwrap_or_default().to_string()))
            })
            .collect();
        Place { home: home.to_path_buf(), live, archived, until: Instant::now() + BOUND, partial: false }
    }

    /// The linked worktrees of every repo a task of this zerod's (live or archived) ran in, the main checkouts aside.
    fn worktrees(&mut self, sized: bool) -> Vec<Tree> {
        let folders = self.live.0.iter().map(|(_, cwd)| cwd).chain(self.archived.values());
        let gits: BTreeSet<PathBuf> = folders.filter_map(|cwd| common_dir(Path::new(cwd))).collect();
        let mut trees = vec![];
        for git_dir in gits {
            let listed = git(&git_dir, &["--git-dir", &git_dir.to_string_lossy(), "worktree", "list", "--porcelain"]).unwrap_or_default();
            let mut entries = listed.split("\n\n").filter(|e| !e.trim().is_empty());
            let Some(project) = entries.next().and_then(|main| main.lines().next()?.strip_prefix("worktree ")).map(PathBuf::from) else {
                continue;
            };
            let project = std::fs::canonicalize(&project).unwrap_or(project);
            for entry in entries {
                let field = |key: &str| entry.lines().find_map(|l| l.strip_prefix(key)).map(String::from);
                let Some(path) = field("worktree ").and_then(|p| std::fs::canonicalize(p).ok()) else { continue };
                if entry.lines().any(|l| l == "bare") {
                    continue;
                }
                trees.push(self.tree(path, project.clone(), field("branch refs/heads/"), sized));
            }
        }
        trees
    }

    fn tree(&mut self, path: PathBuf, project: PathBuf, branch: Option<String>, sized: bool) -> Tree {
        let live: Vec<Value> =
            self.live.0.iter().filter(|(_, cwd)| within(cwd, &path)).map(|(id, _)| json!({"id": id, "state": "live"})).collect();
        let archived = self.archived.iter().filter(|(_, cwd)| within(cwd, &path)).map(|(id, _)| json!({"id": id, "state": "archived"}));
        let tasks: Vec<Value> = live.iter().cloned().chain(archived).collect();
        let dirty = git(&path, &["status", "--porcelain"]).is_none_or(|s| !s.is_empty());
        // Commits only it has: on no other branch, tag or remote.
        let mut ahead = vec!["rev-list", "--count", "HEAD", "--not"];
        // --exclude before --branches names a branch without refs/heads/ (git's rule).
        let own = branch.as_ref().map(|b| format!("--exclude={b}"));
        ahead.extend(own.as_deref());
        ahead.extend(["--branches", "--remotes", "--tags"]);
        let unpushed = git(&path, &ahead).and_then(|n| n.parse().ok());
        let force = dirty || unpushed != Some(0);
        let (removable, why) = match (live.is_empty(), tasks.is_empty()) {
            (false, _) => (false, Some(LIVE)),
            (true, true) => (false, Some(NO_TASK)),
            (true, false) if !dirty && unpushed.is_none() => (true, Some(UNKNOWN)),
            (true, false) => (true, force.then_some(FORCE)),
        };
        let size = sized.then(|| self.size(&path));
        Tree { path, project, branch, tasks, size, dirty, unpushed, removable, force, why }
    }

    fn survey(&mut self) -> Value {
        let kinds: Vec<Value> = KINDS.iter().map(|kind| self.kind(kind).json()).collect();
        json!({"kinds": kinds, "walkedAt": now_ms(), "partial": self.partial})
    }

    fn clear(&mut self, kind: &str) -> Result<Value, String> {
        let kind = self.kind(kind);
        let Some((_, targets)) = kind.takes else {
            return Err(format!("Zero does not clear {} here: {}", kind.name, kind.why));
        };
        let mut gone = Tally::default();
        let mut refs: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
        for target in targets {
            match target {
                // A file, never through a link: what's listed is the link, so the link goes.
                Target::File(path) => {
                    let size = std::fs::symlink_metadata(&path).map(|m| m.len()).unwrap_or(0);
                    if std::fs::remove_file(&path).is_ok() {
                        gone.add(size)
                    }
                }
                Target::Ref(git, name) => refs.entry(git).or_default().push(name),
            }
        }
        for (git, names) in refs {
            let lines: String = names.iter().map(|name| format!("delete {name}\n")).collect();
            if git_input(&git, &["update-ref", "--stdin"], &lines) {
                names.iter().for_each(|_| gone.add(0));
            }
        }
        Ok(json!({"kind": kind.name, "cleared": gone.json(kind.sized), "kept": {"count": kind.keeps.count, "why": kind.why}}))
    }

    fn kind(&mut self, kind: &str) -> Kind {
        let live: BTreeSet<String> = self.live.0.iter().map(|(id, _)| id.clone()).collect();
        match kind {
            "transcripts" => {
                let mut all = Tally::default();
                for dir in dirs(&self.home.join("sessions")) {
                    all.add(self.size(&dir))
                }
                Kind { name: "transcripts", all, takes: None, keeps: all, why: "Active tasks use them", sized: true, loses: None }
            }
            "archived" => {
                let mut all = Tally::default();
                for dir in dirs(&self.home.join("archive")) {
                    all.add(self.size(&dir))
                }
                let why = "You delete an archived task from the archive";
                Kind { name: "archived", all, takes: None, keeps: all, why, sized: true, loses: None }
            }
            "snapshots" => self.snapshots(&live),
            "uploads" => {
                let files = files_in(&crate::device_ops::uploads(self.home.parent().unwrap_or(&self.home)), &["parts"]);
                self.named(files, "uploads")
            }
            "media" => self.named(files_in(&self.home.join("media"), &[]), "media"),
            _ => self.logs(&live),
        }
    }

    /// refs/zero/<task>/… in the repos this zerod's tasks ran in: a live task's rewind with them, this zerod's archived
    /// tasks' cleared, any other id's kept (another Zero on this Mac writes there too).
    fn snapshots(&self, live: &BTreeSet<String>) -> Kind {
        let folders = self.live.0.iter().map(|(_, cwd)| cwd).chain(self.archived.values());
        let gits: BTreeSet<PathBuf> = folders.filter_map(|cwd| common_dir(Path::new(cwd))).collect();
        let (mut all, mut keeps, mut takes, mut targets) = (Tally::default(), Tally::default(), Tally::default(), vec![]);
        for git in gits {
            for name in zero_refs(&git) {
                let task = name.trim_start_matches("refs/zero/").split('/').next().unwrap_or_default().to_string();
                all.add(0);
                if !live.contains(&task) && self.archived.contains_key(&task) {
                    takes.add(0);
                    targets.push(Target::Ref(git.clone(), name));
                } else {
                    keeps.add(0);
                }
            }
        }
        Kind {
            name: "snapshots",
            all,
            takes: Some((takes, targets)),
            keeps,
            why: "Active tasks rewind with them, or another Zero on this machine made them",
            sized: false,
            loses: Some("Archived tasks cannot rewind after git cleans the project, by default after two weeks"),
        }
    }

    /// Files a clear takes unless a live task's words name them (its transcript, or words waiting to go) or they are
    /// from the last hour.
    fn named(&mut self, files: Vec<PathBuf>, name: &'static str) -> Kind {
        let words = self.live_words();
        let (mut all, mut keeps, mut takes, mut targets) = (Tally::default(), Tally::default(), Tally::default(), vec![]);
        for file in files {
            let Ok(meta) = std::fs::symlink_metadata(&file) else { continue };
            all.add(meta.len());
            let file_name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let named = words.iter().any(|w| w.contains(&file_name));
            if named || age(&meta) < RECENT {
                keeps.add(meta.len());
            } else {
                takes.add(meta.len());
                targets.push(Target::File(file));
            }
        }
        let why = "An active task uses them, or they are less than one hour old";
        let loses = Some("Archived tasks lose these pictures and files");
        Kind { name, all, takes: Some((takes, targets)), keeps, why, sized: true, loses }
    }

    /// Tasks' stderr.log (a live task's is held open: kept) and Zero's own logs in its home (kept for a week).
    fn logs(&mut self, live: &BTreeSet<String>) -> Kind {
        let (mut all, mut keeps, mut takes, mut targets) = (Tally::default(), Tally::default(), Tally::default(), vec![]);
        let tasks = dirs(&self.home.join("sessions")).into_iter().chain(dirs(&self.home.join("archive")));
        let logs = tasks.map(|dir| (live.contains(&name(&dir)), dir.join("stderr.log")));
        let own = std::fs::read_dir(&self.home).into_iter().flatten().flatten().map(|e| e.path());
        let own = own.filter(|f| f.extension().is_some_and(|e| e == "log") && f.symlink_metadata().is_ok_and(|m| m.is_file()));
        for (held, file) in logs.chain(own.map(|f| (false, f))) {
            let Ok(meta) = std::fs::symlink_metadata(&file) else { continue };
            all.add(meta.len());
            let task = file.file_name().is_some_and(|n| n == "stderr.log");
            if held || (!task && age(&meta) < OLD_LOG) {
                keeps.add(meta.len());
            } else {
                takes.add(meta.len());
                targets.push(Target::File(file));
            }
        }
        let why = "Active tasks write them, or Zero wrote them in the last week";
        Kind { name: "logs", all, takes: Some((takes, targets)), keeps, why, sized: true, loses: None }
    }

    /// Every live task's transcript and waiting words, read once per walk.
    fn live_words(&self) -> Vec<String> {
        let sessions = self.home.join("sessions");
        let files =
            self.live.0.iter().flat_map(|(id, _)| [sessions.join(id).join("transcript.jsonl"), sessions.join(id).join("pending.json")]);
        files.filter_map(|file| std::fs::read_to_string(file).ok()).collect()
    }

    /// A folder's size, its links not followed; past the walk's bound what's left isn't counted.
    fn size(&mut self, dir: &Path) -> u64 {
        let mut total = 0;
        let mut stack = vec![dir.to_path_buf()];
        while let Some(dir) = stack.pop() {
            if Instant::now() > self.until {
                self.partial = true;
                break;
            }
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let Ok(meta) = entry.path().symlink_metadata() else { continue };
                if meta.is_dir() { stack.push(entry.path()) } else { total += meta.len() }
            }
        }
        total
    }
}

fn dirs(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    entries.filter(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir())).collect()
}

/// The files under `folder`, but not under the subfolders named in `skip`; links listed, not followed.
fn files_in(folder: &Path, skip: &[&str]) -> Vec<PathBuf> {
    let mut files = vec![];
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = path.symlink_metadata() else { continue };
            let skipped = dir == folder && skip.iter().any(|s| path.file_name().is_some_and(|n| n == *s));
            match meta.is_dir() {
                true if !skipped => stack.push(path),
                true => {}
                false => files.push(path),
            }
        }
    }
    files
}

/// git on a repo's own folder, never taking a lock a read doesn't need (the user's git may be running there too).
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let mut all = vec!["--no-optional-locks"];
    all.extend(args);
    let out = crate::git::on_task_tree(dir, &all).stdin(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

fn git_input(git_dir: &Path, args: &[&str], input: &str) -> bool {
    use std::io::Write;
    let git_dir_named = git_dir.to_string_lossy();
    let mut all = vec!["--git-dir", &*git_dir_named];
    all.extend(args);
    let child = crate::git::on_task_tree(git_dir, &all)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    let wrote = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(input.as_bytes()).is_ok());
    child.wait().is_ok_and(|status| status.success()) && wrote
}

/// The git folder every worktree of a folder's repo shares, as its real path: one repo, counted once.
fn common_dir(folder: &Path) -> Option<PathBuf> {
    let dir = git(folder, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    std::fs::canonicalize(dir).ok()
}

/// Zero's snapshot refs in a repo.
fn zero_refs(git_dir: &Path) -> Vec<String> {
    let refs = git(git_dir, &["--git-dir", &git_dir.to_string_lossy(), "for-each-ref", "--format=%(refname)", "refs/zero/"]);
    refs.unwrap_or_default().lines().map(String::from).collect()
}

fn name(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn age(meta: &std::fs::Metadata) -> Duration {
    meta.modified().ok().and_then(|m| SystemTime::now().duration_since(m).ok()).unwrap_or_default()
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
