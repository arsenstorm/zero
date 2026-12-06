//! Where the user's commands run (`zero run`, a production deploy say): somewhere a restart of zerod can't reach, their
//! output and exit code going to files that zerod follows, and that a zerod started again picks up: detached from
//! zerod in a shell of their own. Never as zerod's own children: its restart would cut them off mid-run.

use std::path::PathBuf;
use std::time::Duration;

pub struct Runs {
    /// Where runs keep their output, exit code and process id.
    dir: PathBuf,
}

impl Runs {
    pub fn new(dir: PathBuf) -> Runs {
        Runs { dir }
    }

    /// Starts `command` for ask `id`, in `cwd`: the handle to find it by again ("file:<id>").
    pub async fn start(&self, id: &str, command: &str, cwd: Option<&str>) -> Result<String, String> {
        #[cfg(windows)]
        return self.start_windows(id, command, cwd);
        #[cfg(unix)]
        self.start_unix(id, command, cwd)
    }

    #[cfg(unix)]
    fn start_unix(&self, id: &str, command: &str, cwd: Option<&str>) -> Result<String, String> {
        let shell = format!("export ZERO_ASK_ID={id}; {command}");
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let (out, exit, pid) =
            (self.dir.join(format!("{id}.out")), self.dir.join(format!("{id}.exit")), self.dir.join(format!("{id}.pid")));
        // The run in the background of a shell that exits at once: launchd takes it on, so nothing of zerod's ends it.
        // The exit code lands whole (written aside, then moved), so a half-written one is never read.
        let script = r#"( "$ZERO_SHELL" $ZERO_SHELL_FLAGS "$ZERO_RUN" < /dev/null > "$ZERO_OUT" 2>&1; echo $? > "$ZERO_EXIT.part"; mv "$ZERO_EXIT.part" "$ZERO_EXIT" ) & echo $! > "$ZERO_PID""#;
        let mut start = std::process::Command::new("/bin/sh");
        start
            .args(["-c", script])
            .env("ZERO_RUN", &shell)
            .env("ZERO_SHELL", crate::adapter::shell().0)
            .env("ZERO_SHELL_FLAGS", crate::adapter::shell().1)
            .env("ZERO_OUT", &out)
            .env("ZERO_EXIT", &exit)
            .env("ZERO_PID", &pid)
            .env("TERM", "dumb")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        // In the folder its card named, or not at all.
        if let Some(cwd) = cwd {
            if !std::path::Path::new(cwd).is_dir() {
                return Err(format!("Its folder isn't there: {cwd}"));
            }
            start.current_dir(cwd);
        }
        // In a session and a process group of its own (this shell's id, kept): Stop reaches what the command left in
        // the background, which nothing under it names any more, and never zerod's own group. A session, not a group
        // alone: with zerod's terminal (one started by hand) the run's interactive shell turns job control on and puts
        // each command in a group of its own, which the group kill misses.
        // Safety: setsid is async-signal-safe, and all the child does before exec.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut start, || {
                // Or it doesn't start: the group id kept for Stop would name no group.
                if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
            })
        };
        let mut starter = start.spawn().map_err(|e| format!("The command didn't start: {e}"))?;
        if let Err(error) = std::fs::write(self.dir.join(format!("{id}.pgid")), starter.id().to_string()) {
            eprintln!("zerod: run {id}'s process group wasn't kept ({error}): Stop reaches only what's under its shell");
        }
        if !starter.wait().is_ok_and(|s| s.success()) {
            return Err("The command didn't start".into());
        }
        Ok(format!("file:{id}"))
    }

    /// Windows (plan-windows.md 1.4): PowerShell 7 where it's installed, else Windows PowerShell, waited on by another
    /// of the same that writes the exit code whole (aside, then moved), as the `sh` above. The waiter is out of
    /// zerod's job and in a job of the run's own (sys::into_job), so nothing of zerod's ends it and Stop ends all of it.
    /// The command goes encoded, as no quoting of it survives Windows PowerShell's way of passing arguments on.
    #[cfg(windows)]
    fn start_windows(&self, id: &str, command: &str, cwd: Option<&str>) -> Result<String, String> {
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let (out, exit, pid) =
            (self.dir.join(format!("{id}.out")), self.dir.join(format!("{id}.exit")), self.dir.join(format!("{id}.pid")));
        if let Some(cwd) = cwd
            && !std::path::Path::new(cwd).is_dir()
        {
            return Err(format!("Its folder isn't there: {cwd}"));
        }
        let shell = powershell();
        // The command's own exit code, as sh gives its last command's: `-Command` alone folds a failure to 1.
        let run = format!("{command}\nif (-not $?) {{ if ($LASTEXITCODE) {{ exit $LASTEXITCODE }}; exit 1 }}; exit 0");
        let encoded: Vec<u8> = run.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let waiter = "& $env:ZERO_SHELL -NoLogo -NoProfile -NonInteractive -OutputFormat Text -EncodedCommand $env:ZERO_RUN; \
            $code = if ($null -eq $LASTEXITCODE) { 1 } else { $LASTEXITCODE }; \
            [IO.File]::WriteAllText($env:ZERO_EXIT + '.part', [string]$code); \
            Move-Item -Force -LiteralPath ($env:ZERO_EXIT + '.part') -Destination $env:ZERO_EXIT";
        let start = |flags: u32| -> std::io::Result<std::process::Child> {
            let printed = std::fs::File::create(&out)?;
            let mut start = std::process::Command::new(&shell);
            start
                .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", waiter])
                .env("ZERO_ASK_ID", id)
                .env("ZERO_SHELL", &shell)
                .env("ZERO_RUN", crate::images::base64(&encoded))
                .env("ZERO_EXIT", &exit)
                .env("TERM", "dumb")
                .stdin(std::process::Stdio::null())
                .stderr(printed.try_clone()?)
                .stdout(printed)
                .creation_flags(crate::process::CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | crate::sys::CREATE_SUSPENDED | flags);
            if let Some(cwd) = cwd {
                start.current_dir(cwd);
            }
            start.spawn()
        };
        // A job that refuses breakaway (one Task Scheduler made) refuses the flag: started in it then, as replace_self.
        let mut waiter = start(CREATE_BREAKAWAY_FROM_JOB).or_else(|_| start(0)).map_err(|e| format!("The command didn't start: {e}"))?;
        let name = crate::sys::job_name(&self.dir, &format!("run-{id}"));
        if let Err(error) = crate::sys::into_job(Some(&name), waiter.as_raw_handle(), waiter.id()) {
            let _ = waiter.kill();
            return Err(format!("The command didn't start: {error}"));
        }
        if let Err(error) = std::fs::write(&pid, waiter.id().to_string()) {
            crate::sys::end_job(&name);
            return Err(format!("The command didn't start: {error}"));
        }
        Ok(format!("file:{id}"))
    }

    /// The run's output file and the file its exit code lands in.
    pub fn files(&self, handle: &str) -> Option<(PathBuf, PathBuf)> {
        let name = handle.strip_prefix("file:")?;
        Some((self.dir.join(format!("{name}.out")), self.dir.join(format!("{name}.exit"))))
    }

    /// Whether something still runs it: false once it has ended, or nothing knows of it any more.
    pub async fn alive(&self, handle: &str) -> bool {
        #[cfg(unix)]
        return handle.strip_prefix("file:").and_then(|id| self.pid(id)).is_some_and(|pid| signal(pid, "-0"));
        #[cfg(windows)]
        return handle.strip_prefix("file:").and_then(|id| self.pid(id)).is_some_and(crate::sys::alive);
    }

    /// Stops it: the user cancelled the run.
    pub async fn stop(&self, handle: &str) {
        let Some(pid) = handle.strip_prefix("file:").and_then(|id| self.pid(id)) else { return };
        // Its job, all at once; the tree from the waiter where the job is gone (a run from before jobs).
        #[cfg(windows)]
        {
            let id = handle.trim_start_matches("file:");
            if !crate::sys::end_job(&crate::sys::job_name(&self.dir, &format!("run-{id}"))) {
                crate::sys::kill(-(pid as i32), crate::sys::SIGKILL);
            }
        }
        #[cfg(unix)]
        self.stop_unix(handle, pid).await;
    }

    #[cfg(unix)]
    async fn stop_unix(&self, handle: &str, pid: u32) {
        // Everything under it, held still so none goes on to what's next, asked to stop, then made to: its
        // shell is an interactive one (`zsh -lic`), which ignores a polite stop, and signalled only it and its
        // own children, the command's went on.
        let group = handle.strip_prefix("file:").and_then(|id| self.number(id, "pgid")).filter(|&g| g > 1).map(|g| g as i32);
        let all = |signal| {
            if let Some(group) = group {
                crate::sys::kill(-group, signal);
            }
        };
        #[cfg(unix)]
        all(libc::SIGSTOP);
        let tree = tree(pid);
        // A walk that found nothing under its shell (while it runs there's always its login shell) saw nothing: no
        // pgrep, or it's refused. Then the group goes whole, at once, rather than its shell alone.
        if tree.len() == 1 && group.is_some() {
            return all(crate::sys::SIGKILL);
        }
        for &p in &tree {
            signal(p, "-STOP");
        }
        // The shells (whatever has a process under it) go at once: asked politely, an interactive one ignored
        // it, and as soon as the command under it ended it went on to the next one (`sleep 3; touch x`
        // touched x before the KILL below came). Then the commands themselves are asked to stop.
        let parents: Vec<u32> = tree.iter().copied().filter(|&p| has_children(p)).collect();
        for &p in &parents {
            signal(p, "-KILL");
        }
        for &p in tree.iter().filter(|p| !parents.contains(p)) {
            signal(p, "-TERM");
            signal(p, "-CONT");
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        for &p in &tree {
            if signal(p, "-0") {
                signal(p, "-KILL");
            }
        }
        all(crate::sys::SIGKILL);
    }

    /// Let go of, once its outcome is kept on its ask: its files gone.
    pub async fn release(&self, handle: &str) {
        // Its job let go of (read before its pid file goes): ended, so nothing in it needs ending.
        #[cfg(windows)]
        if let Some(pid) = handle.strip_prefix("file:").and_then(|id| self.pid(id)) {
            crate::sys::forget_job(pid);
        }
        if let Some((out, exit)) = self.files(handle) {
            let _ = std::fs::remove_file(&out);
            let _ = std::fs::remove_file(&exit);
            let _ = std::fs::remove_file(out.with_extension("pid"));
            let _ = std::fs::remove_file(out.with_extension("pgid"));
        }
    }

    fn pid(&self, id: &str) -> Option<u32> {
        self.number(id, "pid")
    }

    fn number(&self, id: &str, file: &str) -> Option<u32> {
        std::fs::read_to_string(self.dir.join(format!("{id}.{file}"))).ok()?.trim().parse().ok()
    }
}

