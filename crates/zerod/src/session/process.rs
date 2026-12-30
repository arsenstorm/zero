//! The runtime's process: attached and read, watched for a turn that's stopped making progress, stopped, ended;
//! and the lines and requests sent to it.

use super::*;

use crate::sys::{SIGKILL, SIGSTOP, dup, kill};

/// A runtime's process as one zerod hands it to the next across a restart (handoff.json): its pid, its pipes as file
/// descriptors that stay open through exec, and what the old zerod had read of its output but not yet taken in.
#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct Handoff {
    pub session: String,
    pub pid: i32,
    pub stdin: i32,
    pub stdout: i32,
    #[serde(default)]
    pub leftover: Vec<u8>,
    /// The pid of the zerod that handed it, which exec keeps: its descriptors are that process's alone. None from a
    /// zerod before this was kept.
    #[serde(default)]
    pub zerod: Option<u32>,
}

/// The session's process, kept in its folder (agent.json) while it runs: its pid and when it started, so the zerod
/// after one that ended without stopping it (killed, crashed) can end it, and never a process given its pid since.
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    pid: i32,
    start: u64,
}

impl Kept {
    /// Whether the very process kept is still there: started when it was, leading its own group, not a zombie.
    fn there(&self) -> bool {
        crate::uses::info(self.pid).is_some_and(|i| i.start_sec == self.start && i.pgid == self.pid as u32 && i.status != SZOMB)
    }
}

const KEPT: &str = "agent.json";
/// Its CLI's errors, in its folder (daemon.rs real_runtime).
const STDERR: &str = "stderr.log";

/// How long a session's stderr.log in `dir` is now: what a process started after writes there is its own.
pub fn stderr_len(dir: &std::path::Path) -> u64 {
    std::fs::metadata(dir.join(STDERR)).map_or(0, |m| m.len())
}

/// The last line of error its process wrote (to its stderr.log, since it started), if it wrote any.
fn last_error(inner: &Inner) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(inner.dir.as_ref()?.join(STDERR)).ok()?;
    // ponytail: its last 64 KB at most; a CLI that says more as it dies has said its error near the end.
    let from = inner.said_from.max(file.metadata().ok()?.len().saturating_sub(1 << 16));
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut said = vec![];
    file.take(1 << 16).read_to_end(&mut said).ok()?;
    String::from_utf8_lossy(&said).lines().map(str::trim).rfind(|line| !line.is_empty()).map(String::from)
}
const SZOMB: u32 = 5;
/// A process that ended, not yet reaped by its parent.
pub(crate) const ZOMBIE: u32 = SZOMB;

/// Ends everything under the process `pid`, itself left to its caller, stopped: a CLI runs each command in a process
/// group of its own, which a signal to the CLI's group never reaches. Found by the kernel's parents first, as none has
/// one after. Frozen before any is ended, `pid` first and each process before its children are read, so none starts
/// another meanwhile: an agent whose command was ended started it again, in a group of its own that outlived both
/// (2026-12-08).
pub(crate) fn end_under(pid: i32) {
    // With its group when it leads one: what it left in the background has no parent to be found by.
    let leads = |p: i32| crate::uses::info(p).is_some_and(|i| i.pgid == p as u32);
    let at = |(p, leads): (i32, bool)| if leads { -p } else { p };
    kill(at((pid, leads(pid))), SIGSTOP);
    let mut all: Vec<(i32, bool)> = vec![];
    // Walked again until a walk finds none new, each from a fresh read of every process's parent (Linux keeps one
    // scan of them for 100 ms): the read before the last walk came once all it found was frozen, so it misses none.
    for _ in 0..10 {
        let before = all.len();
        let mut stack = crate::uses::children_now(pid);
        while let Some(under) = stack.pop() {
            if under <= 1 || under == pid {
                continue;
            }
            if !all.iter().any(|(p, _)| *p == under) {
                let found = (under, leads(under));
                kill(at(found), SIGSTOP);
                all.push(found);
            }
            stack.extend(crate::uses::children(under));
        }
        if all.len() == before {
            break;
        }
    }
    for found in all {
        kill(at(found), SIGKILL);
    }
}

/// Ends the process `pid`, its group and everything under it (`end_under`): an agent's process nothing takes over.
pub(crate) fn end_tree(pid: i32) {
    end_under(pid);
    kill(-pid, SIGKILL);
}

impl Session {
    /// Once zerod is up: ends the process an earlier zerod left running for this session (its group), unless it's the
    /// one attached now. Only the very process kept: still there, started when it was, leading its own group. True
    /// when it ended one.
    /// The process an earlier zerod left running for this session (as end_left finds it), and whether it's still
    /// there. None when nothing is kept, or the process kept is the one attached now.
    pub fn left(&self) -> Option<(i32, bool)> {
        let inner = self.lock();
        let file = inner.dir.as_ref()?.join(KEPT);
        let kept = serde_json::from_slice::<Kept>(&std::fs::read(file).ok()?).ok()?;
        (inner.pid != Some(kept.pid)).then(|| (kept.pid, kept.pid > 1 && kept.there()))
    }

