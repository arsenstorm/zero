//! A task opened in the user's own terminal app, on its CLI's own resume (`claude --resume`, `codex resume`,
//! `opencode --session`), and back to Zero once that CLI exits.

use super::*;
use crate::model::{Item, ItemStatus};

/// Opens a script in the user's terminal app (its name, or an .app's path).
pub type Opener = Arc<dyn Fn(&str, &Path) -> Result<(), String> + Send + Sync>;

/// The script in a new window of `app`: Terminal and iTerm run a .command file they're given (`open -a`). Ghostty asks
/// before running one given that way, so it's given the script as its command instead, in a window of its own that
/// quits once the script ends.
pub(super) fn open_app() -> Opener {
    Arc::new(|app, script| {
        let args = open_args(app, script);
        let opened = std::process::Command::new("/usr/bin/open")
            .args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("Couldn't open {app}: {e}"))?;
        if opened.success() { Ok(()) } else { Err(format!("Couldn't open {app}")) }
    })
}

/// `open`'s arguments for running `script` in `app` (its name, or an .app's path).
pub fn open_args(app: &str, script: &Path) -> Vec<String> {
    let script = script.to_string_lossy().into_owned();
    if app.trim_end_matches('/').trim_end_matches(".app").ends_with("Ghostty") {
        return ["-na", app, "--args", "--quit-after-last-window-closed=true", "-e", &script].map(String::from).to_vec();
    }
    ["-a", app, &script].map(String::from).to_vec()
}

/// How long the terminal app has to start the script, in milliseconds.
static WAIT: AtomicU64 = AtomicU64::new(30_000);

/// How long the terminal app has to start the script, for a test's own.
pub fn set_terminal_wait(wait: Duration) {
    WAIT.store(wait.as_millis() as u64, Ordering::Relaxed)
}

/// Unset in Settings: Ghostty where it's installed, else the Mac's own Terminal.
pub fn default_terminal(installed: impl Fn(&str) -> bool) -> &'static str {
    if installed("Ghostty") { "Ghostty" } else { "Terminal" }
}

/// The app tasks open in: the user's setting, else the default.
pub fn terminal_app(home: &Path) -> String {
    crate::server::Settings::load(home).terminal.unwrap_or_else(|| default_terminal(installed).into())
}

fn installed(app: &str) -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    [format!("/Applications/{app}.app"), format!("{home}/Applications/{app}.app")].iter().any(|path| Path::new(path).exists())
}

/// `text` as one word to the shell.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// What the terminal runs: its process id where zerod watches it, the task's folder, Zero's variables for the task's
/// CLI (its sign-in among them: the file is the user's alone, and removes itself as it starts), then the CLI's own
/// resume. Once the CLI exits, the id file goes and the task is Zero's again.
pub fn terminal_script(conversation: &Conversation, env: &[(String, String)], pid: &Path) -> Result<String, String> {
    let argv = conversation.provider.terminal(conversation)?;
    let pid = quoted(&pid.to_string_lossy());
    let title = conversation.title.clone().unwrap_or_else(|| conversation.provider.title().to_string());
    let mut script = format!(
        "#!/bin/zsh\nrm -f \"$0\"\necho $$ > {pid}\nprintf '\\e]0;%s\\a' {}\ncd {} || exit 1\nunset {}\n",
        quoted(&title),
        quoted(&conversation.cwd),
        process::LEFT_OUT.join(" ")
    );
    for (name, value) in env {
        script += &format!("export {name}={}\n", quoted(value));
    }
    script += &argv.iter().map(|a| quoted(a)).collect::<Vec<_>>().join(" ");
    // A CLI that ended badly (not found, say) leaves its words up until Return.
    script += &format!(
        "\ncode=$?\nrm -f {pid}\necho\nif [ $code = 0 ]; then echo 'Back in Zero.'; else echo \"Exited with $code; back in Zero. Return closes this.\"; read -r; fi\n"
    );
    Ok(script)
}

impl Daemon {
    /// Hands the task to its CLI in the user's terminal app, on its own thread: a turn under way is interrupted and
    /// Zero's process stopped first, so only one of them ever writes to the thread. Watched until the CLI exits, which
    /// brings the task back. Gives the CLI's process id.
    pub async fn open_terminal(&self, id: &str) -> Result<String, String> {
        let opener = self.terminal_opener.lock().unwrap().clone();
        self.open_terminal_by(id, opener, Duration::from_millis(WAIT.load(Ordering::Relaxed))).await
    }

