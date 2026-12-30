//! Where the user's commands run (`zero run`, a production deploy say): somewhere a restart of zerod can't reach, their
//! output and exit code going to files that zerod follows, and that a zerod started again picks up: detached from
//! zerod in a shell of their own. Never as zerod's own children: its restart would cut them off mid-run.

use std::path::PathBuf;
use std::time::Duration;

pub struct Runs {
    /// Where runs keep their output, exit code and process id.
    dir: PathBuf,
    /// How a run's `sudo` asks for its password, once given (askpass_via).
    askpass: std::sync::OnceLock<Askpass>,
    /// What starts the helper in tests, where no sudo can: the program its parent runs, and whether as root.
    sudo: std::sync::OnceLock<(PathBuf, bool)>,
}

/// A run's askpass: the helper program (`zerod askpass`) and zerod's socket it asks on; what a process must meet to be
/// that helper, and whether it has the hardened runtime. Its signature is read on macOS alone, and Windows has no sudo.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct Askpass {
    helper: PathBuf,
    socket: PathBuf,
    requirement: Option<String>,
    hardened: bool,
}

/// `sudo` for a run, first on its PATH: sudo reads a password from a terminal, and a run has none, so it asks through
/// SUDO_ASKPASS (-A) instead. Not with -S (the password on stdin), which sudo refuses beside -A.
#[cfg(unix)]
const SUDO: &str = "#!/bin/sh\nfor arg; do case $arg in --) break ;; -S | --stdin | -[!-]*S*) exec /usr/bin/sudo \"$@\" ;; -*) ;; *) break ;; esac; done\nexec /usr/bin/sudo -A \"$@\"\n";
/// SUDO_ASKPASS, which sudo runs with its prompt alone: zerod's own askpass.
#[cfg(unix)]
const ASKPASS: &str = "#!/bin/sh\nexec \"$ZERO_ASKPASS_HELPER\" askpass \"$@\"\n";

impl Runs {
    pub fn new(dir: PathBuf) -> Runs {
        Runs { dir, askpass: Default::default(), sudo: Default::default() }
    }

    /// Runs' `sudo` asks the user for its password through `helper` (`zerod askpass`) on zerod's `socket`: given once,
    /// at start, when the helper's signature is read (it's this very program, so what runs now).
    pub fn askpass_via(&self, helper: PathBuf, socket: PathBuf) {
        #[cfg(target_os = "macos")]
        let (requirement, hardened) = crate::peer::requirement_of(&helper).map_or((None, false), |(r, h)| (Some(r), h));
        #[cfg(not(target_os = "macos"))]
        let (requirement, hardened) = (None, false);
        let _ = self.askpass.set(Askpass { helper, socket, requirement, hardened });
    }

    /// For tests, where nothing can be sudo: the program that stands in for it as the helper's parent, and whether it
    /// must run as root.
    pub fn stand_in_for_sudo(&self, program: PathBuf, as_root: bool) {
        let _ = self.sudo.set((program, as_root));
    }

    /// Whether a run's helper has the hardened runtime: without it, the run could read what the user types from it.
    pub fn askpass_hardened(&self) -> bool {
        self.askpass.get().is_some_and(|a| a.hardened)
    }