    pub fn end_left(&self) -> bool {
        // Read under its lock, as attach writes it: a process attached meanwhile is never taken for one left.
        let kept = {
            let inner = self.lock();
            let Some(file) = inner.dir.as_ref().map(|dir| dir.join(KEPT)) else { return false };
            let Some(kept) = std::fs::read(&file).ok().and_then(|data| serde_json::from_slice::<Kept>(&data).ok()) else { return false };
            if inner.pid == Some(kept.pid) {
                return false;
            }
            let _ = std::fs::remove_file(&file);
            kept
        };
        let there = || kept.there();
        if kept.pid <= 1 || !there() {
            return false;
        }
        // ponytail: on Windows this is taskkill's walk, as the job zerod put it in isn't known by pid after a restart;
        // reopening it by name (sys::end_job, the task's id) when Windows hands agents over (plan 1.7, later).
        end_tree(kept.pid);
        // Gone before anything resumes the task: a moment, as the signal is the kernel's to deliver.
        for _ in 0..200 {
            if !there() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    /// Its process is being ended by a zerod that won't see it end (Daemon::stop_agents): its record goes now.
    pub(crate) fn forget_kept(&self) {
        if let Some(dir) = &self.lock().dir {
            let _ = std::fs::remove_file(dir.join(KEPT));
        }
    }

    /// `stop`, and everything under its process ended too (`end_under`): its commands in groups and sessions of their
    /// own, which a plain stop leaves running for zerod to watch (Daemon::take_offline's runs, after a switch). The
    /// user's Stop, and zerod ending.
    pub fn stop_all(&self) {
        if let Some(pid) = self.pid() {
            end_under(pid)
        }
        self.stop();
    }

    /// Ends the runtime's process; the session stays, offline, to be resumed.
    pub fn stop(&self) {
        let generation = {
            let mut inner = self.lock();
            inner.stopping = inner.out.is_some();
            // Taken over from the zerod before: no handle on it, its group by pid.
            if inner.child.is_none()
                && inner.out.is_some()
                && let Some(pid) = inner.pid
            {
                kill(-pid, SIGKILL);
                return;
            }
            match inner.child.as_mut() {
                // Its output ends when it and everything it started (its process group) are gone, and that takes the
                // session offline. Held in on Linux, its view goes with it (bwrap.rs `supervise`).
                Some(child) => {
                    if let Some(pid) = child.id().and_then(|pid| i32::try_from(pid).ok()) {
                        kill(-pid, SIGKILL);
                    }
                    let _ = child.start_kill();
                    return;
                }
                None => inner.generation,
            }
        };
        // Without a process of its own there is nothing to wait for.
        self.ended(generation);
    }

    /// Connects a runtime's stdio to the session and starts reading it.
    pub fn attach(&self, transport: Transport) {
        let Transport { mut reader, mut writer, child, pid, fds, leftover, said_from } = transport;
        // A process to look at for its exit (`process_gone`): none for a runtime that isn't one (a test's stand-in).
        let has_process = pid.is_some() || child.is_some();
        let (out, mut lines_out) = mpsc::unbounded_channel::<Value>();
        let (stop, mut stopped) = oneshot::channel::<oneshot::Sender<Vec<u8>>>();
        let writing = tokio::spawn(async move {
            while let Some(message) = lines_out.recv().await {
                let mut line = serde_json::to_vec(&message).unwrap_or_default();
                line.push(b'\n');
                if writer.write_all(&line).await.is_err() || writer.flush().await.is_err() {
                    break;
                }
            }
        });
        let generation = {
            let mut inner = self.lock();
            inner.generation += 1;
            inner.out = Some(out);
            inner.child = child;
            inner.pid = pid;
            if let (Some(pid), Some(dir)) = (pid, &inner.dir)
                && let Some(info) = crate::uses::info(pid)
            {
                let _ = std::fs::write(dir.join(KEPT), serde_json::to_vec(&Kept { pid, start: info.start_sec }).unwrap_or_default());
            }
            inner.fds = fds;
            inner.stop_reading = Some(stop);
            inner.writing = Some(writing);
            inner.answered.clear();
            inner.heard = Instant::now();
            inner.spoke = false;
            inner.said_from = said_from.or_else(|| inner.dir.as_deref().map(stderr_len)).unwrap_or(0);
            inner.compact = crate::adapter::compact_window();
            inner.generation
        };
        let watched = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(WATCH_EVERY).await;
                if !watched.watch(generation) {
                    break;
                }
            }
        });
        let session = self.clone();
        tokio::spawn(async move {
            // Its own lines, not a buffered reader's: stopped for a restart, what's read and not yet a whole line goes
            // to the next zerod (hand_off), so nothing the runtime said is lost between the two.
            let (mut pending, mut chunk) = (leftover, vec![0u8; 64 * 1024]);
            // Its process looked at every EXIT_EVERY: once it's gone, what it wrote is read until the pipe is quiet,
            // then it's ended, whatever else still holds its output open (a command it left, in a session of its own),
            // and the pipe is read on and dropped below.
            // No timer at all without a process, and none that fires in a burst after a jump of time (a test's paused
            // time): a session without one reads as it did before.
            let (mut every, mut exited) = (tokio::time::interval(EXIT_EVERY), None::<Instant>);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                while let Some(end) = pending.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = pending.drain(..=end).collect();
                    // Anything that isn't JSON (a shell's greeting before the runtime starts) is not the runtime speaking.
                    if let Ok(message) = serde_json::from_slice::<Value>(&line)
                        && !session.receive(generation, message)
                    {
                        // A restart hands unread lines over; a replaced process's closed stop channel drops them.
                        pending.splice(..0, line);
                        if let Ok(give) = stopped.await {
                            let _ = give.send(pending);
                        }
                        return;
                    }
                }
                if exited.is_some_and(|at| at.elapsed() >= EXIT_GRACE) {
                    break;
                }
                tokio::select! {
                    read = reader.read(&mut chunk) => match read {
                        Ok(0) | Err(_) => break,
                        Ok(n) => pending.extend_from_slice(&chunk[..n]),
                    },
                    give = &mut stopped => {
                        if let Ok(give) = give { let _ = give.send(pending); }
                        return;
                    }
                    _ = every.tick(), if has_process && exited.is_none() => {
                        if session.process_gone(generation) {
                            exited = Some(Instant::now());
                        }
                    }
                    _ = tokio::time::sleep(EXIT_QUIET), if exited.is_some() => break,
                }
            }
            session.ended(generation);
            // Its process gone, what still holds its output (a command it left) is read to its end and dropped: a
            // closed pipe's SIGPIPE would end it at its next write, and what it left runs on (left.rs).
            // ponytail: read by this zerod only; after a restart's exec the pipe closes and such a write ends it.
            if exited.is_some() {
                tokio::spawn(async move { tokio::io::copy(&mut reader, &mut tokio::io::sink()).await });
            }
        });
    }

    /// Whether the process this attach talks to has exited: its output can stay open after it (`attach`). A command
    /// it left runs on, as left.rs has it; only the task goes offline.
    fn process_gone(&self, generation: u64) -> bool {
        let mut inner = self.lock();
        if inner.generation != generation || inner.out.is_none() {
            return false;
        }
        let pid = inner.pid;
        match (inner.child.as_mut(), pid) {
            // Reaped here, its status kept by tokio for `ended` to read. Its pid goes with it: no longer its, nothing
            // may signal it (`stop_all`) or hand it over meanwhile.
            (Some(child), _) => {
                let gone = matches!(child.try_wait(), Ok(Some(_)));
                if gone {
                    inner.pid = None;
                }
                gone
            }
            // Handed over by the zerod before: still this process's child, a zombie until `ended` reaps it.
            (None, Some(pid)) => crate::uses::info(pid).is_none_or(|i| i.status == SZOMB),
            (None, None) => false,
        }
    }

    /// Whether hand_off would hand its process over: one attached, with its pid and pipes.
    pub fn can_hand_off(&self) -> bool {
        let inner = self.lock();
        inner.pid.is_some() && inner.fds.is_some() && inner.out.is_some()
    }

    /// For zerod's restart: stops reading and writing the runtime's process, leaving it running, and gives it over:
    /// its pipes duplicated to outlive this zerod's exec, and what was read but not yet taken in. None when the session
    /// has no process of its own to give (offline, or a runtime that isn't a process).
    pub async fn hand_off(&self) -> Option<Handoff> {
        let (stop, writing, pid, (stdin, stdout), session) = {
            // Not `loaded`: a restart hands off every session, and a parked one has no process to give.
            let mut inner = self.lock();
            let (Some(pid), Some((stdin, stdout)), true) = (inner.pid, inner.fds, inner.out.is_some()) else { return None };
            // Duplicated first: the writer and reader close their own as they finish.
            let fds = (dup(stdin), dup(stdout));
            if fds.0 < 0 || fds.1 < 0 {
                return None;
            }
            #[cfg(unix)]
            for fd in [fds.0, fds.1] {
                crate::ipc::handed::across(fd)
            }
            // Nothing more goes to it from here, and the end of this attach is no longer its end.
            inner.keep_pieces();
            inner.out = None;
            inner.generation += 1;
            (inner.stop_reading.take()?, inner.writing.take(), pid, fds, self.id())
        };
        // What was on its way to it goes first: the channel closed, the writer finishes the lines in it.
        if let Some(writing) = writing {
            let _ = writing.await;
        }
        let (give, given) = oneshot::channel();
        stop.send(give).ok()?;
        let leftover = given.await.ok()?;
        Some(Handoff { session, pid, stdin, stdout, leftover, zerod: Some(std::process::id()) })
    }

    fn receive(&self, generation: u64, message: Value) -> bool {
        let mut inner = self.loaded();
        if inner.generation != generation || inner.out.is_none() {
            return false;
        }
        let at = now_ms();
        // Not each piece of streamed words: the finished message that follows has them all, and pieces were four in
        // ten lines of a long task's transcript (written one by one, under the lock). Replayed, the words are there.
        let piece = message["type"] == "stream_event" && message["event"]["type"] == "content_block_delta";
        // Nor Claude's init (15 KB) when it says what the last one recorded did: it comes on every start, each with a
        // fresh uuid and socket. Replay needs only the latest, and that's the same.
        let repeated = message["type"] == "system" && message["subtype"] == "init" && {
            let mut said = message.clone();
            if let Some(fields) = said.as_object_mut() {
                fields.remove("uuid");
                fields.remove("messaging_socket_path");
            }
            let mut hasher = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&said.to_string(), &mut hasher);
            let said = std::hash::Hasher::finish(&hasher);
            inner.init == Some(said) || {
                inner.init = Some(said);
                false
            }
        };
        // Nor an echo's copy of the message (its images and all): its id is what says the model has it.
        let echo = (message["isReplay"] == true).then(|| json!({"type": message["type"], "isReplay": true, "uuid": message["uuid"]}));
        // The pieces of a message wait for its finished one, which makes them needless. A turn that ends without it
        // (the user stopped the reply) keeps them after all: they are all there is of its words.
        // Every one held: Claude Code sends a block's finished message before the next block's first piece (and before
        // that block's own stop event, so no index of a stop says whose it is).
        if message["type"] == "assistant" {
            inner.pieces.clear()
        } else if message["type"] == "result" {
            inner.keep_pieces()
        }
        if piece {
            inner.pieces.push(json!({"in": message, "at": at}))
        } else if !repeated {
            let kept = echo.or_else(|| crate::mcp_servers::redacted(&message));
            inner.record(json!({"in": kept.as_ref().unwrap_or(&message), "at": at}));
        }
        inner.core().at(at);
        inner.heard = Instant::now();
        inner.spoke = true;
        let effects = inner.core().receive(&message);
        inner.commands.timeouts(&message);
        for change in &effects.changes {
            match change {
                Change::Item { item } if item.status == ItemStatus::Running && matches!(item.kind, ItemKind::Command { .. }) => {
                    inner.running.entry(item.id.clone()).or_insert_with(Instant::now);
                }
                Change::Item { item } => {
                    inner.commands.left.remove(&item.id);
                    if let Some(started) = inner.running.remove(&item.id) {
                        inner.commands.finished(item, started)
                    }
                }
                Change::Delta { item, .. } if inner.running.contains_key(item) => inner.commands.printed(item),
                // The turn over: a command its agent left open (Codex ends a turn without completing one it runs on)
                // is no step of the next turn, so not judged in it, nor Zero's to stop.
                Change::Status { status: crate::model::Status::Idle, .. } => {
                    let left: Vec<String> = inner.running.drain().map(|(id, _)| id).collect();
                    inner.commands.left.extend(left);
                    inner.commands.seen.clear();
                }
                _ => {}
            }
        }
        for change in &effects.changes {
            if let Change::Resolved { approval: id } | Change::Answered { question: id } = change {
                inner.answered.remove(id);
            }
        }
        let asked: Vec<_> = effects
            .changes
            .iter()
            .filter_map(|c| match c {
                Change::Approval { approval } => Some(approval.clone()),
                _ => None,
            })
            .collect();
        inner.broadcast(effects.changes);
        if inner.core().conversation().permissions.free() {
            for approval in asked {
                inner.allow(&approval);
            }
        }
        if let Some((id, outcome)) = inner.core().answers(&message)
            && let Some(waiter) = inner.waiting.remove(&id)
        {
            let _ = waiter.send(outcome);
        }
        for reply in effects.replies {
            let _ = inner.send(reply);
        }
        true
    }

    /// How its process last ended by itself (its exit code or signal, as zerod's log has it); none for one zerod
    /// stopped, or still running.
    pub fn last_end(&self) -> Option<String> {
        self.lock().last_end.clone()
    }

    /// The runtime's output ended: its process is gone, and so is everything waiting on it.
    fn ended(&self, generation: u64) {
        let mut inner = self.loaded();
        if inner.generation != generation {
            return;
        }
        inner.keep_pieces();
        inner.out = None;
        // Taken over from the zerod before, it's this zerod's child with no handle to reap it by: reaped by pid.
        if inner.child.is_none()
            && let Some(pid) = inner.pid.take()
        {
            tokio::spawn(async move {
                for _ in 0..120 {
                    if crate::sys::reaped(pid) {
                        return;
                    }
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            });
        }
        inner.pid = None;
        if let Some(dir) = &inner.dir {
            let _ = std::fs::remove_file(dir.join(KEPT));
        }
        inner.fds = None;
        // Ended by itself (zerod didn't stop it): how, said once in the log with its task, so a CLI that stops mid-turn
        // leaves a trace of why. Its exit is waited for a moment: its output can end before it has gone.
        let asked = std::mem::take(&mut inner.stopping);
        let (task, cli) = (inner.core().conversation().id.clone(), inner.core().conversation().provider.title());
        match inner.child.take() {
            Some(mut child) if !asked => {
                let session = self.clone();
                tokio::spawn(async move {
                    let status = tokio::time::timeout(Duration::from_secs(10), child.wait()).await;
                    let how = match status {
                        Ok(Ok(status)) => {
                            #[cfg(unix)]
                            let signal = std::os::unix::process::ExitStatusExt::signal(&status);
                            #[cfg(windows)]
                            let signal: Option<i32> = None;
                            match (status.code(), signal) {
                                (Some(code), _) => format!("exit code {code}"),
                                (None, Some(signal)) => format!("signal {signal}"),
                                (None, None) => "no exit code".into(),
                            }
                        }
                        Ok(Err(error)) => format!("its exit couldn't be read: {error}"),
                        Err(_) => "its output closed and it hadn't exited 10 s later".into(),
                    };
                    let line = format!("{cli} of task {task} ended by itself: {how}");
                    eprintln!("zerod: {line}");
                    session.lock().last_end = Some(line);
                });
            }
            _ => inner.last_end = None,
        }
        // Ended by itself without a word: it never got to its work (an option it refused, a folder it couldn't read).
        // Its own last line of error is why, the task's failure, said before it goes offline so its end is a failure.
        let said = (!asked && !inner.spoke).then(|| last_error(&inner)).flatten();
        let provider = inner.core().conversation().provider.title();
        let stopped = said.as_ref().map_or_else(|| format!("{provider} stopped"), |line| format!("{provider} stopped: {line}"));
        for (_, waiter) in inner.waiting.drain() {
            let _ = waiter.send(Err(stopped.clone()));
        }
        let mut changes = said.map(|line| inner.core().report(&line)).unwrap_or_default();
        for change in &changes {
            inner.record(json!({"change": change}));
        }
        inner.record(json!({"offline": true}));
        changes.extend(inner.core().offline());
        inner.broadcast(changes);
    }

    /// Looks for a working session that has stopped making progress, and marks or clears it. False once the
    /// process it watched is gone.
    fn watch(&self, generation: u64) -> bool {
        let mut inner = self.loaded();
        if inner.generation != generation || inner.out.is_none() {
            return false;
        }
        let Some(core) = inner.core.as_ref() else { return true };
        let conversation = core.conversation();
        let working = conversation.status == crate::model::Status::Working;
        let stuck = if working { Self::stuck_command(&mut inner) } else { None };
        let Some(core) = inner.core.as_ref() else { return true };
        let conversation = core.conversation();
        let reason = if !working {
            None
        } else {
            // The same command again and again with nothing else between: counted in full, so the number grows as it goes
            // on. Another step between (a different tool, a file changed) is work, not a loop.
            let steps = conversation
                .items
                .iter()
                .rev()
                .take_while(|i| i.turn == conversation.turn || conversation.turn.is_none())
                .filter(|i| !matches!(i.kind, ItemKind::Reasoning { .. } | ItemKind::Agent { .. }));
            let mut run: Option<(&str, usize)> = None;
            for step in steps {
                match (&step.kind, run) {
                    (ItemKind::Command { command, .. }, None) => run = Some((command, 1)),
                    (ItemKind::Command { command, .. }, Some((same, n))) if command == same => run = Some((same, n + 1)),
                    _ => break,
                }
            }
            let repeated = run.filter(|(_, n)| *n >= REPEATS).map(|(command, n)| format!("Ran {command} {n} times in a row"));
            // While a command runs, the agent waits on it: the command is what's judged, not the agent's silence.
            let silent = (inner.heard.elapsed() >= SILENT && inner.running.is_empty())
                .then(|| format!("No word from {} for {} minutes", conversation.provider.title(), SILENT.as_secs() / 60));
            stuck.as_ref().map(|(_, s)| s.reason.clone()).or(repeated).or(silent)
        };
        let command = stuck.map(|(id, _)| id).filter(|_| reason.is_some());
        if reason != conversation.stalled || command != conversation.stuck {
            let change = inner.core().change(Change::Stalled { reason, command });
            inner.broadcast(vec![change]);
        }
        true
    }

    /// Each running command looked at: the first that looks stuck, by its item.
    fn stuck_command(inner: &mut Inner) -> Option<(String, crate::stuck::Stuck)> {
        let settings = crate::stuck::settings();
        let conversation = inner.core.as_ref()?.conversation();
        let turn = conversation.turn.clone();
        let mut found = None;
        let ids: Vec<(String, Instant)> = inner.running.iter().map(|(id, at)| (id.clone(), *at)).collect();
        for (id, started) in ids {
            // Run in the background on purpose, and the agent is told when it ends: not a hung foreground step.
            if inner.commands.background.contains(&id) {
                continue;
            }
            let Some(ItemKind::Command { command, cwd, .. }) = inner.core.as_ref()?.conversation().item(&id).map(|i| i.kind.clone()) else {
                continue;
            };
            let sampled = inner.pid.and_then(|pid| crate::stuck::sample(pid, &command));
            let watch = inner.commands.seen.entry(id.clone()).or_insert_with(|| Watch { output: started, busy: started, cpu: None });
            if let Some((cpu, _)) = sampled {
                // More than a sliver of CPU since the last look: it's working.
                if watch.cpu.is_some_and(|before| cpu > before + BUSY_NANOS) {
                    watch.busy = Instant::now();
                }
                watch.cpu = Some(cpu);
            }
            let seen = crate::stuck::Seen {
                elapsed: started.elapsed(),
                idle: watch.output.max(watch.busy).elapsed(),
                input: sampled.and_then(|(_, asking)| asking),
            };
            let said = inner.commands.said.clone().filter(|(at, _)| *at == turn).map(|(_, e)| e);
            let expected = crate::stuck::expected(Path::new(&cwd), &command, said, inner.commands.timeouts.get(&id).copied());
            if found.is_none()
                && let Some(stuck) = crate::stuck::judge(&command, &seen, &expected, &settings)
            {
                found = Some((id, stuck));
            }
        }
        inner.commands.stuck = found.clone();
        found
    }

    /// Stops a running command of its own (stuck.rs terminate), so the tool call returns failed and the turn carries
    /// on: its text, and what to tell the agent (why, when it looked stuck). Nothing else is ever stopped.
    pub fn stop_command(&self, item: &str) -> Result<(String, Option<String>), String> {
        let mut inner = self.loaded();
        let open = inner.running.contains_key(item) || inner.commands.left.contains(item);
        if !open || inner.commands.stopped.contains(item) {
            return Err("That command isn't running".into());
        }
        let Some(ItemKind::Command { command, .. }) = inner.core().conversation().item(item).map(|i| i.kind.clone()) else {
            return Err("That isn't a command".into());
        };
        let pid = inner.pid.ok_or("Its process isn't Zero's to stop")?;
        if !crate::stuck::terminate(pid, &command) {
            return Err("Its process isn't there to stop".into());
        }
        inner.commands.stopped.insert(item.to_string());
        let note = inner.commands.stuck.as_ref().filter(|(id, _)| id == item).map(|(_, s)| s.note.clone());
        let conversation = inner.core().conversation();
        // Claude Code holds a message that starts with a slash command until its turn ends, not giving it mid-turn.
        let slash = (conversation.provider == crate::model::Provider::Claude)
            .then(|| conversation.users_waiting_message())
            .flatten()
            .and_then(|text| text.split_whitespace().next())
            .filter(|word| word.starts_with('/'));
        let waiting = |_| {
            let key = crate::stuck::key(&command);
            match slash {
                Some(word) => format!(
                    "The user stopped `{key}` from Zero so their message is read. It starts with {word}, a command Claude Code runs only between turns: end this turn now, and it comes next."
                ),
                None => format!("The user stopped `{key}` from Zero so their message is read. Whether to run it again is your call."),
            }
        };
        let note = note.or_else(|| conversation.users_waiting_message().map(waiting));
        Ok((command, note))
    }

    /// The agent's word on how long the step under way takes (`zero expect`): for the commands of its turn.
    pub fn expect(&self, seconds: u64, what: &str) {
        let mut inner = self.lock();
        let turn = inner.core.as_ref().and_then(|c| c.conversation().turn.clone());
        inner.commands.said = Some((turn, crate::stuck::Expected::Said { seconds, what: what.to_string() }));
    }

    // What the providers' flows use to talk to their runtime.

    /// Writes a line that nothing waits on an answer to.
    pub(crate) fn write(&self, message: Value) -> Result<(), String> {
        self.lock().send(message)
    }

    /// Sends a request with a fresh id, and waits for its answer.
    pub(crate) async fn request(&self, build: impl FnOnce(&str) -> Value) -> Result<Value, String> {
        let (answer, provider) = {
            let mut inner = self.loaded();
            let id = inner.fresh_id();
            let (tell, answer) = oneshot::channel();
            inner.waiting.insert(id.clone(), tell);
            if let Err(error) = inner.send(build(&id)) {
                inner.waiting.remove(&id);
                return Err(error);
            }
            (answer, inner.core().conversation().provider.title())
        };
        match tokio::time::timeout(ANSWER_TIMEOUT, answer).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err(format!("{provider} stopped")),
            Err(_) => Err(format!("{provider} didn't answer")),
        }
    }

    /// Sends a request with a fresh id whose answer the adapter handles when it comes (an ACP prompt, which answers
    /// only when its turn ends).
    pub(crate) fn request_later(&self, build: impl FnOnce(&str) -> Value) -> Result<(), String> {
        let mut inner = self.lock();
        let id = inner.fresh_id();
        inner.send(build(&id))
    }
}