    /// Continue in Terminal from a linked machine, whose terminal runs the script here over SSH: made as for this
    /// machine's own terminal, its path given as soon as it's written, and its start waited for as an SSH login may
    /// take (four times a local start's). One that never starts leaves the task in Zero, as here.
    pub async fn open_terminal_there(self: &Arc<Self>, id: &str) -> Result<String, String> {
        if self.session(id)?.snapshot().terminal.is_some() {
            return Err("It's in a terminal already: bring it back to Zero first".into());
        }
        let (give, given) = tokio::sync::oneshot::channel::<PathBuf>();
        let give = Arc::new(Mutex::new(Some(give)));
        let opener: Opener = Arc::new(move |_, script| {
            if let Some(give) = give.lock().unwrap().take() {
                let _ = give.send(script.to_path_buf());
            }
            Ok(())
        });
        let (daemon, id, wait) = (self.clone(), id.to_string(), Duration::from_millis(4 * WAIT.load(Ordering::Relaxed)));
        let opening = tokio::spawn(async move { daemon.open_terminal_by(&id, opener, wait).await });
        match given.await {
            Ok(script) => Ok(script.to_string_lossy().into_owned()),
            Err(_) => Err(opening.await.map_err(|e| e.to_string())?.err().unwrap_or_else(|| "It didn't open".into())),
        }
    }

    /// `script` run in the user's terminal app here (a linked machine's task over SSH: `federation::terminal_there`).
    pub fn open_script(&self, script: &Path) -> Result<(), String> {
        let opener = self.terminal_opener.lock().unwrap().clone();
        opener(&terminal_app(&self.home), script)
    }