/// PowerShell 7 (`pwsh`) where it's on the user's PATH, else Windows PowerShell, which every Windows has.
#[cfg(windows)]
fn powershell() -> std::path::PathBuf {
    std::env::split_paths(&crate::adapter::login_path())
        .map(|folder| folder.join("pwsh.exe"))
        .find(|pwsh| pwsh.is_file())
        .unwrap_or_else(|| "powershell".into())
}

/// Whether a process has any under it, by `pgrep` as `tree` (`ps` is refused inside a task's profile).
#[cfg(unix)]
fn has_children(pid: u32) -> bool {
    std::process::Command::new("/usr/bin/pgrep").args(["-P", &pid.to_string()]).output().is_ok_and(|found| !found.stdout.is_empty())
}

/// A process and all under it.
pub(crate) fn tree(pid: u32) -> Vec<u32> {
    let mut all = vec![pid];
    let mut next = 0;
    while next < all.len() {
        let parent = all[next].to_string();
        next += 1;
        let Ok(found) = std::process::Command::new("/usr/bin/pgrep").args(["-P", &parent]).output() else { continue };
        all.extend(String::from_utf8_lossy(&found.stdout).lines().filter_map(|l| l.trim().parse::<u32>().ok()));
    }
    all
}

pub(crate) fn signal(pid: u32, which: &str) -> bool {
    std::process::Command::new("/bin/kill")
        .args([which, &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// How often a run's files are read.
pub const POLL: Duration = Duration::from_millis(250);

/// A terminal's output as text: escape sequences (colours, cursor moves, titles) dropped, CRLF and a lone CR as a
/// newline. `carry` keeps what a read cut off mid-sequence (an escape, a UTF-8 character) for the next.
pub fn plain(carry: &mut Vec<u8>, bytes: &[u8]) -> String {
    let mut input = std::mem::take(carry);
    input.extend_from_slice(bytes);
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        match input[i] {
            0x1b => {
                let Some(&next) = input.get(i + 1) else { break };
                let end = match next {
                    // CSI: parameters, then a final byte.
                    b'[' => input[i + 2..].iter().position(|b| (0x40..=0x7e).contains(b)).map(|at| i + 2 + at + 1),
                    // OSC: to BEL, or ESC \.
                    b']' => (i + 2..input.len())
                        .find(|&j| input[j] == 0x07 || (input[j] == 0x1b && input.get(j + 1) == Some(&b'\\')))
                        .map(|j| if input[j] == 0x07 { j + 1 } else { j + 2 }),
                    // A character set (ESC ( B) takes one more byte; anything else is the escape and its letter.
                    b'(' | b')' => (i + 2 < input.len()).then_some(i + 3),
                    _ => Some(i + 2),
                };
                match end {
                    Some(end) => i = end,
                    None => break,
                }
                continue;
            }
            b'\r' => {
                if input.get(i + 1) == Some(&b'\n') {
                    i += 1;
                    continue;
                }
                if i + 1 == input.len() {
                    break;
                }
                out.push(b'\n');
            }
            b'\n' | b'\t' => out.push(input[i]),
            byte if byte < 0x20 || byte == 0x7f => {}
            byte => out.push(byte),
        }
        i += 1;
    }
    carry.extend_from_slice(&input[i..]);
    // A character cut off at the end waits for the rest of it.
    let whole = match std::str::from_utf8(&out) {
        Ok(_) => out.len(),
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        Err(_) => out.len(),
    };
    let mut rest = out.split_off(whole);
    rest.extend_from_slice(carry);
    *carry = rest;
    String::from_utf8_lossy(&out).into_owned()
}