/// How long a request waits for its answer. Turns run long, but the requests that wait answer at once.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);

/// When a working session counts as stuck: no word from its agent, one command running, or the same command in a row.
/// ponytail: fixed; a setting per project if a suite legitimately runs longer.
const SILENT: Duration = Duration::from_secs(10 * 60);

const REPEATS: usize = 5;

const WATCH_EVERY: Duration = Duration::from_secs(15);
/// How often an attached process is looked at for its exit, how long its pipe must be quiet after it before the
/// session is ended, and how long its output is read after it at most (a command it left may go on writing).
const EXIT_EVERY: Duration = Duration::from_secs(1);
const EXIT_QUIET: Duration = Duration::from_millis(300);
const EXIT_GRACE: Duration = Duration::from_secs(3);

/// CPU between two looks (15 s apart) that counts as working: a third of a percent of a core.
const BUSY_NANOS: u64 = 50_000_000;

/// What's watched of a session's running commands, to tell one stuck (stuck.rs).
#[derive(Default)]
pub(super) struct Commands {
    /// Each running command's last output, last CPU used and CPU time so far.
    seen: HashMap<String, Watch>,
    /// Their own timeouts, in seconds, where the CLI gives one (Claude's Bash `timeout`).
    timeouts: HashMap<String, u64>,
    /// Run in the background (Claude's Bash `run_in_background`): never judged stuck.
    background: HashSet<String>,
    /// The agent's word on what its turn's commands take (`zero expect`), with the turn it was said in.
    said: Option<(Option<String>, crate::stuck::Expected)>,
    /// Stopped by Zero: how long they ran says nothing of how long they take.
    stopped: HashSet<String>,
    /// Left open by its agent past the turn that ran them (Codex): no step of a later turn, but still its to stop.
    left: HashSet<String>,
    /// The one that looks stuck, as last judged.
    stuck: Option<(String, crate::stuck::Stuck)>,
}