    async fn open_terminal_by(&self, id: &str, opener: Opener, wait: Duration) -> Result<String, String> {
        let session = self.session(id)?;
        if let Some(open) = session.snapshot().terminal {
            return Ok(open.id);
        }
        if session.is_attached() && busy(session.summary().attention()) {
            let _ = tokio::time::timeout(Duration::from_secs(5), session.interrupt()).await;
        }
        self.take_offline(&session).await;
        let conversation = session.snapshot();
        self.mcp_for(&conversation)?;
        let mut env: Vec<(String, String)> =
            process::environment(std::iter::empty(), id).into_iter().filter(|(name, _)| name != "PATH" && name != "TERM").collect();
        env.extend(crate::git::variables(Path::new(&conversation.cwd)));
        let (script_file, pid_file) = self.terminal_files(id);
        std::fs::create_dir_all(script_file.parent().unwrap_or(&self.home)).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&pid_file);
        let script = terminal_script(&conversation, &env, &pid_file)?;
        {
            use std::io::Write;
            let _ = std::fs::remove_file(&script_file);
            let mut file = crate::sys::with_mode(std::fs::OpenOptions::new().write(true).create_new(true), 0o700)
                .open(&script_file)
                .map_err(|e| e.to_string())?;
            file.write_all(script.as_bytes()).map_err(|e| e.to_string())?;
        }
        let mark = match conversation.provider {
            Provider::Claude => std::fs::read_to_string(self.claude_file(&conversation)).map(|text| text.lines().count()).unwrap_or(0),
            _ => 0,
        };
        let app = terminal_app(&self.home);
        let started = opener(&app, &script_file);
        let deadline = tokio::time::Instant::now() + wait;
        let pid = loop {
            if let Some(pid) = read_pid(&pid_file) {
                break pid;
            }
            if started.is_err() || tokio::time::Instant::now() >= deadline {
                let _ = std::fs::remove_file(&script_file);
                started?;
                return Err(format!("{app} didn't start {}", conversation.provider.title()));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        // Its start time beside it: the pid is the CLI's only while both match (`terminal_pid`).
        if let Some(start) = crate::peer::started(pid as i32) {
            let _ = std::fs::write(&pid_file, format!("{pid} {start}\n"));
        }
        session.change(Change::Terminal { terminal: Some(Opened { id: pid.to_string(), mark }) });
        self.watch_terminal(id);
        Ok(pid.to_string())
    }

    /// Back from the terminal: a CLI still running there is ended (as closing its window would), what happened there
    /// joins the task's record, and the task is Zero's again; words that waited for it go.
    pub async fn close_terminal(&self, id: &str) -> Result<(), String> {
        let session = self.session(id)?;
        let conversation = session.snapshot();
        let Some(open) = conversation.terminal.clone() else { return Ok(()) };
        if let Some(pid) = self.terminal_pid(id, &open) {
            let pid = pid as u32;
            let tree = crate::runs::tree(pid);
            for &p in tree.iter().rev() {
                crate::runs::signal(p, "-HUP");
            }
            for _ in 0..20 {
                if !alive(pid) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            for &p in &tree {
                if alive(p) {
                    crate::runs::signal(p, "-KILL");
                }
            }
        }
        let _ = std::fs::remove_file(self.terminal_files(id).1);
        session.change(Change::Terminal { terminal: None });
        match conversation.provider {
            Provider::Claude => {
                let text = std::fs::read_to_string(self.claude_file(&conversation)).unwrap_or_default();
                let (mut known, mut all) = (0, vec![]);
                for (n, line) in text.lines().enumerate() {
                    if let Ok(record) = serde_json::from_str(line) {
                        all.push(record);
                        known += usize::from(n < open.mark);
                    }
                }
                self.take_on_claude(&session, &all[..known], &all, conversation.thread.as_deref());
                // The user may have gone on in a session of their own meanwhile, beside this terminal.
                self.follow_claude(&session);
            }
            Provider::Codex => {
                // Codex lets go of the thread a moment after its terminal's program has exited.
                // ponytail: two more tries over about 4 s, should it still hold it.
                tokio::time::sleep(Duration::from_secs(1)).await;
                let mut tries = 0;
                loop {
                    match self.resume(id).await {
                        Err(error) if error.contains("active writer") && tries < 2 => {
                            tries += 1;
                            tokio::time::sleep(Duration::from_secs(2)).await
                        }
                        resumed => break resumed?,
                    }
                }
                crate::codex::catch_up(&session).await?;
            }
            // ponytail: OpenCode's terminal turns stay in OpenCode until its session export is read back.
            Provider::Opencode => {}
        }
        if self.pending.lock().unwrap().get(id).is_some_and(|words| !words.is_empty()) && !session.is_attached() {
            self.resume(id).await?;
        }
        Ok(())
    }

    /// What Claude Code's session `records` say beyond the task's record (`known`, what it already has of them), taken
    /// on, on `thread`: a rewind made there is made here too, then what was said and done since joins. Where the
    /// messages it went back over aren't the record's latest, the record stays as it is and the task says so.
    fn take_on_claude(&self, session: &Session, known: &[serde_json::Value], records: &[serde_json::Value], thread: Option<&str>) {
        let conversation = session.snapshot();
        let moved = thread != conversation.thread.as_deref();
        let Some(since) = crate::handoff::claude_since(known, records, !moved)
            .filter(|since| since.back.is_empty() || gone_back_to(&conversation, &since.back).is_some())
        else {
            let text = match thread {
                Some(thread) if moved => format!(
                    "Claude Code went on from this conversation outside Zero, in its session {thread}, but from a point \
                     Zero couldn't find here: this task goes on from Zero's own record."
                ),
                _ => "Claude Code went back to a message in the terminal that Zero couldn't find here: this conversation \
                      may still show messages Claude Code no longer has."
                    .into(),
            };
            if !conversation.items.iter().any(|i| matches!(&i.kind, ItemKind::Notice { text: said, .. } if *said == text)) {
                let id = format!("claude-elsewhere-{}", conversation.seq);
                let item = Item { id, turn: None, kind: ItemKind::Notice { text, error: false }, status: ItemStatus::Done, at: None };
                session.change(Change::Item { item });
            }
            return;
        };
        let rewound = gone_back_to(&conversation, &since.back);
        if let Some(before) = &rewound {
            session.change(Change::Rewound { before: before.clone() });
        }
        if let Some(thread) = thread.filter(|_| moved || rewound.is_some()) {
            session.change(Change::Thread { thread: thread.into(), model: None, effort: None });
        }
        for item in since.items {
            session.change(Change::Item { item })
        }
    }

    /// The session Claude Code went on in outside Zero (the user's own `claude --resume` carries the conversation to a
    /// new session, with whatever rewind or fork they made there), taken on: the newest of the folder's sessions
    /// derived from the task's thread whose latest message is newer than the record's, another task's aside. Its
    /// message's time, not the file's: Claude Code's bookkeeping goes on being written to the thread's file.
    /// ponytail: reads each session file of the folder written since whole; an index of what derives from what, if slow.
    pub(super) fn follow_claude(&self, session: &Session) {
        let conversation = session.snapshot();
        let Some(thread) = conversation.thread.clone().filter(|_| conversation.provider == Provider::Claude) else { return };
        let said = conversation
            .items
            .iter()
            .rev()
            .filter(|i| matches!(i.kind, ItemKind::User { .. } | ItemKind::Agent { .. }))
            .find_map(|i| i.at)
            .unwrap_or(0);
        let file = self.claude_file(&conversation);
        let Some(Ok(entries)) = file.parent().map(std::fs::read_dir) else { return };
        let others: std::collections::HashSet<String> = self.list().into_iter().filter_map(|c| c.thread).collect();
        let mut newer: Vec<(i64, PathBuf)> = entries
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let written = modified_ms(&path).filter(|at| *at > said)?;
                let stem = path.file_stem()?.to_str()?;
                (path.extension()? == "jsonl" && !others.contains(stem)).then_some((written, path))
            })
            .collect();
        newer.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        for (_, path) in newer {
            if !derives_from(&path, &thread) {
                continue;
            }
            let records = records_of(&path);
            if crate::handoff::last_said(&records).is_some_and(|at| at > said) {
                let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
                return self.take_on_claude(session, &records_of(&file), &records, Some(&id));
            }
        }
    }