    /// Whether the process the audit token names may have run `id`'s password: Zero's helper program, whose parent is
    /// sudo running as root, under that run. No process of the user's makes a root sudo but by running sudo, which
    /// reads the helper's answer itself: a command of the run that calls the helper, or asks with the token, gets
    /// nothing. Why not, else.
    pub fn sudos_helper(&self, id: &str, peer: Option<[u32; 8]>) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let askpass = self.askpass.get().ok_or("runs have no askpass here")?;
            let token = peer.ok_or("the kernel named no peer")?;
            let requirement = askpass.requirement.as_deref().ok_or("Zero couldn't read its helper's signature")?;
            if !crate::peer::peer_meets(token, requirement) {
                return Err("only Zero's askpass helper asks for a password".into());
            }
            let pid = token[5] as i32;
            let parent = crate::peer::parent(pid).ok_or("its parent is gone")?;
            let (sudo, as_root) = self.sudo.get().cloned().unwrap_or(("/usr/bin/sudo".into(), true));
            if crate::peer::program_of(parent) != Some(sudo) || (as_root && crate::peer::acts_as(parent) != Some(0)) {
                return Err("only sudo, running as root, asks for a password through it".into());
            }
            let run = self.pid(id).ok_or("its run is gone")?;
            if !crate::peer::descends_from(pid, run as i32) {
                return Err("its sudo isn't under that run".into());
            }
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (id, peer);
            Err("a run's sudo asks for a password on its card on a Mac only".into())
        }
    }

    /// Starts `command` for ask `id`, in `cwd`: the handle to find it by again ("file:<id>"). `token` is its askpass's.
    pub async fn start(&self, id: &str, command: &str, cwd: Option<&str>, token: &str) -> Result<String, String> {
        #[cfg(windows)]
        return {
            let _ = token;
            self.start_windows(id, command, cwd)
        };
        #[cfg(unix)]
        self.start_unix(id, command, cwd, token)
    }

    /// The folder with a run's `sudo` and its SUDO_ASKPASS: written when they aren't there as they should be, never
    /// over one another run may be starting.
    #[cfg(unix)]
    fn askpass_bin(&self) -> std::io::Result<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        let bin = self.dir.join("bin");
        std::fs::create_dir_all(&bin)?;
        for (name, script) in [("sudo", SUDO), ("askpass", ASKPASS)] {
            let path = bin.join(name);
            if std::fs::read_to_string(&path).is_ok_and(|kept| kept == script) {
                continue;
            }
            let part = bin.join(format!("{name}.part"));
            std::fs::write(&part, script)?;
            std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
            std::fs::rename(&part, &path)?;
        }
        Ok(bin)
    }

    #[cfg(unix)]
    fn start_unix(&self, id: &str, command: &str, cwd: Option<&str>, token: &str) -> Result<String, String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        // `sudo` first on PATH, after the login shell's files have set it (macOS's path_helper puts /usr/bin first).
        let askpass = self.askpass.get().map(|a| self.askpass_bin().map(|bin| (&a.helper, &a.socket, bin)));
        let askpass = askpass.transpose().map_err(|e| format!("The command didn't start: {e}"))?;
        let sudo_first = if askpass.is_some() { "export PATH=\"$ZERO_ASKPASS_BIN:$PATH\"; " } else { "" };
        let shell = format!("export ZERO_ASK_ID={id}; {sudo_first}{command}");
        let (out, exit, pid) =
            (self.dir.join(format!("{id}.out")), self.dir.join(format!("{id}.exit")), self.dir.join(format!("{id}.pid")));
        // The run under a shell forked off one that exits at once (pre_exec below): launchd takes it on, so nothing of
        // zerod's ends it. Not a shell's `&`, which starts its job with SIGINT ignored for good: no script in it could
        // trap Zero's SIGINT (stop_gently), nor a Ctrl-C. The exit code lands whole (written aside, then moved), so a
        // half-written one is never read; the waiter outlives Zero's SIGINT and SIGTERM to write it, caught, not
        // ignored, so the run's own are as they always are.
        let script = r#"trap : INT TERM; "$ZERO_SHELL" $ZERO_SHELL_FLAGS "$ZERO_RUN" < /dev/null > "$ZERO_OUT" 2>&1; echo $? > "$ZERO_EXIT.part"; mv "$ZERO_EXIT.part" "$ZERO_EXIT""#;
        let mut start = std::process::Command::new("/bin/sh");
        start
            .args(["-c", script])
            .env("ZERO_RUN", &shell)
            .env("ZERO_SHELL", crate::adapter::shell().0)
            .env("ZERO_SHELL_FLAGS", crate::adapter::shell().1)
            .env("ZERO_OUT", &out)
            .env("ZERO_EXIT", &exit)
            .env("TERM", "dumb")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        // In its environment, not its command line, which other users see in `ps`. The user's own processes can read
        // it (`ps eww`): the token only says which run asks, and zerod gives the password to sudo's helper alone
        // (sudos_helper).
        if let Some((helper, socket, bin)) = askpass {
            start
                .env("SUDO_ASKPASS", bin.join("askpass"))
                .env("ZERO_ASKPASS_BIN", bin)
                .env("ZERO_ASKPASS_HELPER", helper)
                .env("ZERO_ASKPASS_SOCKET", socket)
                .env("ZERO_ASKPASS_TOKEN", token);
        }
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
        // Then forked again: the first child writes the run's pid and exits, and the run goes on under launchd.
        let pid_file = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(pid.as_os_str())).map_err(|e| e.to_string())?;
        // Safety: setsid, signal, fork, open, write, close and _exit are async-signal-safe, and the path was made
        // before the fork.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut start, move || {
                // Or it doesn't start: the group id kept for Stop would name no group.
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // A run's Ctrl-C and quit as a terminal's are, whatever zerod's.
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                libc::signal(libc::SIGQUIT, libc::SIG_DFL);
                match libc::fork() {
                    -1 => Err(std::io::Error::last_os_error()),
                    0 => Ok(()),
                    run => {
                        let (mut digits, mut at, mut left) = ([0u8; 12], 12, run as u32);
                        while at == 12 || left > 0 {
                            at -= 1;
                            digits[at] = b'0' + (left % 10) as u8;
                            left /= 10;
                        }
                        let fd = libc::open(pid_file.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o600 as libc::c_uint);
                        let written = fd >= 0 && libc::write(fd, digits[at..].as_ptr().cast(), 12 - at) == (12 - at) as isize;
                        if fd >= 0 {
                            libc::close(fd);
                        }
                        libc::_exit(if written { 0 } else { 1 })
                    }
                }
            })
        };
        crate::process::expendable(&mut start);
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

    /// Stopped as a terminal's Ctrl-C would, for a run at Zero's time limit: its group asked (SIGINT), so a script can
    /// let go of what it holds, then told (SIGTERM), each `grace` apart, then made to (`stop`). What it took, in words.
    /// ponytail: macOS runs under an interactive zsh, which ignores SIGTERM: a run that ignores SIGINT may go on to its
    /// next command before the SIGKILL.
    pub async fn stop_gently(&self, handle: &str, grace: Duration) -> String {
        #[cfg(unix)]
        {
            let group = handle.strip_prefix("file:").and_then(|id| self.number(id, "pgid")).filter(|&g| g > 1).map(|g| g as i32);
            let apart = crate::stuck::span(grace.as_secs());
            // ponytail: a run from before groups were kept (no pgid file) is asked nothing, only stopped at the end.
            for signal in [libc::SIGINT, crate::sys::SIGTERM] {
                if let Some(group) = group {
                    crate::sys::kill(-group, signal);
                }
                let since = tokio::time::Instant::now();
                while since.elapsed() < grace {
                    tokio::time::sleep(POLL.min(grace)).await;
                    if self.files(handle).is_none_or(|(_, exit)| exit.exists()) || !self.alive(handle).await {
                        // What it left in the background goes with it, as with any stop: started with SIGINT
                        // ignored, a `&` job outlives it.
                        if let Some(group) = group {
                            crate::sys::kill(-group, crate::sys::SIGKILL);
                        }
                        return match signal {
                            libc::SIGINT => "Zero sent it SIGINT, and it ended".into(),
                            _ => format!("Zero sent it SIGINT, then SIGTERM {apart} later, and it ended"),
                        };
                    }
                }
            }
            self.stop(handle).await;
            format!("Zero sent it SIGINT, then SIGTERM, then SIGKILL, {apart} apart")
        }
        #[cfg(windows)]
        {
            let _ = grace;
            self.stop(handle).await;
            "Zero ended its job (Windows has no signal to ask it first)".into()
        }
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

/// `zerod askpass [prompt]`, a run's SUDO_ASKPASS (Runs::start): asks zerod for the user's password with its run's
/// token, and prints it for sudo alone. Refused, cancelled or the run gone: exit 1, and sudo fails cleanly.
/// How long sudo's askpass helper asks again when zerod cut it off or isn't there (a restart).
#[cfg(unix)]
const ASK_AGAIN: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// And when no zerod answers at all.
#[cfg(unix)]
const GONE_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(unix)]
const CUT: &str = "Zero closed the connection";
#[cfg(unix)]
const GONE: &str = "Zero isn't there: ";