struct Watch {
    output: Instant,
    busy: Instant,
    cpu: Option<u64>,
}

impl Commands {
    fn printed(&mut self, item: &str) {
        if let Some(watch) = self.seen.get_mut(item) {
            watch.output = Instant::now()
        }
    }

    /// Claude's Bash calls with a timeout of their own, or run in the background.
    fn timeouts(&mut self, message: &Value) {
        if message["type"] != "assistant" {
            return;
        }
        for block in message["message"]["content"].as_array().into_iter().flatten() {
            let Some(id) = block["id"].as_str().filter(|_| block["type"] == "tool_use" && block["name"] == "Bash") else { continue };
            if let Some(ms) = block["input"]["timeout"].as_u64() {
                self.timeouts.insert(id.into(), ms.div_ceil(1000));
            }
            if block["input"]["run_in_background"] == true {
                self.background.insert(id.into());
            }
        }
    }

    /// A command ended: how long it took kept for next time, unless Zero stopped it.
    fn finished(&mut self, item: &Item, started: Instant) {
        self.seen.remove(&item.id);
        self.timeouts.remove(&item.id);
        self.background.remove(&item.id);
        if self.stopped.remove(&item.id) {
            return;
        }
        if let ItemKind::Command { command, cwd, duration_ms, .. } = &item.kind {
            let took = duration_ms.and_then(|ms| u64::try_from(ms).ok()).map(Duration::from_millis).unwrap_or_else(|| started.elapsed());
            crate::stuck::record(Path::new(cwd), command, took);
        }
    }
}