    /// Every task open in a terminal watched again: after a restart, its CLI may have exited while no zerod looked.
    pub(super) fn watch_terminals(&self) {
        for conversation in self.list() {
            if conversation.terminal.is_some() {
                self.watch_terminal(&conversation.id)
            }
        }
    }

    /// Looks every second until the task's CLI exits in its terminal, then brings the task back.
    fn watch_terminal(&self, id: &str) {
        let (weak, id) = (self.me.clone(), id.to_string());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let Some(daemon) = weak.upgrade() else { return };
                let Some(open) = daemon.get(&id).and_then(|c| c.terminal) else { return };
                if daemon.terminal_pid(&id, &open).is_some() {
                    continue;
                }
                if let Err(error) = daemon.close_terminal(&id).await {
                    eprintln!("zerod: {id} came back from its terminal badly: {error}")
                }
                return;
            }
        });
    }

    /// The task's script, and the file its process id is in while its CLI runs.
    fn terminal_files(&self, id: &str) -> (PathBuf, PathBuf) {
        let dir = self.home.join("terminals");
        (dir.join(format!("{id}.command")), dir.join(format!("{id}.pid")))
    }

    /// The CLI's pid while it runs in the task's terminal: by the start time saved beside it, so a pid reused since
    /// (after a reboot that left the file) is never taken for it, and its stale file goes. A file from before start
    /// times were saved holds while its process started before the file was written.
    pub(crate) fn terminal_pid(&self, id: &str, open: &Opened) -> Option<i32> {
        let file = self.terminal_files(id).1;
        let saved = std::fs::read_to_string(&file).ok()?;
        let pid: i32 = open.id.parse().ok()?;
        let start = crate::peer::started(pid);
        let same = match saved.split_whitespace().nth(1) {
            Some(saved) => start.is_some_and(|start| saved == start.to_string()),
            None => start.zip(modified_us(&file)).is_some_and(|(start, written)| start <= written),
        };
        if !same {
            let _ = std::fs::remove_file(&file);
        }
        same.then_some(pid)
    }
}

fn modified_us(file: &Path) -> Option<u64> {
    let since = std::fs::metadata(file).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_micros() as u64)
}

fn read_pid(file: &Path) -> Option<u32> {
    std::fs::read_to_string(file).ok()?.trim().parse().ok()
}

fn alive(pid: u32) -> bool {
    crate::sys::alive(pid)
}

/// Lines of a Claude Code session file as its records; a line that doesn't read is left out.
fn records<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<serde_json::Value> {
    lines.filter_map(|line| serde_json::from_str(line).ok()).collect()
}

/// Whether a Claude Code session file says it was carried on from `thread` (its `derived-from` record): read line by
/// line, only that record's lines parsed.
fn derives_from(file: &Path, thread: &str) -> bool {
    use std::io::BufRead;
    let Ok(open) = std::fs::File::open(file) else { return false };
    std::io::BufReader::new(open)
        .lines()
        .map_while(Result::ok)
        .filter(|line| line.contains("\"derived-from\"") && line.contains(thread))
        .any(|line| {
            serde_json::from_str::<serde_json::Value>(&line).is_ok_and(|r| {
                r["type"] == "derived-from" && r["sessions"].as_array().is_some_and(|from| from.iter().any(|s| s["id"] == thread))
            })
        })
}

fn records_of(file: &Path) -> Vec<serde_json::Value> {
    records(std::fs::read_to_string(file).unwrap_or_default().lines())
}

fn modified_ms(file: &Path) -> Option<i64> {
    let since = std::fs::metadata(file).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_millis() as i64)
}

/// The message of the task's a rewind over `back` (Claude Code's words of the messages it went back over, oldest
/// first) goes back to: as many of the task's own back from its latest, the first of them the same words.
fn gone_back_to(conversation: &Conversation, back: &[String]) -> Option<String> {
    let first = back.first()?;
    let messages: Vec<&Item> = conversation.items.iter().filter(|i| matches!(i.kind, ItemKind::User { .. })).collect();
    let item = messages.get(messages.len().checked_sub(back.len())?)?;
    matches!(&item.kind, ItemKind::User { text, .. } if text.trim() == first.trim()).then(|| item.id.clone())
}
