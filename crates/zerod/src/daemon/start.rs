//! Starting tasks: one of its own, or a lead's worker, checked, given its conversation, and its first turn begun.

use super::*;
use serde_json::{Value, json};

impl Daemon {
    /// The repository a new task starts in (run_rules::start_repo), for one an agent made (`maker`) only when it is its
    /// maker's own: a folder the agent picked, with a repository it made there, starts with none. The user's: what's there.
    pub(crate) fn believed_start(&self, cwd: &str, maker: Option<&str>) -> crate::model::GitStart {
        let found = crate::run_rules::start_repo(cwd);
        match maker {
            Some(maker) if self.get(maker).and_then(|m| m.git_start).as_ref() != Some(&found) => crate::model::GitStart::None,
            _ => found,
        }
    }

    /// A session of its own (no lead) with `prompt` as its first turn; returns its id at once, while the runtime starts.
    pub fn start(&self, provider: Provider, prompt: &str, options: Options) -> Result<String, String> {
        self.create(provider, prompt, Options { parent: None, ..options })
    }

    /// A worker of `lead`: in the lead's folder, with the lead's permissions, unless told otherwise.
    pub fn spawn(&self, lead: &str, provider: Provider, prompt: &str, options: Options) -> Result<String, String> {
        self.spawn_as(lead, provider, prompt, options, false)
    }

    /// A worker of `lead`, on its folder, mode, model and workspace unless told otherwise; `own`, the same but a task of
    /// its own beside it (a lead for each of a list of issues), whose end the session isn't told of.
    pub fn spawn_as(&self, lead: &str, provider: Provider, prompt: &str, mut options: Options, own: bool) -> Result<String, String> {
        let parent = self.get(lead).ok_or_else(|| format!("No session {lead} to lead it"))?;
        // The standalone's agents run on Claude: a worker on a CLI with no sign-in here would only fail once started.
        if crate::own::isolated() && provider != Provider::Claude && !self.signins.list().iter().any(|s| s.cli == provider) {
            return Err(format!("{} isn't set up in this Zero: start the worker with Claude", provider.title()));
        }
        options.cwd = options.cwd.or(Some(parent.cwd.clone()));
        options.maker = options.maker.or(Some(lead.into()));
        // Full access is never inherited: the lead's worker acts freely, inside its profile. But where there is no
        // profile to be inside (no sandbox on this machine), Full is all there is, and its worker is that too.
        let inherited = match parent.permissions {
            crate::model::Permissions::Full if !self.no_sandbox() => crate::model::Permissions::Unrestricted,
            permissions => permissions,
        };
        options.permissions = options.permissions.or(Some(inherited));
        // On its lead's model unless told otherwise: left to itself, the provider would start it on its own default.
        if provider == parent.provider {
            options.model = options.model.or(parent.model.clone());
            options.effort = options.effort.or(parent.effort.clone());
            options.advisor = options.advisor.or(parent.advisor.clone());
        }
        // The lead decides: its worker is in its workspace wherever the worker's folder is.
        options.workspace = options.workspace.or_else(|| Some(self.workspace_of(&parent)));
        options.parent = (!own).then(|| lead.to_string());
        let id = self.create(provider, prompt, options)?;
        if own {
            self.spawners.lock().unwrap().insert(id.clone(), lead.into());
        }
        Ok(id)
    }