/// The two ends of a runtime's stdio, and its process when there is one: its handle, or (taken over from the zerod
/// before) its pid; with the pipes' descriptors, so it can be handed to the next zerod in turn.
pub struct Transport {
    reader: Box<dyn AsyncRead + Send + Unpin>,
    writer: Box<dyn AsyncWrite + Send + Unpin>,
    child: Option<Child>,
    pid: Option<i32>,
    fds: Option<(i32, i32)>,
    leftover: Vec<u8>,
    /// Its stderr.log's length before its process started, else (not known) taken as it attaches.
    said_from: Option<u64>,
}

impl Transport {
    pub fn new(reader: impl AsyncRead + Send + Unpin + 'static, writer: impl AsyncWrite + Send + Unpin + 'static) -> Self {
        Transport {
            reader: Box::new(reader),
            writer: Box::new(writer),
            child: None,
            pid: None,
            fds: None,
            leftover: vec![],
            said_from: None,
        }
    }

    pub fn with_child(mut self, child: Child) -> Self {
        self.pid = child.id().and_then(|pid| i32::try_from(pid).ok());
        self.child = Some(child);
        self
    }

    /// Its process started when its stderr.log was `len` long: what's after is that process's, however late it attaches
    /// (a CLI that refuses an option says why and exits before then on a busy machine).
    pub fn said_from(mut self, len: u64) -> Self {
        self.said_from = Some(len);
        self
    }

