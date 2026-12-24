//! What wakes a task: commands and files watched for it, reminders and schedules.

use super::*;

impl Daemon {
    /// Watches kept from before a restart carry on from where they'd read to; wakes kept are armed again, any already
    /// due told now.
    pub(super) fn carry_on_watches_and_wakes(&self) {
        let kept: Vec<(String, bool)> = self.watches.lock().unwrap().values().map(|w| (w.id.clone(), w.command.is_some())).collect();
        *self.carried_watches.lock().unwrap() = kept.iter().map(|(id, _)| id.clone()).collect();
        for (id, command) in kept {
            if command { self.follow_command(id) } else { self.follow_file(id) }
        }
        let due: Vec<crate::schedules::Schedule> = self.schedules.lock().unwrap().clone();
        for schedule in due {
            self.arm(schedule)
        }
    }

    /// The watches kept from before a restart, followed again as this zerod opened.
    pub fn carried_watches(&self) -> Vec<String> {
        self.carried_watches.lock().unwrap().clone()
    }

    /// Runs `command` in the session's folder and, when it ends, tells the session how: "wake me when CI finishes"
    /// without a polling loop. Asked by the task itself (`from_task`), it runs under the task's own profile, as
    /// anything else the task runs (process::limits_of); the user's own watch for it runs as theirs.
    pub fn watch(&self, id: &str, command: &str, from_task: bool) -> Result<(), String> {
        let conversation = self.get(id).ok_or_else(|| format!("No session {id}"))?;
        let (cwd, limits) = (PathBuf::from(&conversation.cwd), process::limits_of(&conversation, from_task));
        // ponytail: Windows has no detached start yet (servers neither): there the watch is held in memory, and lost
        // with a restart, as it was everywhere before.
        #[cfg(windows)]
        {
            let (me, id, command) = (self.me.clone(), id.to_string(), command.to_string());
            tokio::spawn(async move {
                let (code, printed) = process::run(&command, &cwd, &id, limits).await;
                let how = code.map(|c| format!("with exit {c}")).unwrap_or_else(|| "when it was stopped".into());
                let words = if printed.is_empty() {
                    format!("`{command}` finished {how} and printed nothing.")
                } else {
                    format!("`{command}` finished {how}:\n{printed}")
                };
                if let Some(daemon) = me.upgrade() {
                    daemon.tell(&id, crate::model::from_line("zero", &words))
                }
            });
            Ok(())
        }
        #[cfg(unix)]
        self.watch_detached(id, command, &cwd, limits)
    }

    #[cfg(unix)]
    fn watch_detached(&self, id: &str, command: &str, cwd: &Path, limits: Option<crate::model::Permissions>) -> Result<(), String> {
        // Within the task's limits or not at all: a profile that can't be written refuses the command, said as before.
        let profile = match limits.map(crate::seatbelt::limits) {
            Some(Err(why)) => {
                self.tell(id, crate::model::from_line("zero", &format!("`{command}` finished when it was stopped:\nrefused: {why}")));
                return Ok(());
            }
            Some(Ok(profile)) => profile,
            None => None,
        };
        // Detached, its output and exit code in files, so zerod's restart neither cuts it off nor loses its end.
        let watch = crate::watches::Watch {
            id: new_id(),
            session: id.into(),
            file: self.home.join("watched").join(format!("{}.out", new_id())),
            command: Some(command.into()),
            ..Default::default()
        };
        std::fs::create_dir_all(self.home.join("watched")).map_err(|e| e.to_string())?;
        let mut env = process::environment(std::env::vars(), id);
        env.extend(crate::git::variables(cwd));
        let argv = process::shell_command(command, profile.as_deref(), id);
        process::detached(&argv, cwd, &env, &watch.file, &watch.file.with_extension("exit"))
            .map_err(|why| format!("`{command}` didn't start: {why}"))?;
        let key = watch.id.clone();
        self.watches.lock().unwrap().insert(key.clone(), watch);
        self.keep_watches();
        self.follow_command(key);
        Ok(())
    }

