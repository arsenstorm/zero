//! A task's folder as it was when each message of yours went to the agent, so a rewind can bring it back. Kept with git:
//! the folder's files (ignored ones aside) as a commit under refs/zero/, made through a copy of the index, so the
//! user's index, HEAD and files are never touched by taking one. Restoring writes back only the files that differ
//! (and removes those made since), after keeping the folder as it was then, so a restore can be undone too.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// How a folder differs from a snapshot: what a restore would undo, in all and file by file.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct Diff {
    pub files: usize,
    pub insertions: usize,
    pub deletions: usize,
    pub changes: Vec<Changed>,
}

/// One file of a Diff: its path in the repository and its lines added and removed (none for a binary file).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Changed {
    pub path: String,
    pub insertions: usize,
    pub deletions: usize,
}

/// Folders whose snapshots wait until they're let go (`hold`): for a test to keep a task's first turn from beginning.
static HELD: (std::sync::Mutex<Vec<PathBuf>>, std::sync::Condvar) = (std::sync::Mutex::new(Vec::new()), std::sync::Condvar::new());

/// Holds every snapshot of `cwd` until dropped.
pub struct Held(PathBuf);

pub fn hold(cwd: &Path) -> Held {
    HELD.0.lock().unwrap().push(cwd.to_path_buf());
    Held(cwd.to_path_buf())
}

impl Drop for Held {
    fn drop(&mut self) {
        HELD.0.lock().unwrap().retain(|held| *held != self.0);
        HELD.1.notify_all();
    }
}

/// The folder kept as a commit under `refs/zero/<name>`; None outside git, or if git fails.
pub fn take(cwd: &Path, name: &str) -> Option<String> {
    drop(HELD.1.wait_while(HELD.0.lock().unwrap(), |held| held.iter().any(|h| h == cwd)).unwrap());
    let kept = (|| {
        let top = top(cwd)?;
        let tree = tree(cwd, &top)?;
        let head = git(&top, &["rev-parse", "--verify", "-q", "HEAD"]);
        let mut args = vec!["commit-tree", tree.as_str(), "-m", "Zero: the folder before a message"];
        if let Some(head) = &head {
            args.extend(["-p", head.as_str()])
        }
        let commit = git_as_zero(&top, &args)?;
        git(&top, &["update-ref", &format!("refs/zero/{name}"), &commit])?;
        Some(commit)
    })();
    // Never quietly: a repository whose snapshot wasn't made has no Rewind point for this message, and the log says so.
    if kept.is_none() && cwd.ancestors().any(|folder| folder.join(".git").exists()) {
        eprintln!("zerod: no snapshot of {} was made ({name}): git failed there, so Rewind has no files for this message", cwd.display());
    }
    kept
}

/// What changed in the folder since the snapshot.
pub fn preview(cwd: &Path, snapshot: &str) -> Option<Diff> {
    let top = top(cwd)?;
    let now = tree(cwd, &top)?;
    diff(&top, snapshot, &now)
}

/// The folder back as it was at the snapshot: changed and deleted files written back, files made since removed. The
/// folder as it was just before is kept first, as `refs/zero/<point>`.
pub fn restore(cwd: &Path, snapshot: &str, point: &str) -> Result<Diff, String> {
    let top = top(cwd).ok_or("The task's folder isn't in git")?;
    let now = take(cwd, point).ok_or("Couldn't keep the folder as it is before restoring it")?;
    let changed = diff(&top, snapshot, &now).ok_or("Couldn't compare the folder with its snapshot")?;
    let names = git(&top, &["diff", "--name-status", "--no-renames", "-z", snapshot, &now]).unwrap_or_default();
    let mut back: Vec<String> = vec![];
    let mut fields = names.split('\0').filter(|f| !f.is_empty());
    while let (Some(status), Some(path)) = (fields.next(), fields.next()) {
        if status == "A" {
            let _ = std::fs::remove_file(top.join(path));
        } else {
            back.push(path.to_string());
        }
    }
    if !back.is_empty() {
        // Paths on stdin, so however many there are fits.
        let mut child = crate::git::on_task_tree(
            &top,
            &["restore", &format!("--source={snapshot}"), "--worktree", "--pathspec-from-file=-", "--pathspec-file-nul"],
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(back.join("\0").as_bytes());
        }
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!("git couldn't restore the files: {}", String::from_utf8_lossy(&output.stderr).trim()));
        }
    }
    Ok(changed)
}

/// The repository's top folder, if `cwd` is in one.
fn top(cwd: &Path) -> Option<PathBuf> {
    git(cwd, &["rev-parse", "--show-toplevel"]).map(PathBuf::from)
}

/// The folder's files now, as a tree: written through a copy of the index (its cached file stats spare re-reading
/// files that haven't changed), so the real one is left as it is.
pub(crate) fn tree(cwd: &Path, top: &Path) -> Option<String> {
    let index = git(cwd, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?;
    // One copy each, however many are taken at once: the clock alone (microseconds on macOS) gave two the same file.
    static COPIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let copy = std::env::temp_dir().join(format!(
        "zero-index-{}-{}",
        std::process::id(),
        COPIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if std::fs::copy(&index, &copy).is_err() {
        let _ = std::fs::remove_file(&copy);
    }
    let with = |args: &[&str]| run(crate::git::on_task_tree(top, args).env("GIT_INDEX_FILE", &copy));
    let tree = with(&["add", "-A"]).and_then(|_| with(&["write-tree"]));
    let _ = std::fs::remove_file(&copy);
    tree
}

fn diff(top: &Path, from: &str, to: &str) -> Option<Diff> {
    // Paths as they are, not escaped: they are shown.
    let numbers = git(top, &["-c", "core.quotePath=false", "diff", "--numstat", "--no-renames", from, to])?;
    Some(numbers.lines().fold(Diff::default(), |mut total, line| {
        let mut parts = line.splitn(3, '\t');
        // Binary files count as changed, with no lines.
        let insertions = parts.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        let deletions = parts.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        total.insertions += insertions;
        total.deletions += deletions;
        total.files += 1;
        total.changes.push(Changed { path: parts.next().unwrap_or_default().to_string(), insertions, deletions });
        total
    }))
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    run(&mut crate::git::on_task_tree(dir, args))
}

/// A commit Zero makes, as Zero: the user's git may have no name set, and these aren't the user's commits.
fn git_as_zero(dir: &Path, args: &[&str]) -> Option<String> {
    run(crate::git::on_task_tree(dir, args)
        .env("GIT_AUTHOR_NAME", "Zero")
        .env("GIT_AUTHOR_EMAIL", "zero@localhost")
        .env("GIT_COMMITTER_NAME", "Zero")
        .env("GIT_COMMITTER_EMAIL", "zero@localhost"))
}

fn run(command: &mut Command) -> Option<String> {
    let output = command.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string())
}