#[cfg(unix)]
pub fn askpass() -> i32 {
    use std::io::{BufRead, Write};
    let (Some(socket), Ok(token)) = (std::env::var_os("ZERO_ASKPASS_SOCKET"), std::env::var("ZERO_ASKPASS_TOKEN")) else {
        eprintln!("zerod askpass: only a run Zero started asks this way");
        return 1;
    };
    let asked = || -> Result<zeroize::Zeroizing<String>, String> {
        let mut stream = std::os::unix::net::UnixStream::connect(&socket).map_err(|e| format!("{GONE}{e}"))?;
        // sudo's prompt stays here: the card says what asks in zerod's own words, which no command sets (`sudo -p`).
        let request = serde_json::json!({"id": 1, "op": "askpass", "args": {"token": token}});
        writeln!(stream, "{request}").map_err(|e| e.to_string())?;
        let mut lines = std::io::BufReader::new(stream);
        loop {
            let mut line = zeroize::Zeroizing::new(String::new());
            if lines.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err(CUT.into());
            }
            let Ok(answer) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            if answer["id"] != 1 {
                continue;
            }
            return match answer["result"]["answer"].as_str() {
                Some(password) => Ok(zeroize::Zeroizing::new(password.to_string())),
                None => Err(answer["error"].as_str().unwrap_or("Zero refused it").to_string()),
            };
        }
    };
    // A question a restart cut off is asked again of the new build, for up to ASK_AGAIN: sudo waits on it, and the
    // user's card comes back. No zerod at all is waited for GONE_WAIT only: a restart's takes a moment, and sudo isn't
    // held up long by a Zero that is down. An answer or a refusal is final.
    let started = std::time::Instant::now();
    let mut gone_since = None;
    let answer = loop {
        let answer = asked();
        match &answer {
            Err(why) if why == CUT && started.elapsed() < ASK_AGAIN => gone_since = None,
            Err(why) if why.starts_with(GONE) && gone_since.get_or_insert_with(std::time::Instant::now).elapsed() < GONE_WAIT => {}
            _ => break answer,
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    match answer {
        Ok(password) => {
            let mut out = std::io::stdout();
            if out.write_all(password.as_bytes()).and_then(|_| out.write_all(b"\n")).and_then(|_| out.flush()).is_ok() { 0 } else { 1 }
        }
        Err(why) => {
            eprintln!("zerod askpass: {why}");
            1
        }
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