    /// Waits for a watched command's exit code to land, then tells its session how it ended and what it printed last.
    fn follow_command(&self, id: String) {
        let me = self.me.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(crate::watches::poll().min(Duration::from_millis(500))).await;
                let Some(daemon) = me.upgrade() else { return };
                let Some(watch) = daemon.watches.lock().unwrap().get(&id).cloned() else { return };
                let exit = watch.file.with_extension("exit");
                let Ok(code) = std::fs::read_to_string(&exit) else { continue };
                let printed = String::from_utf8_lossy(&std::fs::read(&watch.file).unwrap_or_default()).into_owned();
                let tail: String = printed.chars().rev().take(2000).collect::<Vec<_>>().into_iter().rev().collect();
                let (command, tail) = (watch.command.unwrap_or_default(), tail.trim().to_string());
                let how = code.trim().parse::<i32>().map(|c| format!("with exit {c}")).unwrap_or_else(|_| "when it was stopped".into());
                let words = if tail.is_empty() {
                    format!("`{command}` finished {how} and printed nothing.")
                } else {
                    format!("`{command}` finished {how}:\n{tail}")
                };
                let _ = daemon.unwatch(&id);
                let _ = std::fs::remove_file(&watch.file);
                let _ = std::fs::remove_file(&exit);
                if daemon.session(&watch.session).is_ok() {
                    daemon.tell(&watch.session, crate::model::from_line("zero", &words))
                }
                return;
            }
        });
    }

    /// Watches the watch's file for its session from now on (watches.rs): lines with any of its `alerts` told with what
    /// led up to them, at most one alert a minute; the file not growing for `quiet` minutes told once; a line with
    /// `done` told, and the watch ended. Its id and how far it's read are zerod's. Its id.
    pub fn watch_file(&self, watch: crate::watches::Watch) -> Result<String, String> {
        self.session(&watch.session)?;
        let offset = std::fs::metadata(&watch.file).map_err(|e| format!("Can't watch {}: {e}", watch.file.display()))?.len();
        let alerts: Vec<String> = watch.alerts.into_iter().filter(|a| !a.is_empty()).collect();
        if alerts.is_empty() && watch.done.is_none() && watch.quiet.is_none() {
            return Err("Watch it for what? --alert TEXT, --until TEXT or --quiet MINUTES".into());
        }
        if let Some(short) = alerts.iter().chain(watch.done.iter()).find(|text| text.trim().chars().count() < 3) {
            return Err(format!("`{short}` is in almost every line: watch for text only that line has"));
        }
        let watch = crate::watches::Watch { id: crate::ask::new_id(), alerts, offset, ..watch };
        crate::watches::Reading::new(&watch)?;
        let id = watch.id.clone();
        self.watches.lock().unwrap().insert(id.clone(), watch);
        self.keep_watches();
        self.follow_file(id.clone());
        Ok(id)
    }

    /// The watches, of `session` or everyone's.
    pub fn watches(&self, session: Option<&str>) -> Vec<crate::watches::Watch> {
        let mut all: Vec<_> = self.watches.lock().unwrap().values().filter(|w| session.is_none_or(|s| w.session == s)).cloned().collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all
    }

    pub fn unwatch(&self, id: &str) -> Result<(), String> {
        self.watches.lock().unwrap().remove(id).ok_or_else(|| format!("No watch {id}"))?;
        self.keep_watches();
        Ok(())
    }

    fn keep_watches(&self) {
        let all: Vec<_> = self.watches.lock().unwrap().values().cloned().collect();
        crate::watches::keep(&self.home, &all);
    }

    /// Reads a watch's file as it grows, until the watch is stopped or its file says it's done.
    fn follow_file(&self, id: String) {
        let me = self.me.clone();
        tokio::spawn(async move {
            use std::io::{Read, Seek};
            let Some(first) = me.upgrade().and_then(|daemon| daemon.watches.lock().unwrap().get(&id).cloned()) else { return };
            let Ok(mut reading) = crate::watches::Reading::new(&first) else { return };
            let mut alerted = std::time::Instant::now().checked_sub(crate::watches::COOL_DOWN).unwrap_or_else(std::time::Instant::now);
            let (mut grew, mut said_quiet, mut kept) = (std::time::Instant::now(), false, std::time::Instant::now());
            loop {
                tokio::time::sleep(crate::watches::poll()).await;
                let Some(daemon) = me.upgrade() else { return };
                let Some(mut watch) = daemon.watches.lock().unwrap().get(&id).cloned() else { return };
                // Its task archived: nobody to tell.
                if daemon.session(&watch.session).is_err() {
                    let _ = daemon.unwatch(&id);
                    return;
                }
                let length = std::fs::metadata(&watch.file).map(|m| m.len()).unwrap_or(watch.offset);
                // Started again (truncated or replaced): from its top.
                if length < watch.offset {
                    watch.offset = 0
                }
                if length > watch.offset {
                    let mut bytes = vec![];
                    if let Ok(mut file) = std::fs::File::open(&watch.file)
                        && file.seek(std::io::SeekFrom::Start(watch.offset)).is_ok()
                    {
                        let _ = file.take(crate::watches::CHUNK).read_to_end(&mut bytes);
                    }
                    watch.offset += bytes.len() as u64;
                    reading.read(&watch, &String::from_utf8_lossy(&bytes));
                    (grew, said_quiet) = (std::time::Instant::now(), false);
                    if let Some(kept_watch) = daemon.watches.lock().unwrap().get_mut(&id) {
                        kept_watch.offset = watch.offset
                    }
                    if kept.elapsed() > Duration::from_secs(30) {
                        daemon.keep_watches();
                        kept = std::time::Instant::now()
                    }
                }
                if !reading.hits.is_empty() && alerted.elapsed() >= crate::watches::COOL_DOWN {
                    let hits = std::mem::take(&mut reading.hits);
                    daemon.tell(&watch.session, crate::model::from_line("zero", &watch.alert(&hits, reading.latest.as_deref())));
                    alerted = std::time::Instant::now();
                }
                if let Some(line) = reading.done.take() {
                    daemon.tell(&watch.session, crate::model::from_line("zero", &watch.finished(&line)));
                    let _ = daemon.unwatch(&id);
                    return;
                }
                if let Some(minutes) = watch.quiet
                    && !said_quiet
                    && grew.elapsed() >= Duration::from_secs(minutes * 60)
                {
                    daemon.tell(&watch.session, crate::model::from_line("zero", &watch.quieted(reading.latest.as_deref())));
                    said_quiet = true;
                }
            }
        });
    }

    /// Tells the session `text` after `after`. ponytail: held in memory, so a daemon restart forgets it; keep it on disk
    /// beside pending.json if reminders start spanning restarts.
    pub fn remind(&self, id: &str, after: Duration, text: &str) -> Result<(), String> {
        self.schedule(id, now() + after.as_secs() as i64, text).map(|_| ())
    }

    /// Wakes `id` at `at` (seconds since 1970) with `text`: kept on disk, told as Zero's word when due.
    pub fn schedule(&self, id: &str, at: i64, text: &str) -> Result<crate::schedules::Schedule, String> {
        self.session(id)?;
        let text = text.trim();
        if text.is_empty() {
            return Err("Schedule it with what for: the words to hear then".into());
        }
        let schedule = crate::schedules::Schedule { id: new_id(), session: id.into(), at, text: text.into() };
        self.schedules.lock().unwrap().push(schedule.clone());
        self.keep_schedules();
        self.arm(schedule.clone());
        Ok(schedule)
    }

    /// The wakes scheduled, soonest first: `session`'s, or everyone's.
    pub fn schedules(&self, session: Option<&str>) -> Vec<crate::schedules::Schedule> {
        let mut list: Vec<_> =
            self.schedules.lock().unwrap().iter().filter(|s| session.is_none_or(|id| s.session == id)).cloned().collect();
        list.sort_by_key(|s| s.at);
        list
    }

    pub fn unschedule(&self, schedule: &str) -> Result<(), String> {
        let mut list = self.schedules.lock().unwrap();
        let before = list.len();
        list.retain(|s| s.id != schedule);
        if list.len() == before {
            return Err(format!("Nothing is scheduled as {schedule}"));
        }
        drop(list);
        self.keep_schedules();
        Ok(())
    }

    /// When `id` next wakes, for its board row.
    pub fn next_wake(&self, id: &str) -> Option<i64> {
        self.schedules.lock().unwrap().iter().filter(|s| s.session == id).map(|s| s.at).min()
    }

    /// When Zero next wakes the task: a schedule of its own, or, stopped at a limit, a minute after it resets.
    pub fn wakes(&self, id: &str) -> Option<i64> {
        let limited = self.session(id).is_ok_and(|s| s.attention() == Attention::Limited);
        let reset = limited.then(|| self.resets.lock().unwrap().get(id).map(|at| at + 60)).flatten();
        self.next_wake(id).into_iter().chain(reset).min()
    }

    fn keep_schedules(&self) {
        crate::schedules::keep(&self.home, &self.schedules.lock().unwrap())
    }

    /// Told when due, if it's still scheduled then (not taken back); once.
    fn arm(&self, schedule: crate::schedules::Schedule) {
        let me = self.me.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs((schedule.at - now()).max(0) as u64)).await;
            let Some(daemon) = me.upgrade() else { return };
            let still = {
                let mut list = daemon.schedules.lock().unwrap();
                let before = list.len();
                list.retain(|s| s.id != schedule.id);
                list.len() < before
            };
            if !still {
                return;
            }
            daemon.keep_schedules();
            daemon.tell_from_zero(&schedule.session, &schedule.told(now()));
        });
    }
}