    fn create(&self, provider: Provider, prompt: &str, mut options: Options) -> Result<String, String> {
        // No folder given: a new one of its own, made only once nothing else refuses it.
        let made = options.cwd.is_none();
        if made {
            options.cwd = Some(self.user_home().join("Zero").to_string_lossy().into_owned());
        }
        self.check_start(provider, prompt, &options, made)?;
        let id = match options.id.take() {
            Some(id) => self.claim_id(&id)?,
            None => own_id(&self.home)?,
        };
        let dir = self.home.join("sessions").join(&id);
        // A claimed id's folder goes if it doesn't start (only while empty, so never another's).
        let unclaim = |error: String| {
            let _ = std::fs::remove_dir(&dir);
            error
        };
        // Before anything else of it is made: a restart under way refuses it, one begun after it waits for its first turn.
        let first_turn = self.first_turn(&id).map_err(unclaim)?;
        if made {
            let folder =
                new_folder(&self.user_home().join("Zero"), prompt).map_err(|e| unclaim(format!("No folder for it in ~/Zero: {e}")))?;
            options.cwd = Some(folder.to_string_lossy().into_owned());
        }
        let (model, effort) = (options.model.as_deref(), options.effort.as_deref());
        let conversation = self.new_conversation(&id, provider, &options).map_err(unclaim)?;
        let session = Session::new(conversation.clone(), Some(dir.clone()), self.events.clone()).map_err(|e| unclaim(e.to_string()))?;
        session.prepare(&conversation);
        // The workspace it starts in, kept in its history as a move into it is: restarted, it's still there (only
        // memory had it, and a restart put it back in Zero).
        if conversation.workspace.is_some() {
            session.change(Change::Placed { workspace: conversation.workspace.clone() })
        }
        if conversation.advisor.is_some() {
            session.change(Change::Advised { advisor: conversation.advisor.clone() })
        }
        // The model it starts on, kept with it (Claude's thread is known already): resumed later, it starts on it again.
        if let (Some(thread), true) = (&conversation.thread, model.is_some() || effort.is_some()) {
            session.change(Change::Thread { thread: thread.clone(), model: model.map(Into::into), effort: effort.map(Into::into) });
        }
        let argv = provider.command(&conversation, false, model, effort);
        let transport = match self.start_cli(&conversation, &dir, &argv) {
            Ok(transport) => transport,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&dir);
                // Its own new folder held nothing but an empty repo.
                if made {
                    let _ = std::fs::remove_dir_all(&conversation.cwd);
                }
                return Err(format!("{} didn't start: {error}", provider.title()));
            }
        };
        self.add(session.clone());
        self.attention.lock().unwrap().insert(id.clone(), Attention::Starting);
        session.announce();
        if options.label.is_some() || options.ticket.is_some() {
            session.change(Change::Named { label: options.label.clone(), ticket: options.ticket.clone() })
        }
        start_first_turn(session.clone(), transport, prompt, &options, first_turn);
        // A task started without a name gets a short one from its first message: its title, which a name given to it
        // (by the user or its lead) goes before.
        if self.naming.load(Ordering::Relaxed) && provider == Provider::Claude && options.label.is_none() && options.parent.is_none() {
            let (prompt, cwd, id) = (prompt.to_string(), conversation.cwd.clone(), id.clone());
            tokio::spawn(async move {
                // A busy Mac (a Gatekeeper scan once held every process start) can keep the small model past its
                // minute, and the task kept its first five words for a name: asked again, three times in all.
                for attempt in 0..3 {
                    if attempt > 0 {
                        tokio::time::sleep(std::time::Duration::from_secs(30)).await
                    }
                    if session.summary().title.is_some() {
                        return;
                    }
                    if let Some(name) = crate::naming::name(&prompt, &cwd, &id).await {
                        if session.summary().title.is_none() {
                            session.change(Change::Title { title: Some(name) });
                        }
                        return;
                    }
                }
            });
        }
        Ok(id)
    }

    /// New tasks get names from a small model from here on (zerod's own start; tests don't, so spend nothing).
    pub fn name_tasks(&self) {
        self.naming.store(true, Ordering::Relaxed)
    }

    /// Its agents are the fake (`zerod serve --fake-agent`, the checks'): see `fake`.
    pub fn plays_fake(&self) {
        self.fake.store(true, Ordering::Relaxed)
    }

    pub fn fake(&self) -> bool {
        self.fake.load(Ordering::Relaxed)
    }

    /// This machine has nothing to hold a task in: said once by the real standalone as it starts where it writes no
    /// profile (main.rs: off macOS, or with the profile switched off). From then on a task starts at Full access
    /// only (`unheld`): Auto and Unrestricted promise limits there are none of here.
    pub fn has_no_sandbox(&self) {
        self.no_sandbox.store(true, Ordering::Relaxed)
    }

    pub fn no_sandbox(&self) -> bool {
        self.no_sandbox.load(Ordering::Relaxed)
    }

    /// Refused: a task below Full access on a machine with no sandbox, where it would run with no limits and read as
    /// limited.
    /// What an Auto task on Linux may have planted in its repository's git folder that its view can't hold
    /// (bwrap::unplant), taken away from outside, and the task told so: before it starts and as each turn ends.
    pub(super) fn unplant(&self, conversation: &crate::model::Conversation) {
        #[cfg(target_os = "linux")]
        if conversation.permissions == crate::model::Permissions::Auto && crate::seatbelt::armed() {
            for planted in crate::bwrap::unplant(&self.home.join("tmp"), &conversation.id) {
                let words = format!(
                    "Zero took away {}: git would have followed it outside this task's sandbox. Don't make it again.",
                    planted.display()
                );
                eprintln!("zerod: task {}: {words}", conversation.id);
                self.tell(&conversation.id, crate::model::from_line("zero", &words));
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = conversation;
    }

    pub(super) fn unheld(&self, permissions: crate::model::Permissions) -> Result<(), String> {
        if self.no_sandbox() && permissions != crate::model::Permissions::Full {
            return Err(crate::seatbelt::NO_SANDBOX.into());
        }
        Ok(())
    }

    /// The caller's id for a new task (`caller_id`), held by its folder made new: refused if a task, live or archived,
    /// has it.
    fn claim_id(&self, id: &str) -> Result<String, String> {
        caller_id(id)?;
        if self.session(id).is_ok() || self.home.join("archive").join(id).exists() {
            return Err(crate::ID_TAKEN.into());
        }
        let sessions = self.home.join("sessions");
        std::fs::create_dir_all(&sessions).map_err(|e| e.to_string())?;
        match std::fs::create_dir(sessions.join(id)) {
            Ok(()) => Ok(id.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(crate::ID_TAKEN.into()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Why a task can't start as asked: not in a folder, its provider at its usage limit (unless forced), nothing to
    /// do, or a workspace or sign-in that isn't there.
    fn check_start(&self, provider: Provider, prompt: &str, options: &Options, new_folder: bool) -> Result<(), String> {
        let cwd = options.cwd.as_deref().unwrap_or("");
        let folder = Path::new(cwd);
        if !new_folder && (!folder.is_absolute() || !folder.is_dir()) {
            return Err(format!("{cwd} isn't a folder"));
        }
        self.unheld(options.permissions.unwrap_or_default())?;
        // The limit a task last reported is its own account's: with another account free (or one asked for), the
        // new task starts as that one (new_conversation), so only a CLI with none free is refused.
        let free = options.signin.is_some() || self.signins.start_as(provider, now(), options.model.as_deref()).is_some();
        if !options.force
            && !free
            && let Some((_, usage)) =
                self.usage().into_iter().find(|(p, u)| *p == provider && u.limited && u.resets_at.is_none_or(|at| at > now()))
        {
            let left = usage.resets_at.map(|at| format!(" for {}", span(at - now()))).unwrap_or_default();
            return Err(format!("{} is at its usage limit{left}", provider.title()));
        }
        if prompt.trim().is_empty() && options.images.is_empty() {
            return Err("A session starts with something to do".into());
        }
        if let Some(workspace) = &options.workspace
            && !self.workspaces.exists(workspace)
        {
            return Err(format!("No workspace {workspace}"));
        }
        if let Some(signin) = &options.signin
            && self.signins.get(signin).is_none_or(|s| s.cli != provider)
        {
            return Err(format!("No {} sign-in {signin}", provider.title()));
        }
        Ok(())
    }

    /// A new task's conversation as its options say: where, with what permissions, under which lead and sign-in.
    fn new_conversation(&self, id: &str, provider: Provider, options: &Options) -> Result<Conversation, String> {
        let cwd = options.cwd.as_deref().unwrap_or("");
        let mut conversation = Conversation::new(id, provider, cwd);
        conversation.permissions = options.permissions.unwrap_or_default();
        conversation.parent = options.parent.clone();
        conversation.reports_to = options.reports_to.clone();
        conversation.workspace = options.workspace.clone();
        // None on a model its CLI said takes none: started so at once, not refused first.
        conversation.advisor = options.advisor.clone().filter(|_| !self.takes_no_advisor(options.model.as_deref()));
        // Chosen, else its lead's (a worker of the same CLI runs as its lead does), else the CLI's default.
        let lead = conversation
            .parent
            .as_deref()
            .and_then(|lead| self.get(lead))
            .filter(|lead| lead.provider == provider)
            .and_then(|lead| lead.signin);
        conversation.signin = options.signin.clone().or(lead).or_else(|| {
            // The default, or with it not free an account the user would have used so (signins.rs start_as).
            self.signins.start_as(provider, now(), options.model.as_deref()).or_else(|| self.signins.default_for(provider)).map(|s| s.id)
        });
        conversation.branch = branch(Path::new(cwd));
        conversation.git_start = Some(self.believed_start(cwd, options.maker.as_deref()));
        // Claude takes its conversation's id from Zero, so the session can be resumed even if it never answered.
        if provider == Provider::Claude {
            conversation.thread = Some(claude::new_session_id())
        }
        conversation.mcp = self.mcp_for(&conversation)?;
        conversation.plain_answers = self.plain_answers(&conversation);
        Ok(conversation)
    }

    /// Whether a task's CLI is told the answer rules: unless the user turned them off, for all tasks or its workspace.
    pub(super) fn plain_answers(&self, conversation: &Conversation) -> bool {
        let workspace = self.workspace_of(conversation);
        crate::server::Settings::load(&self.home).plain_answers()
            && self.workspaces.list().iter().find(|w| w.id == workspace).is_none_or(|w| w.plain_answers != Some(false))
    }

    /// Every running task given its workspace's MCP servers as they are now (a server saved, changed or deleted): see
    /// `push_mcp`. Each on its own, so a Codex waiting out its turn holds up no one.
    pub fn push_mcp_everywhere(self: &Arc<Self>) {
        for session in self.sessions().into_iter().filter(Session::is_attached) {
            let (me, id) = (self.clone(), session.id().to_string());
            tokio::spawn(async move {
                if let Err(error) = me.push_mcp(&id).await {
                    eprintln!("zerod: couldn't give {id} its MCP servers: {error}")
                }
            });
        }
    }

    /// An MCP server the user approved on an agent's ask (`zero mcp add`): kept, given to the asking task (`asker`)
    /// and every other running task it's for, and what the asker is told of it.
    pub async fn apply_mcp(self: &Arc<Self>, server: crate::mcp_servers::McpServer, asker: Option<&str>) -> Result<String, String> {
        let saved = self.mcp_servers.save(server)?;
        self.mcp_changed(&saved.id);
        let kept = format!("Zero keeps the MCP server {} ({}).", saved.id, saved.describe());
        let waits = self.mcp_waits(&saved).await;
        let told = match (asker, self.session(asker.unwrap_or_default())) {
            (Some(_), Ok(session)) if waits => {
                session.change(Change::McpSignIn { server: saved.id.clone(), connector: false });
                "It needs signing in: Zero asks the user to, and it's in this task's tools once they have.".into()
            }
            (Some(id), _) => self.given(id, &saved.id).await,
            (None, _) => String::new(),
        };
        self.push_mcp_everywhere();
        Ok(format!("{kept} {told}").trim_end().to_string())
    }

    /// A server a Claude task says needs signing in that is its CLI's own: kept as Zero's when Zero can sign in to it
    /// itself (`mcp_servers::adoptable`, and `mcp_zero_signs_in`), so one sign-in serves every task and account. Zero's
    /// copy takes the place of the CLI's in every task once signed in. One Zero keeps at that URL for other workspaces
    /// is widened to this task's.
    pub async fn adopt_mcp(self: &Arc<Self>, id: &str, server: &str) {
        let (Ok(session), Some(tokens)) = (self.session(id), self.integrations.get()) else { return };
        let conversation = session.summary();
        let workspace = self.workspace_of(&conversation);
        let kept = self.mcp_servers.list().into_iter().find(|s| s.id == server);
        let covered = kept.as_ref().is_some_and(|s| !s.enabled || s.workspaces.is_empty() || s.workspaces.contains(&workspace));
        if conversation.provider != Provider::Claude
            || !session.is_attached()
            || covered
            || (kept.is_none() && self.mcp_auth.under_way(server))
        {
            return;
        }
        let listed = tokio::time::timeout(std::time::Duration::from_secs(10), claude_status(&session)).await.unwrap_or_default();
        let Some(adopted) = listed.iter().find(|s| s["name"] == server).and_then(|s| crate::mcp_servers::adoptable(s, &workspace)) else {
            return;
        };
        let url = adopted.url.clone().unwrap_or_default();
        if let Some(mut kept) = kept {
            // ponytail: one of this name at another URL stays the CLI's own here; a server per URL if that's ever seen.
            if kept.url.as_deref() == Some(&url) {
                kept.workspaces = if adopted.workspaces.is_empty() { vec![] } else { [kept.workspaces, adopted.workspaces].concat() };
                if self.mcp_servers.save(kept).is_ok() {
                    self.push_mcp_everywhere()
                }
            }
            return;
        }
        if self.mcp_auth.declined(&url) {
            return;
        }
        if !tokens.mcp_zero_signs_in(&url).await {
            return self.mcp_auth.decline(&url);
        }
        let Ok(saved) = self.mcp_servers.save(adopted) else { return };
        tokens.mcp_waiting(&saved.id, &url);
        self.mcp_changed(&saved.id);
    }

    /// Zero's servers as Settings lists them: one at a URL that Zero signs in to (no Authorization of its own) with
    /// whether Zero holds its sign-in (`signedIn`), knows it wants one (`waiting`: Zero's record, or the user was
    /// asked) and the user said Not now (`notNow`). Never a token.
    pub fn mcp_listed(&self) -> Vec<serde_json::Value> {
        let tokens = self.integrations.get();
        let listed = self.mcp_servers.list().into_iter().map(|server| {
            let mut listed = serde_json::json!(server);
            let own = server.headers.iter().any(|h| h.name.eq_ignore_ascii_case("authorization"));
            if let Some(url) = server.url.as_deref().filter(|_| !own) {
                let access = tokens.and_then(|t| t.mcp_access(&server.id, url));
                let signed_in = matches!(access, Some(Some(_)));
                let asked = self.mcp_auth.asked(&server.id).filter(|_| !signed_in);
                listed["signedIn"] = signed_in.into();
                listed["waiting"] = (!signed_in && (access.is_some() || asked.is_some())).into();
                listed["notNow"] = asked.unwrap_or(false).into();
            }
            listed
        });
        listed.collect()
    }

    /// Whether Zero has a token that works now for a server it keeps, for its URL: a linked machine's copy that ran out
    /// (its holder away, or its sign-in lost there) isn't one.
    pub fn mcp_signed_in(&self, id: &str) -> bool {
        let (Some(tokens), Some(url)) =
            (self.integrations.get(), self.mcp_servers.list().into_iter().find(|s| s.id == id).and_then(|s| s.url))
        else {
            return false;
        };
        tokens.mcp_live(id, &url)
    }

    /// A server Zero signs in to (at a URL, no Authorization of its own) with no token here that works: held, its tasks
    /// not given it until one comes (a linked machine's copy, or a sign-in from Settings). Whether it's held.
    pub fn hold_mcp(&self, id: &str) -> bool {
        let Some(tokens) = self.integrations.get() else { return false };
        let Some(server) = self.mcp_servers.list().into_iter().find(|s| s.id == id) else { return false };
        let Some(url) = server.url.filter(|_| !server.headers.iter().any(|h| h.name.eq_ignore_ascii_case("authorization"))) else {
            return false;
        };
        if tokens.mcp_live(id, &url) {
            return false;
        }
        if tokens.mcp_access(id, &url).is_none() {
            tokens.mcp_waiting(id, &url)
        }
        true
    }

    /// A server's config changed: no stale "needs signing in" (Claude's cache in every home, this zerod's ended
    /// sign-ins) hides the new one.
    pub fn mcp_changed(&self, id: &str) {
        crate::mcp_servers::clear_needs_auth(&self.home().join("claude-homes"), id);
        self.mcp_auth.forget(id);
    }

    /// Whether a server waits for the user to sign in to it with Zero (asked of it once per URL): until then tasks
    /// aren't given it.
    pub async fn mcp_waits(&self, server: &crate::mcp_servers::McpServer) -> bool {
        let (Some(url), Some(tokens)) = (&server.url, self.integrations.get()) else { return false };
        if server.headers.iter().any(|h| h.name.eq_ignore_ascii_case("authorization")) {
            return false;
        }
        match tokens.mcp_access(&server.id, url) {
            Some(access) => access.is_none(),
            None if tokens.mcp_needs_sign_in(url).await => {
                tokens.mcp_waiting(&server.id, url);
                true
            }
            None => false,
        }
    }

    /// Whether a running task has a local server that changed since it was given (a new build, or the user's Reload):
    /// read from the files alone, so it's cheap before every message.
    pub fn mcp_stale(&self, session: &Session) -> bool {
        session.mcp().iter().any(|server| {
            let given = server.env.iter().find(|(name, _)| name == crate::mcp_servers::STAMP).map(|(_, stamp)| stamp.clone());
            given.is_some() && given != self.mcp_servers.stamp(server)
        })
    }

    /// What a task is told of a server it was just given: its tools, or why it has none yet.
    async fn given(&self, id: &str, server: &str) -> String {
        let Ok(session) = self.session(id) else { return String::new() };
        let conversation = session.summary();
        if let Err(error) = self.push_mcp(id).await {
            return format!("It didn't reach this task: {error}.");
        }
        if !self.mcp_for(&conversation).is_ok_and(|s| s.iter().any(|s| s.id == server)) {
            return "It isn't for this task's workspace, so this task doesn't have it.".into();
        }
        match conversation.provider {
            Provider::Codex => "Codex takes MCP servers only as it starts: Zero starts this task again with it at its next turn, \
                                so its tools are yours from the message that brings you this."
                .into(),
            Provider::Opencode => format!("It's in this task's tools now, as {server}_<tool>."),
            Provider::Claude if !session.is_attached() => "This task has it when it next starts.".into(),
            Provider::Claude => {
                let listed = claude_status(&session).await.into_iter().find(|s| s["name"] == server);
                let Some(listed) = listed else { return "It's in this task's MCP servers now.".into() };
                match listed["status"].as_str().unwrap_or_default() {
                    "connected" => {
                        let tools: Vec<String> = listed["tools"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|t| t["name"].as_str())
                            .map(|t| format!("mcp__{server}__{t}"))
                            .collect();
                        if tools.is_empty() {
                            "It's connected, and lists no tools.".into()
                        } else {
                            format!("Its tools are yours now: {}.", tools.join(", "))
                        }
                    }
                    "needs-auth" => "It needs signing in: Zero asks the user to, and it connects once they have.".into(),
                    other => {
                        format!("It didn't connect ({other}){}.", listed["error"].as_str().map(|e| format!(": {e}")).unwrap_or_default())
                    }
                }
            }
        }
    }

    /// A running task's CLI given its workspace's MCP servers as they are now, if they changed: Claude Code and
    /// OpenCode take the whole list mid-session (a server given as before keeps running); Codex can't, so its process
    /// stops once its turn is over, and its next message starts it again with them. True if they changed.
    pub async fn push_mcp(&self, id: &str) -> Result<bool, String> {
        let session = self.session(id)?;
        let conversation = session.summary();
        if !session.is_attached() {
            return Ok(false);
        }
        let servers = self.mcp_for(&conversation)?;
        if servers == session.mcp() {
            return Ok(false);
        }
        match conversation.provider {
            Provider::Claude => {
                claude::set_mcp(&session, &servers).await?;
                // A server given mid-session that needs signing in says so only here, never on its own.
                for listed in claude_status(&session).await {
                    if listed["status"] == "needs-auth"
                        && let Some(name) = listed["name"].as_str().filter(|n| servers.iter().any(|s| s.id == *n))
                    {
                        session.change(Change::McpSignIn { server: name.into(), connector: false });
                    }
                }
            }
            Provider::Opencode => {
                let thread = conversation.thread.clone().ok_or("OpenCode has no session yet")?;
                let params = json!({"sessionId": thread, "cwd": conversation.cwd, "mcpServers": crate::acp::mcp_servers(&servers)});
                session.request(|id| json!({"jsonrpc": "2.0", "id": id, "method": "session/resume", "params": params})).await?;
            }
            Provider::Codex => {
                let mut events = self.subscribe();
                while self.summary(id).is_some_and(|c| c.turn.is_some()) {
                    if let Err(broadcast::error::RecvError::Closed) = events.recv().await {
                        return Ok(false);
                    }
                }
                // Its turn may have ended in a stop, or a newer push already taken it offline with the same list.
                if !session.is_attached() || self.mcp_for(&self.summary(id).unwrap_or(conversation))? == session.mcp() {
                    return Ok(false);
                }
                // ponytail: a message that starts a turn between this check and the stop is cut short; a lock on the
                // session's sends would close it if that's ever seen.
                self.take_offline(&session).await;
                return Ok(true);
            }
        }
        session.set_mcp(servers);
        Ok(true)
    }

    /// What a session's CLI starts with: its sign-in (signins.rs) and its workspace's MCP servers, their values read
    /// (the Keychain's now). The sign-in goes in its process's environment, as its CLI reads one; the servers' values
    /// never do (every command the agent runs gets that environment): each CLI has them over stdin. A sign-in gone
    /// from the Keychain stops the start, said.
    pub(super) fn mcp_for(&self, conversation: &Conversation) -> Result<Vec<crate::mcp_servers::Resolved>, String> {
        let workspace = self.workspace_of(conversation);
        let mut servers: Vec<_> =
            self.mcp_servers.for_workspace(&workspace).iter().map(|s| s.resolve(&crate::mcp_servers::keychain)).collect();
        for server in &mut servers {
            if let Some(stamp) = self.mcp_servers.stamp(server) {
                server.env.push((crate::mcp_servers::STAMP.into(), stamp))
            }
        }
        // Zero's own tools (scratchpads, the browser: `zerod mcp`), for the CLIs that don't have them from Zero's plugin
        // as Claude Code does. Told which task it serves; Codex gives a server only the variables it's given.
        if conversation.provider != Provider::Claude
            && let Ok(zerod) = std::env::current_exe()
        {
            servers.insert(
                0,
                crate::mcp_servers::Resolved {
                    id: "zero".into(),
                    name: "Zero".into(),
                    command: Some(zerod.to_string_lossy().into()),
                    args: vec!["mcp".into()],
                    url: None,
                    env: vec![("ZERO_SESSION".into(), conversation.id.clone())],
                    headers: vec![],
                },
            );
        }
        // Zero's sign-ins: a server's token as its header, for the URL it was made for; one waiting for the user left
        // out until it's made.
        if let Some(tokens) = self.integrations.get() {
            servers.retain_mut(|server| {
                let Some(url) = server.url.clone().filter(|_| !server.headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("authorization")))
                else {
                    return true;
                };
                match tokens.mcp_access(&server.id, &url) {
                    Some(Some(token)) => server.headers.push(("Authorization".into(), format!("Bearer {token}"))),
                    Some(None) => return false,
                    None => {}
                }
                true
            });
        }
        let provider = conversation.provider;
        let kept = conversation.signin.as_deref().and_then(|id| self.signins.get(id));
        // An account of another CLI (the task switched CLIs) is none of this one's.
        let other_cli = kept.as_ref().is_some_and(|s| s.cli != provider);
        let mut signin = kept.filter(|s| s.cli == provider);
        // One a new task would start as, kept: for a task switched from another CLI, and the standalone's Claude task
        // with none (moved before a move gave one), as every account is on every machine. Without one Claude Code
        // starts signed out ("Not logged in").
        if signin.is_none() && (other_cli || (provider == Provider::Claude && crate::own::STANDALONE)) {
            signin = self.signins.start_as(provider, now(), conversation.model.as_deref()).or_else(|| self.signins.default_for(provider));
            let chosen = signin.as_ref().map(|s| s.id.clone());
            if chosen != conversation.signin
                && let Ok(session) = self.session(&conversation.id)
            {
                session.change(Change::SignedIn { signin: chosen });
            }
        }
        // The standalone's OpenCode tasks: only on a key Zero keeps, the task's own or OpenCode's default (a migrated
        // task has none of its own), never started without one: OpenCode would offer no model, at every try.
        if conversation.provider == Provider::Opencode && crate::seatbelt::armed() {
            signin = signin.or_else(|| self.signins.default_for(Provider::Opencode));
            crate::seatbelt::opencode_key_check(signin.as_ref())?;
        }
        // The standalone's Claude tasks: one that would reach the Keychain is refused once that's switched on (seatbelt.rs).
        if conversation.provider == Provider::Claude && crate::seatbelt::on() && cfg!(target_os = "macos") {
            crate::seatbelt::keychain_check(signin.as_ref(), crate::seatbelt::KEYCHAIN_REFUSED)?;
        }
        // A task from before this machine said it has no sandbox, resumed: not below Full access either.
        self.unheld(conversation.permissions)?;
        // A task whose profile can't be written doesn't start: never with no limits in its place (Full access has none).
        if crate::seatbelt::on() {
            crate::seatbelt::limits(conversation.permissions)?;
            self.unplant(conversation);
        }
        // Under the profile a Codex task runs on an account of Zero's: the user's own Codex sign-in is refused to tasks.
        // Full access runs Codex as the user does.
        // A task with no account of Zero's (from before there was one, or its own removed) starts as one a new task
        // would (signins.rs start_as); with none, the user is told which is the matter, never to add one they have.
        if conversation.provider == Provider::Codex
            && crate::seatbelt::armed()
            && conversation.permissions != crate::model::Permissions::Full
            && signin.is_none()
        {
            let model = conversation.model.as_deref();
            signin = self.signins.start_as(Provider::Codex, now(), model);
            if signin.is_none() {
                return Err(self.signins.none_to_start(Provider::Codex, now(), model, super::heard::clock));
            }
        }
        let mut env = match &signin {
            Some(signin) => self.signins.task_environment(signin, &servers.iter().map(|s| s.id.as_str()).collect::<Vec<_>>())?,
            None => vec![],
        };
        // Claude Code's own servers from the other machines (shared.rs), in a folder made since the link came up too.
        if let Some((_, folder)) = env.iter().find(|(name, _)| name == "CLAUDE_CONFIG_DIR") {
            crate::shared::give_claude_servers_into(&self.shared, std::path::Path::new(folder));
        }
        // A Codex account has a home per mode, its own folder that home (Auto) or the account's (Unrestricted). A thread
        // taken in from the user's own Codex (or a task from before) gets the user's record there, if it has none.
        if conversation.provider == Provider::Codex
            && let Some(signin) = signin.as_ref()
        {
            let (home, own) = self.signins.codex_home(signin, conversation.permissions)?;
            env.retain(|(name, _)| name != "CODEX_HOME");
            env.push(("CODEX_HOME".into(), home.to_string_lossy().into()));
            env.push(("ZERO_AGENT_HOME".into(), own.to_string_lossy().into()));
            if let Some(thread) = conversation.thread.as_deref() {
                self.signins.carry_thread(None, &home, thread)?;
            }
        }
        // The standalone's OpenCode tasks: OpenCode's folders of Zero's own, never the user's (seatbelt.rs).
        // And the standalone's plugin that checks their shell commands, in every mode (own::opencode_config).
        if conversation.provider == Provider::Opencode {
            env.extend(crate::seatbelt::opencode_environment(conversation.permissions));
            let theirs = env.iter().rfind(|(name, _)| name == "OPENCODE_CONFIG_CONTENT").map(|(_, v)| v.clone());
            let theirs = theirs.or_else(|| std::env::var("OPENCODE_CONFIG_CONTENT").ok());
            if let Some(config) = crate::own::opencode_config(crate::own::tools(), theirs.as_deref()) {
                env.retain(|(name, _)| name != "OPENCODE_CONFIG_CONTENT");
                env.push(config);
            }
        }
        if conversation.permissions == crate::model::Permissions::Auto && crate::seatbelt::armed() {
            env.push(("GIT_CONFIG_PARAMETERS".into(), crate::seatbelt::AUTO_GIT.into()));
        }
        // Kept even empty: a task with none hasn't started since zerod did (seatbelt::own_of).
        crate::process::SESSION_ENV.lock().unwrap().insert(conversation.id.clone(), env);
        Ok(servers)
    }
}

/// A task in `first_turns` until dropped: once its first turn has begun, or it didn't start at all.
pub(super) struct FirstTurn {
    daemon: Weak<Daemon>,
    id: String,
}

impl FirstTurn {
    /// Whether the user stopped the task before its first turn began.
    fn stopped(&self) -> bool {
        self.daemon.upgrade().is_some_and(|daemon| daemon.first_turns.lock().unwrap().get(&self.id).copied().unwrap_or(false))
    }
}

impl Drop for FirstTurn {
    fn drop(&mut self) {
        if let Some(daemon) = self.daemon.upgrade() {
            daemon.first_turns.lock().unwrap().remove(&self.id);
        }
    }
}

impl Daemon {
    /// `id` among the tasks whose first turn hasn't begun; refused once a restart is under way.
    fn first_turn(&self, id: &str) -> Result<FirstTurn, String> {
        let mut first_turns = self.first_turns.lock().unwrap();
        if self.restarting.load(Ordering::SeqCst) {
            return Err("Zero is restarting as a new build: start it again in a moment".into());
        }
        first_turns.insert(id.into(), false);
        Ok(FirstTurn { daemon: self.me.clone(), id: id.into() })
    }

    /// No task starts from now on (`first_turn`).
    pub(super) fn begin_restart(&self) {
        let _first_turns = self.first_turns.lock().unwrap();
        self.restarting.store(true, Ordering::SeqCst);
    }

    /// Waits, up to `most`, until none of `ids` (every task, None) has a first turn still to begin. No lock is held
    /// while it waits. ponytail: a folder kept slower than `most` still begins its turn after; the log names it.
    pub(super) async fn first_turns_begun(&self, ids: Option<&[String]>, most: Duration) {
        let waiting = || -> Vec<String> {
            let first_turns = self.first_turns.lock().unwrap();
            first_turns.keys().filter(|id| ids.is_none_or(|ids| ids.contains(id))).cloned().collect()
        };
        let deadline = tokio::time::Instant::now() + most;
        while !waiting().is_empty() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await
        }
        for id in waiting() {
            eprintln!("zerod: {id}'s first turn hadn't begun within {}s: it begins after the pause", most.as_secs())
        }
    }
}

/// A new task's first turn, once its folder is kept as it was before it (what rewinding to the first message brings
/// back); a turn that couldn't start is reported on the task.
fn start_first_turn(session: Session, transport: Transport, prompt: &str, options: &Options, first_turn: FirstTurn) {
    let (prompt, model, effort, images) = (prompt.to_string(), options.model.clone(), options.effort.clone(), options.images.clone());
    let (cwd, name) = (session.summary().cwd, format!("{}/{}", session.id(), now_ms()));
    tokio::spawn(async move {
        let kept = tokio::task::spawn_blocking(move || crate::snapshots::take(Path::new(&cwd), &name)).await.ok().flatten();
        let started = session
            .start(
                transport,
                Message { text: &prompt, images: &images, ..Default::default() },
                ModelChoice { model: model.as_deref(), effort: effort.as_deref() },
            )
            .await;
        // Begun (or failed to): a pause or restart waiting on it now finds it working, and takes it the usual way. One
        // the user stopped before now is stopped now, as a stop just after its start is: begun first, so its
        // conversation exists to resume (one never begun can't be). Read after the attach: a later stop finds it attached.
        let stopped = first_turn.stopped();
        drop(first_turn);
        if stopped {
            session.stop()
        }
        match started {
            Ok(()) => {
                if let Some(commit) = kept {
                    attach_snapshot(&session, commit)
                }
            }
            // Not over its CLI's own words for why it ended (Session::ended), which say more than that it isn't running.
            Err(error) if session.summary().failure.is_none() => session.report(&error),
            Err(_) => {}
        }
    });
}

/// A wait as people say it: "3 h 20 min", "12 min", "under a minute".
fn span(seconds: i64) -> String {
    let total = (seconds.max(0) + 59) / 60;
    let (hours, minutes) = (total / 60, total % 60);
    match (hours, minutes) {
        (0, 0) => "under a minute".into(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

impl Daemon {
    /// The task's work into `folder` (a project), out of the new folder zerod made it: between turns only, its files
    /// moved there (none over one already there), its Claude Code thread copied for the folder, the emptied folder
    /// removed, and its agent told. Its agent starts in `folder` from its next message.
    pub async fn move_to(&self, id: &str, folder: &str) -> Result<(), String> {
        let session = self.session(id)?;
        let conversation = session.snapshot();
        let (old, new) = (Path::new(&conversation.cwd), Path::new(folder));
        if old.parent() != Some(&self.user_home().join("Zero")) {
            return Err("Only a task in a folder of its own in ~/Zero moves to a project".into());
        }
        if !new.is_absolute() || !new.is_dir() || new == old {
            return Err(format!("{folder} isn't a folder to move it to"));
        }
        if matches!(conversation.status, Status::Working | Status::Waiting | Status::Starting) {
            return Err("It's in a turn: move it once the turn ends".into());
        }
        let entries: Vec<std::ffi::OsString> = std::fs::read_dir(old)
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok().map(|e| e.file_name()))
            .filter(|name| name != ".git")
            .collect();
        if let Some(taken) = entries.iter().find(|name| new.join(name).symlink_metadata().is_ok()) {
            return Err(format!("{} is in {folder} already: nothing moved", taken.to_string_lossy()));
        }
        self.take_offline(&session).await;
        for name in &entries {
            std::fs::rename(old.join(name), new.join(name)).map_err(|e| format!("{} didn't move: {e}", name.to_string_lossy()))?;
        }
        // Before the old folder goes: its Claude Code folder is named from its real path.
        self.carry_claude(&conversation, folder)?;
        // All that's left is the empty repo zerod made, and the rewind points kept in it.
        let _ = std::fs::remove_dir_all(old);
        session.change(Change::Moved { cwd: folder.into(), git: Some(crate::run_rules::start_repo(folder)) });
        let moved =
            if entries.is_empty() { String::new() } else { format!(", with the {} files from {}", entries.len(), conversation.cwd) };
        self.notify(id, &format!("Your folder is now {folder}{moved}. Work there from now on."))
    }

    /// Claude Code's session of the task and its memory of the project, copied to `folder`'s place: it keeps them by
    /// the folder's real path, in `~/.claude/projects` (an account's folder links its `projects` there, signins.rs).
    /// A memory file there already stays as it is; memory that doesn't copy is left behind, never a failure.
    pub(super) fn carry_claude(&self, conversation: &Conversation, folder: &str) -> Result<(), String> {
        if conversation.provider != Provider::Claude {
            return Ok(());
        }
        let home = self.user_home();
        let (from, to) = (crate::handoff::claude_folder(&home, &conversation.cwd), crate::handoff::claude_folder(&home, folder));
        if let Some(file) = conversation.thread.as_ref().map(|t| format!("{t}.jsonl")).filter(|file| from.join(file).exists()) {
            std::fs::create_dir_all(&to).and_then(|_| std::fs::copy(from.join(&file), to.join(file))).map_err(|e| e.to_string())?;
        }
        let _ = crate::moving::take_memory(&to.join("memory"), &crate::moving::memory_of(&home, conversation));
        Ok(())
    }
}

/// A task's own new folder in `base`: named from the first line's first five words (lower case, hyphens between),
/// "task" when they give nothing to name it by, "-2" and on when taken; a git repo, so rewind works.
fn new_folder(base: &Path, prompt: &str) -> std::io::Result<std::path::PathBuf> {
    std::fs::create_dir_all(base)?;
    let line = prompt.lines().next().unwrap_or("").to_lowercase();
    let words: Vec<&str> = line.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).take(5).collect();
    let name: String = words.join("-").chars().take(40).collect();
    let name = if name.is_empty() { "task".to_string() } else { name.trim_end_matches('-').to_string() };
    for n in 1.. {
        let folder = base.join(if n == 1 { name.clone() } else { format!("{name}-{n}") });
        // Not create_dir_all: an existing folder must fail here, so two tasks never share one.
        match std::fs::create_dir(&folder) {
            Ok(()) => {
                let _ = crate::git::on_task_tree(&folder, &["init", "-q"])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                return Ok(folder);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Claude Code's MCP servers as it has them now (`mcp_status`): settled, as `mcp_set_servers` waits for them.
async fn claude_status(session: &Session) -> Vec<Value> {
    let status = session.request(|id| json!({"type": "control_request", "request_id": id, "request": {"subtype": "mcp_status"}})).await;
    status.ok().and_then(|s| s["mcpServers"].as_array().cloned()).unwrap_or_default()
}