    /// The process it talks to.
    pub fn pid(&self) -> Option<i32> {
        self.pid.or_else(|| self.child.as_ref()?.id().and_then(|pid| i32::try_from(pid).ok()))
    }

    /// The descriptors of its stdin and stdout, which a restart hands over.
    pub fn with_pipes(mut self, stdin: i32, stdout: i32) -> Self {
        self.fds = Some((stdin, stdout));
        self
    }

    /// The process the zerod before handed over: its pipes from their descriptors, what it had read first.
    #[cfg(windows)]
    pub fn adopt(_: Handoff) -> std::io::Result<Transport> {
        Err(std::io::Error::other("a process is never handed over on Windows"))
    }

    #[cfg(unix)]
    pub fn adopt(handoff: Handoff) -> std::io::Result<Transport> {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        use tokio::net::unix::pipe;
        // Closed on exec again: open across the restart's alone, they'd go to every process started after it.
        for fd in [handoff.stdin, handoff.stdout] {
            // Safety: sets a flag on descriptors handed to this process.
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
        // Safety: the descriptors were duplicated for this process by the one before it, and nothing else owns them.
        let writer = pipe::Sender::from_owned_fd(unsafe { OwnedFd::from_raw_fd(handoff.stdin) })?;
        let reader = pipe::Receiver::from_owned_fd(unsafe { OwnedFd::from_raw_fd(handoff.stdout) })?;
        let fds = (writer.as_raw_fd(), reader.as_raw_fd());
        Ok(Transport {
            reader: Box::new(reader),
            writer: Box::new(writer),
            child: None,
            pid: Some(handoff.pid),
            fds: Some(fds),
            leftover: handoff.leftover,
            said_from: None,
        })
    }
}

impl Inner {
    fn fresh_id(&mut self) -> String {
        let id = format!("z{}", self.next);
        self.next += 1;
        id
    }

    /// The streamed pieces no finished message has come for, kept in the transcript: at a turn's end, the process's,
    /// or as it is handed to the next zerod. ponytail: after the records between (a block's end), which a replay
    /// takes as well; held in memory meanwhile, one message's worth.
    pub(super) fn keep_pieces(&mut self) {
        let pieces = std::mem::take(&mut self.pieces);
        // Each numbered as when it came (a piece is one change), so read back they end on the number the session is
        // at now and count nothing twice.
        let first = self.core.as_ref().map_or(0, |core| core.conversation().seq).saturating_sub(pieces.len() as u64);
        for (n, mut piece) in pieces.into_iter().enumerate() {
            piece["seq"] = json!(first + n as u64);
            self.record(piece)
        }
    }

    /// Every line to the runtime goes through the adapter first, which may change the conversation (Claude's and
    /// ACP's prompts start turns; their answers settle approvals).
    pub(super) fn send(&mut self, message: Value) -> Result<(), String> {
        // Not running, it may be parked: named from its summary, not replayed under the lock to say so.
        let provider = self.core.as_ref().map(|c| c.conversation().provider).or(self.parked.as_ref().map(|p| p.summary.provider));
        let out = self.out.clone().ok_or_else(|| format!("{} isn't running", provider.unwrap_or(Provider::Claude).title()))?;
        let at = now_ms();
        // A turn that ended with neither its finished message nor a result: its words are kept before the next begins.
        if message["type"] == "user" {
            self.keep_pieces()
        }
        self.record(json!({"out": crate::mcp_servers::redacted(&message).as_ref().unwrap_or(&message), "at": at}));
        self.core().at(at);
        let changes = self.core().sent(&message);
        self.broadcast(changes);
        out.send(message).map_err(|_| "The runtime isn't running".to_string())
    }
}
