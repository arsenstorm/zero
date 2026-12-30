//! The inbox: every ask from every agent, with its state machine:
//! waiting → pending (the take-back window) → answered | declined, or → running → answered for a run;
//! waiting → expired on timeout or when withdrawn. Every change is appended to the log the Swift app kept
//! (~/.zero/asks.jsonl), and the latest line per id wins when it is read back. Agents that asked with --async get
//! their answer typed into their session through the runtime that hosts them (`Runtime`).

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::ask::{AgentIdentity, Ask, AskKind, AskState, Delivery, Time};

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Somewhere agents run that the inbox can reach: Zero's own terminals, zerod's sessions. Only what an
/// inbox needs: type into the agent's session, read what it replied, tell whether it still runs, stop it.
pub trait Runtime: Send + Sync {
    fn name(&self) -> &str;
    fn can_reach(&self, agent: &AgentIdentity) -> bool;
    fn send<'a>(&'a self, text: &'a str, agent: &'a AgentIdentity) -> Fut<'a, Result<(), String>>;
    /// The identity to deliver to now: the agent's session running, started again if it isn't.
    fn connect<'a>(&'a self, agent: &'a AgentIdentity) -> Fut<'a, Result<AgentIdentity, String>> {
        Box::pin(async move { Ok(agent.clone()) })
    }
    /// What the agent said back to `text`, once its turn is over.
    fn reply<'a>(&'a self, _: &'a AgentIdentity, _: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async { None })
    }
    /// What the runtime calls the agent now (its session's title).
    fn display_name<'a>(&'a self, _: &'a AgentIdentity) -> Fut<'a, Option<String>> {
        Box::pin(async { None })
    }
    /// The session whose first prompt was `prompt`, for an agent from before sessions were recorded.
    fn find_session<'a>(&'a self, _: &'a AgentIdentity, _: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async { None })
    }
    /// Changes a running agent's model and effort, where its runtime has a way.
    fn switch_model<'a>(&'a self, agent: &'a AgentIdentity, _: Option<&'a str>, _: Option<&'a str>) -> Fut<'a, Result<(), String>> {
        Box::pin(async move { Err(format!("{} can't change {}'s model", self.name(), agent.name)) })
    }
    /// Of `agents`, the names whose session isn't running.
    fn offline<'a>(&'a self, _: &'a [AgentIdentity]) -> Fut<'a, HashSet<String>> {
        Box::pin(async { HashSet::new() })
    }
    /// Of `agents`, the names whose process is gone from the runtime altogether.
    fn gone<'a>(&'a self, _: &'a [AgentIdentity]) -> Fut<'a, HashSet<String>> {
        Box::pin(async { HashSet::new() })
    }
    fn stop<'a>(&'a self, _: &'a AgentIdentity) -> Fut<'a, ()> {
        Box::pin(async {})
    }
}

#[derive(Clone, Debug)]
pub enum InboxEvent {
    /// An ask was made or changed: its whole state now.
    Ask(Box<Ask>),
    /// More of a run's output.
    Output { id: String, chunk: String },
    /// Dismissed from the inbox, or out of its window.
    Removed(String),
    /// Many out of its window at once (`TRIMMED_AT_ONCE` or more): the asks again, rather than one event each, each a
    /// redraw in every app.
    Trimmed,
    /// Which agents' sessions aren't running, and which Zero can type into, when either changes.
    Agents { offline: Vec<String>, reachable: Vec<String> },
}

/// How many asks leaving the window at once are sent as the asks again instead (`InboxEvent::Trimmed`).
pub const TRIMMED_AT_ONCE: usize = 10;

/// What's kept of a run's output: the end, since that's where results and errors are.
const OUTPUT_KEPT: usize = 256 * 1024;

/// How a run's output kept only in part begins: then the count of every byte it printed.
const KEPT_ONLY_THE_END: &str = "(Zero kept only the end of the output, ";

fn kept_only_the_end(printed: usize) -> String {
    format!("{KEPT_ONLY_THE_END}{printed} bytes in all)\n")
}

struct State {
    asks: Vec<Ask>,
    timers: HashMap<String, JoinHandle<()>>,
    offline: HashSet<String>,
    /// What Zero typed into each agent lately, so a prompt it caused isn't taken for the user typing.
    sent: HashMap<String, Vec<(String, Time)>>,
    /// The last `Agents` event, to send the next only when it differs.
    agents: (Vec<String>, Vec<String>),
    ticks: u64,
    take_back: Duration,
    /// How long a run may go without output before it's stopped, and how long each signal that stops it waits.
    run_limit: Duration,
    run_grace: Duration,
    default_ttl: i64,
    /// The user's words to a task while one of its asks was open, by that ask: what the agent answers them is the ask's.
    said_on: Vec<(String, String)>,
    /// Every byte each run has printed, by its ask: its output keeps only the end (append_output).
    printed: HashMap<String, usize>,
    /// `zero done`'s and `zero blocked`'s tokens, by "<status> <agent>": the second word that confirms one, good once, for DONE_WINDOW.
    done_tokens: HashMap<String, (String, std::time::Instant)>,
    /// The asks the user answered while this inbox was open: not ones read back from the log.
    answered_here: HashSet<String>,
    /// Each running run's askpass token (Runs::start), to its ask: good until the run ends.
    askpass_tokens: HashMap<String, String>,
    /// A run's helper waiting on the user's password, by its ask: where its card's answer goes, None for Cancel. The
    /// password is never held anywhere else, and only until the helper has it.
    passwords: HashMap<String, tokio::sync::oneshot::Sender<Option<zeroize::Zeroizing<String>>>>,
}

/// The most an ask's text under it may be, in characters (the CLI says the same).
const DETAIL: usize = 280;
/// A line: what an option leads to, or why the first is recommended.
const LINE: usize = 140;
/// The context an ask folds under Details.
const CONTEXT: usize = 1500;
/// An ask's pictures, side by side on its card.
const PICTURES: usize = 4;
/// A picture's caption.
const CAPTION: usize = 40;

/// How long `zero done`'s token is good for.
const DONE_WINDOW: Duration = Duration::from_secs(5 * 60);

pub struct Inbox {
    state: Mutex<State>,
    events: broadcast::Sender<InboxEvent>,
    log: Option<PathBuf>,
    runtimes: Vec<Arc<dyn Runtime>>,
    /// Where the user's commands run, out of zerod's reach (runs.rs).
    runs: Arc<crate::runs::Runs>,
    me: Weak<Inbox>,
    /// Which agents are workers (a task under a lead), as the daemon knows it: their done is their lead's to judge.
    workers: std::sync::OnceLock<WorkerTest>,
    /// A zerod task's conversation, for what its asks are about (about.rs).
    conversations: std::sync::OnceLock<Conversations>,
    /// What an approved MCP server ask does (server.rs): given once.
    mcp: std::sync::OnceLock<McpApply>,
    /// What an approved move does (moving.rs).
    mover: std::sync::OnceLock<McpApply>,
    /// What an approved loop change does (server/notes.rs).
    looper: std::sync::OnceLock<McpApply>,
    /// Where an ask's outcome goes when its task is on another machine (federation.rs): given once.
    elsewhere: std::sync::OnceLock<Elsewhere>,
    /// Withdraws an ask made on another machine (federation.rs): given once.
    withdraws: std::sync::OnceLock<WithdrawsElsewhere>,
    /// Gives a worker's words to its live lead (server.rs): given once.
    to_lead: std::sync::OnceLock<ToLead>,
    /// Decides a run before any card: the user's rules, then Zero's reviewer (server.rs): given once.
    reviews: std::sync::OnceLock<RunReview>,
}

/// How a run was decided before it was made (Inbox::review).
#[derive(Clone, Debug, PartialEq)]
pub enum Review {
    /// Not reviewed: a card, as before.
    None,
    /// Run without a card: by the user's rule or Zero's reviewer, in the line its record and its task show.
    /// `folder`: for one the reviewer judged, the folder it judged, links followed, and the task's own folder it must
    /// still be in as the run starts.
    /// `git`: for one the reviewer judged, the repository the task started in, which git is pinned to.
    Ran { by: String, line: String, folder: Option<(String, String)>, git: Option<crate::model::GitStart> },
    /// A card, and why it wasn't run without one, for the card to show.
    Card(String),
}

/// The user's rules and Zero's reviewer, deciding a run before it's made: given once (server::review_runs).
pub type RunReview = Arc<dyn Fn(Ask) -> Fut<'static, Review> + Send + Sync>;

/// Gives `text` to the live lead of the worker `agent` is, as a message from it: what the worker is told of it, or None
/// when it has no live lead.
pub type ToLead = Box<dyn Fn(&AgentIdentity, &str) -> Option<String> + Send + Sync>;

/// Keeps and gives out the MCP server of an ask the user approved (`zero mcp add`): what its task is told of it.
pub type McpApply = Arc<dyn Fn(Ask) -> Fut<'static, Result<String, String>> + Send + Sync>;

/// Gives the outcome of an ask made here for a task on a linked machine (`Ask::origin`) to that task, over the link.
pub type Elsewhere = Arc<dyn Fn(Ask) -> Fut<'static, Result<(), String>> + Send + Sync>;

/// Withdraws an ask a task here made on a linked machine (`zero run --on`), by its suffixed id, for that task (none:
/// the user's own process), with the reason given.
pub type WithdrawsElsewhere = Arc<dyn Fn(String, Option<String>, Option<String>) -> Fut<'static, Result<(), String>> + Send + Sync>;

/// Whether an agent is a worker, given once by whoever holds the daemon (server.rs).
pub type WorkerTest = Box<dyn Fn(&AgentIdentity) -> bool + Send + Sync>;
/// A task's conversation by its session's id: its current turn's items, or with `all` every item. Given once (server.rs).
pub type Conversations = Box<dyn Fn(&str, bool) -> Option<Vec<crate::model::Item>> + Send + Sync>;

impl Inbox {
    pub fn open(log: Option<PathBuf>, runtimes: Vec<Arc<dyn Runtime>>) -> Arc<Inbox> {
        let (events, _) = broadcast::channel(4096);
        let inbox = Arc::new_cyclic(|me| Inbox {
            state: Mutex::new(State {
                asks: vec![],
                timers: HashMap::new(),
                offline: HashSet::new(),
                sent: HashMap::new(),
                agents: Default::default(),
                ticks: 0,
                take_back: Duration::from_secs(2),
                run_limit: RUN_LIMIT,
                run_grace: RUN_GRACE,
                default_ttl: 3600,
                done_tokens: HashMap::new(),
                said_on: vec![],
                printed: HashMap::new(),
                answered_here: HashSet::new(),
                askpass_tokens: HashMap::new(),
                passwords: HashMap::new(),
            }),
            runs: Arc::new(crate::runs::Runs::new(runs_dir(log.as_deref()))),
            events,
            log,
            runtimes,
            me: me.clone(),
            workers: std::sync::OnceLock::new(),
            conversations: std::sync::OnceLock::new(),
            mcp: std::sync::OnceLock::new(),
            mover: std::sync::OnceLock::new(),
            looper: std::sync::OnceLock::new(),
            elsewhere: std::sync::OnceLock::new(),
            withdraws: std::sync::OnceLock::new(),
            to_lead: std::sync::OnceLock::new(),
            reviews: std::sync::OnceLock::new(),
        });
        inbox.load();
        inbox
    }

    /// An MCP server ask zerod made itself (`zero mcp add`): only such an ask keeps its server once approved, not one a
    /// client made, whose server may not be the one its words describe.
    pub fn create_mcp(&self, ask: Ask) -> Ask {
        let made = self.create(ask, false);
        self.update(&made.id, |a| {
            a.mcp_made = true;
            true
        });
        self.ask(&made.id).unwrap_or(made)
    }

    /// A task's move an agent asked for (`zero move`): an approval whose Yes moves it (`on_move`).
    pub fn create_move(&self, ask: Ask, moving: serde_json::Value) -> Ask {
        let made = self.create(ask, false);
        self.update(&made.id, |a| {
            a.moving = Some(moving.clone());
            true
        });
        self.ask(&made.id).unwrap_or(made)
    }

    /// A loop's save or removal an agent asked for (`zero loop save`, `zero loop remove`): an approval whose Yes does
    /// it (`on_loop`).
    pub fn create_loop(&self, ask: Ask, change: serde_json::Value) -> Ask {
        let made = self.create(ask, false);
        self.update(&made.id, |a| {
            a.loop_change = Some(change.clone());
            true
        });
        self.ask(&made.id).unwrap_or(made)
    }

    /// A run a task on a linked machine asked for here (`zero run --on`): a card, never decided by the rules or the
    /// reviewer, its outcome going back to that task (`origin`, `deliver_elsewhere`).
    /// `terms`: what approving it means, which machine runs it among them.
    pub fn create_elsewhere(&self, ask: Ask, origin: serde_json::Value, terms: String) -> Ask {
        let made = self.create_with(ask, false, false, Review::None);
        let quiet = crate::stuck::span(run_limit(self.lock().run_limit, &made).as_secs());
        let terms = format!("{terms} Zero stops it if it prints nothing for {quiet}.");
        self.update(&made.id, |a| {
            (a.origin, a.terms) = (Some(origin.clone()), Some(terms.clone()));
            true
        });
        self.ask(&made.id).unwrap_or(made)
    }

    /// What an approved move does: given once.
    pub fn on_move(&self, apply: McpApply) {
        let _ = self.mover.set(apply);
    }

    /// What an approved loop change does: given once.
    pub fn on_loop(&self, apply: McpApply) {
        let _ = self.looper.set(apply);
    }

    /// Where an ask's outcome goes when its task is on another machine: given once.
    pub fn deliver_elsewhere(&self, deliver: Elsewhere) {
        let _ = self.elsewhere.set(deliver);
    }

    /// How an ask made on another machine is withdrawn: given once.
    pub fn withdraws_elsewhere(&self, withdraws: WithdrawsElsewhere) {
        let _ = self.withdraws.set(withdraws);
    }

    /// Withdraws ask `id` (suffixed with the linked machine holding it) for `task`, there.
    pub async fn withdraw_elsewhere(&self, id: &str, task: Option<&str>, reason: Option<&str>) -> Result<(), String> {
        let withdraws = self.withdraws.get().cloned().ok_or_else(|| format!("no such ask {id}"))?;
        withdraws(id.to_string(), task.map(String::from), reason.map(String::from)).await
    }

    /// What an approved MCP server ask does: given once.
    pub fn on_mcp(&self, apply: McpApply) {
        let _ = self.mcp.set(apply);
    }

    /// What decides a run before any card: given once.
    pub fn review_runs(&self, review: RunReview) {
        let _ = self.reviews.set(review);
    }

    /// A run decided before it's made (a worker's too): run now, or a card and why. Anything but a run, or with nothing
    /// to decide it, is a card as before. Judged on the ask as given, which is what's made and run.
    pub async fn review(&self, ask: &Ask) -> Review {
        match (ask.kind, self.reviews.get()) {
            (AskKind::Run, _) if ask.card => Review::Card("The task asked for a card".into()),
            (AskKind::Run, Some(review)) => review(ask.clone()).await,
            _ => Review::None,
        }
    }

    /// An ask made as `review` decided: a run decided to run now is made running, with no card.
    pub fn create_reviewed(&self, incoming: Ask, review: Review) -> Ask {
        self.create_with(incoming, false, false, review)
    }

    fn runs(&self) -> Arc<crate::runs::Runs> {
        self.runs.clone()
    }

    /// The program a run's `sudo` asks its password through (`zerod askpass`) and the socket it asks on: given once,
    /// at start. Without it a run has no askpass, and its `sudo` fails as before for want of a terminal.
    pub fn askpass_via(&self, helper: PathBuf, socket: PathBuf) {
        self.runs.askpass_via(helper, socket)
    }

    /// For tests, where nothing can be sudo: what stands in for it as the askpass helper's parent (Runs::sudos_helper).
    pub fn stand_in_for_sudo(&self, program: PathBuf, as_root: bool) {
        self.runs.stand_in_for_sudo(program, as_root)
    }

    /// A run's sudo asking for the user's password through its helper (`zerod askpass`): `token` says which run, and
    /// `peer` (the connection's audit token) must be sudo's helper under that run (Runs::sudos_helper). Its card asks
    /// in zerod's own words until the user gives the password (to the helper alone) or cancels. Asked again (a wrong
    /// password, sudo's next try), the card asks again; while one helper of the run waits, no other asks.
    pub async fn askpass(&self, token: &str, peer: Option<[u32; 8]>) -> Result<zeroize::Zeroizing<String>, String> {
        let id = self.lock().askpass_tokens.get(token).cloned().ok_or("That isn't a running run's askpass token")?;
        self.runs.sudos_helper(&id, peer)?;
        let (given, answer) = tokio::sync::oneshot::channel();
        {
            let mut state = self.lock();
            if !state.asks.iter().any(|a| a.id == id && a.state == AskState::Running) {
                return Err("That run isn't running".into());
            }
            if state.passwords.contains_key(&id) {
                return Err("That run's sudo is already asking".into());
            }
            state.passwords.insert(id.clone(), given);
        }
        let said = Self::askpass_words(self.runs.askpass_hardened());
        self.update(&id, |a| {
            a.askpass = Some(said);
            true
        });
        let answer = answer.await;
        // Its field gone, unless another helper of the run asks now.
        if !self.lock().passwords.contains_key(&id) {
            self.update(&id, |a| a.askpass.take().is_some());
        }
        match answer {
            Ok(Some(password)) => Ok(password),
            Ok(None) => Err("The user cancelled".into()),
            Err(_) => Err("The run ended".into()),
        }
    }

    /// What a run's password field says, in zerod's words: whose password, on which Mac, and what it gives the run. The
    /// run's own command can keep it in every build: it can set SUDO_ASKPASS to a script that becomes the helper by
    /// `exec` with its output sent elsewhere, and the helper is then sudo's in every way zerod checks.
    fn askpass_words(hardened: bool) -> String {
        let user = std::env::var("USER").ok().filter(|u| !u.is_empty()).map_or("your".into(), |u| format!("{u}'s"));
        let mut said = format!(
            "sudo on {} asks for {user} password. With it, this run's command runs as an administrator, and could keep the password.",
            crate::bridge::hostname()
        );
        if !hardened {
            said += " Zero here isn't signed with the hardened runtime, so the run could read the password from it.";
        }
        said
    }

    /// The user's answer on a run's password field: the password, to its waiting helper alone and never kept; none
    /// cancels, and its sudo fails.
    pub fn give_password(&self, id: &str, password: Option<zeroize::Zeroizing<String>>) -> Result<(), String> {
        let waiting = self.lock().passwords.remove(id).ok_or("Nothing asks for a password there now")?;
        let _ = waiting.send(password);
        Ok(())
    }

    /// The take-back window, and how long an ask without its own expiry waits (seconds).
    pub fn configure(&self, take_back: Duration, default_ttl: i64) {
        let mut state = self.lock();
        state.take_back = take_back;
        state.default_ttl = default_ttl;
    }

    /// How long a run may go without output before Zero stops it, and the grace each signal gets (RUN_LIMIT and
    /// RUN_GRACE unless set).
    pub fn limit_runs(&self, limit: Duration, grace: Duration) {
        let mut state = self.lock();
        (state.run_limit, state.run_grace) = (limit, grace);
    }

    /// How to tell a worker, given once.
    pub fn know_workers(&self, test: WorkerTest) {
        let _ = self.workers.set(test);
    }

    /// How to reach a worker's lead, given once.
    pub fn know_leads(&self, to_lead: ToLead) {
        let _ = self.to_lead.set(to_lead);
    }

    /// An ask a worker's agent made (a question, choice, run or approval; not an MCP server, which only the user
    /// approves): no card. Its lead is given it as a message from the worker, and answers with its own powers (`zero
    /// send`, running it, its own ask of the user): nothing a lead does counts as the user's answer. What the worker is
    /// told, or None (no live lead): asked of the user as ever.
    pub fn pass_up(&self, ask: &Ask) -> Option<String> {
        if !matches!(ask.kind, AskKind::Question | AskKind::Choice | AskKind::Run | AskKind::Approve) || ask.mcp.is_some() {
            return None;
        }
        self.to_lead.get()?(&ask.agent, &Self::for_lead(ask))
    }

    /// A worker's ask in words for its lead: what it asks, and how to answer.
    fn for_lead(ask: &Ask) -> String {
        let worker = ask.agent.reference.as_deref().or_else(|| ask.agent.name.strip_prefix("zerod-")).unwrap_or(&ask.agent.name);
        let said = |text: &Option<String>| text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(String::from);
        let mut lines = vec![];
        let reply = format!("zero send {worker} \"…\"");
        match ask.kind {
            AskKind::Run => {
                let place = said(&ask.cwd).map(|cwd| format!(" in {cwd}")).unwrap_or_default();
                lines.push(format!("Your worker can't run this inside its limits{place}:\n{}", said(&ask.command).unwrap_or_default()));
                lines.push(format!("Why: {}", ask.body.trim()));
                lines.push(format!(
                    "Decide as if the command were your own: run it only if the task you gave it needs it and you would run it \
                     unasked, and send it what it needs ({reply}). Anything that reaches outside the task, or that you wouldn't run \
                     yourself: ask the user with your own zero run."
                ));
            }
            _ => {
                let approve = ask.kind == AskKind::Approve;
                // `zero ask --title`: the title a label, the question its body. An approval: the title says what.
                let (question, more) = match ask.body.trim() {
                    "" => (ask.title.trim(), ""),
                    body if approve => (ask.title.trim(), body),
                    body => (body, ""),
                };
                lines.push(format!("Your worker {}: {question}", if approve { "asks you to approve" } else { "asks you" }));
                lines.extend((!more.is_empty()).then(|| more.to_string()));
                lines.extend(said(&ask.detail));
                if ask.kind == AskKind::Choice {
                    lines.push(format!("Options: {}", ask.options.join("; ")));
                }
                lines.extend(said(&ask.command).map(|code| format!("```\n{code}\n```")));
                lines.extend(said(&ask.why).map(|why| format!("Why: {why}")));
                lines.extend(said(&ask.context));
                lines.extend((!ask.images.is_empty()).then(|| format!("It attached {} picture(s), not shown here.", ask.images.len())));
                lines.push(if approve {
                    format!(
                        "This is a go the worker wanted from the user. You can't give the user's: say yes ({reply}) only where the \
                         user already gave it to you; otherwise ask them with your own zero approve."
                    )
                } else {
                    format!("Answer it with {reply}. If only the user can answer, ask them with your own zero ask.")
                });
            }
        }
        format!("(Zero gives a worker's asks to its lead, not the user. Nothing you do counts as the user's answer.)\n{}", lines.join("\n"))
    }

    /// How to read a task's conversation, given once.
    pub fn know_conversations(&self, read: Conversations) {
        let _ = self.conversations.set(read);
    }

    /// An ask an agent makes, checked before it's made: the text under it (a question's --body, a run's --why) two or
    /// three sentences, as every card shows it in full; then what it's about. Err for the agent to fix: nothing asked.
    pub fn admit(&self, ask: &mut Ask) -> Result<(), String> {
        let (under, flag) = match ask.kind {
            AskKind::Question | AskKind::Choice => (ask.detail.as_deref(), "body"),
            AskKind::Approve => (Some(ask.body.as_str()), "body"),
            AskKind::Run => (Some(ask.body.as_str()), "why"),
            _ => (None, ""),
        };
        let count = under.map_or(0, |text| text.chars().count());
        if count > DETAIL {
            return Err(format!(
                "keep --{flag} to two or three plain sentences ({DETAIL} characters; this is {count}): the problem, what you \
                 recommend and why. Put anything longer in a file and give its path"
            ));
        }
        if matches!(ask.kind, AskKind::Question | AskKind::Choice) {
            Self::consequences(ask)?;
        }
        if ask.kind == AskKind::Run {
            // `cd <folder> && <command>` is made as `<command>` in that folder, so the rules, the card and the run all
            // see what runs where (run_rules::cd_into). The shell's `~` is zerod's HOME, which runs are given.
            let home = crate::projects::user_home();
            if let Some((folder, command)) = ask.command.as_deref().and_then(|command| crate::run_rules::cd_into(command, &home)) {
                (ask.cwd, ask.command) = (Some(folder), Some(command));
            }
            Self::shown_whole(ask.command.as_deref().unwrap_or(""), "command", COMMAND, true)?;
            // Its folder is in zerod's own line on the card: a path, never words or lines of its own there.
            Self::shown_whole(ask.cwd.as_deref().unwrap_or(""), "folder", FOLDER, false)?;
        }
        self.pictures(ask)?;
        // What a card draws of a Linear write is zerod's own to say (server/integrations.rs), never an agent's.
        ask.linear = None;
        self.about(ask)
    }

    /// A run's command is one its card shows whole, as it runs: short enough to be all in view, and without characters
    /// that show as nothing or as something else (control characters but newline and tab, zero-width ones, the ones
    /// that turn the direction of text).
    fn shown_whole(text: &str, what: &str, cap: usize, lines: bool) -> Result<(), String> {
        let count = text.chars().count();
        if count > cap {
            let more = if lines { ". Put the rest in a script file and run that" } else { "" };
            return Err(format!(
                "keep a run's {what} to {cap} characters (this is {count}): the user approves what the card shows whole{more}"
            ));
        }
        let hidden = |c: char| {
            (c.is_control() && !(lines && (c == '\n' || c == '\t')))
                || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{00ad}' | '\u{061c}')
                // Drawn as nothing, or as a blank: combining joiner, fillers, the blank Braille cell, variation selectors, tags.
                || matches!(c, '\u{034f}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}'
                    | '\u{fe00}'..='\u{fe0f}' | '\u{e0000}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
        };
        match text.chars().find(|c| hidden(*c)) {
            Some(c) => Err(format!("a run's {what} can't hold the character U+{:04X}: it doesn't show on the card", c as u32)),
            None => Ok(()),
        }
    }

    /// A choice's options as the user picks them, what each leads to beside them (`--option "Label|what it leads to"`),
    /// and its why and context in their bounds: a line each for the first two, a few paragraphs, folded, for the last.
    fn consequences(ask: &mut Ask) -> Result<(), String> {
        if ask.options.iter().any(|o| o.contains('|')) {
            let (labels, consequences) = ask
                .options
                .iter()
                .map(|o| match o.split_once('|') {
                    Some((label, leads)) => (label.trim().to_string(), leads.trim().to_string()),
                    None => (o.clone(), String::new()),
                })
                .unzip();
            (ask.options, ask.consequences) = (labels, consequences);
        }
        let long = |text: &str, cap: usize| text.chars().count() > cap;
        if ask.consequences.iter().any(|c| long(c, LINE)) {
            return Err(format!("keep what each --option leads to to a line ({LINE} characters): put more in --context"));
        }
        if ask.why.as_deref().is_some_and(|w| long(w, LINE)) {
            return Err(format!("keep --why to a line ({LINE} characters): put more in --context"));
        }
        if ask.context.as_deref().is_some_and(|c| long(c, CONTEXT)) {
            return Err(format!("keep --context to {CONTEXT} characters: put anything longer in a file and give its path"));
        }
        Ok(())
    }

    /// An ask's pictures, four at most, each an image file there is: copied where Zero keeps attachments (beside its
    /// log), so the card keeps them when the agent's own file goes. Already there (checked before), kept as they are.
    fn pictures(&self, ask: &mut Ask) -> Result<(), String> {
        if ask.images.len() > PICTURES {
            return Err(format!("{PICTURES} --image at most: the card shows them side by side"));
        }
        let kept = attachments_dir(self.log.as_deref());
        for (n, picture) in ask.images.iter_mut().enumerate() {
            let path = Path::new(&picture.path);
            if path.starts_with(&kept) {
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
            if !["png", "jpg", "jpeg", "gif", "webp", "heic", "tiff"].contains(&ext.as_str()) {
                return Err(format!("--image {} isn't an image (png, jpg, gif, webp, heic)", picture.path));
            }
            if !path.is_absolute() || !path.is_file() {
                return Err(format!("--image {}: no such file (give its full path)", picture.path));
            }
            if picture.caption.as_ref().is_some_and(|c| c.chars().count() > CAPTION) {
                return Err(format!("keep an --image's caption to {CAPTION} characters (\"Before\", \"Option A\")"));
            }
            std::fs::create_dir_all(&kept).map_err(|e| e.to_string())?;
            let copy = kept.join(format!("ask-{}-{n}.{ext}", ask.id));
            std::fs::copy(path, &copy).map_err(|e| format!("--image {}: {e}", picture.path))?;
            picture.path = copy.to_string_lossy().into_owned();
        }
        Ok(())
    }

    /// What an agent is told as its ask is made, beside its id: a run's limit, or that it wrote the user nothing (unsaid).
    pub fn hint(&self, ask: &Ask) -> Option<String> {
        if ask.kind == AskKind::Run {
            let quiet = crate::stuck::span(run_limit(self.lock().run_limit, ask).as_secs());
            return Some(format!(
                "Zero stops run {} if it prints nothing for {quiet} (SIGINT, then SIGTERM, then SIGKILL); a quiet one that \
                takes longer: ask again with zero run --expect 2h.",
                ask.id
            ));
        }
        self.unsaid(ask)
    }

    /// A hint for an agent whose question or choice ends its turn on the card with no words of its own to the user since
    /// the turn's message: they'd see its thinking and the card alone. A hint, never a refusal: the ask is made. None
    /// when Zero can't read the task's conversation.
    pub fn unsaid(&self, ask: &Ask) -> Option<String> {
        if !matches!(ask.kind, AskKind::Question | AskKind::Choice) || ask.waits != Some(false) {
            return None;
        }
        let session = (ask.agent.runtime.as_deref() == Some("zerod")).then_some(ask.agent.reference.as_deref()).flatten()?;
        let items = self.conversations.get()?(session, false)?;
        crate::about::automatic(&items).is_none().then(|| {
            format!("You wrote the user nothing this turn: put your answer in your final message, above [zero: asked {}].", ask.id)
        })
    }

    /// What an ask from a zerod task is about (about.rs): the heading or item it names, else its agent's words just
    /// before it. Err when what it names isn't there, for the agent to fix; `create` then takes the words before it.
    pub fn about(&self, ask: &mut Ask) -> Result<(), String> {
        let session = (ask.agent.runtime.as_deref() == Some("zerod")).then_some(ask.agent.reference.as_deref()).flatten();
        let (Some(session), Some(read), true) = (session, self.conversations.get(), crate::about::asks(ask)) else {
            ask.about = None;
            return Ok(());
        };
        // Already worked out (checked before it's made, then made).
        if ask.about.as_ref().is_some_and(|a| !a.item.is_empty()) {
            return Ok(());
        }
        let anchor = ask.about.take().and_then(|a| a.anchor).filter(|a| !a.trim().trim_start_matches('#').is_empty());
        let items = read(session, anchor.is_some()).unwrap_or_default();
        ask.about = match anchor {
            Some(anchor) => Some(crate::about::linked(&items, &anchor)?),
            None => crate::about::automatic(&items),
        };
        Ok(())
    }

    /// The user writing to a task may answer one of its open asks there, or write about something else and leave it
    /// open on purpose (a step they're still running): Zero can't tell which, so it withdraws none and tells the agent,
    /// under the user's words, what's still open, to withdraw what the words answered. The provider's own questions are
    /// its adapter's (declined as the words go). Sent, as they're sent; queued, as they're given from the queue (Daemon's
    /// note_with), the queue keeping the user's own words. With one ask open, the words are taken as about it: the
    /// agent's answer to them is kept with it (keep_reply).
    pub fn with_open_asks(&self, id: &str, text: String) -> String {
        let open: Vec<_> = self
            .asks()
            .into_iter()
            .filter(|a| {
                !a.state.is_final()
                    && a.request.is_none()
                    && !matches!(a.kind, AskKind::Note | AskKind::Message)
                    && a.agent.runtime.as_deref() == Some("zerod")
                    && a.agent.reference.as_deref() == Some(id)
            })
            .collect();
        if open.is_empty() {
            return text;
        }
        if let [ask] = open.as_slice() {
            let said = &mut self.lock().said_on;
            said.push((ask.id.clone(), text.trim().to_string()));
            let keep = said.len().saturating_sub(20);
            said.drain(..keep);
        }
        let which = open.iter().map(|a| format!("{} (\"{}\")", a.id, a.title)).collect::<Vec<_>>().join(", ");
        format!(
            "{text}\n\n{} {which}. If the user's words answer one, withdraw it with `zero withdraw <id>`; leave the rest for them.)",
            crate::daemon::OPEN_ASKS_MARK
        )
    }

    /// A task's turn ended: the asks made in it are about the answer it ended on (about.rs answered).
    pub fn answered(&self, session: &str, items: &[crate::model::Item]) {
        for (id, about) in crate::about::answered(session, items, &self.asks()) {
            self.update(&id, |a| {
                a.about = Some(about);
                true
            });
        }
    }

    /// The agent's answer to the user's words on one of its asks, kept with that ask (about.rs reply), as a turn ends.
    pub fn keep_reply(&self, items: &[crate::model::Item]) {
        let said = self.lock().said_on.clone();
        let Some((id, reply)) = crate::about::reply(items, &self.asks(), &said) else { return };
        self.update(&id, |a| {
            a.replies.push(reply);
            true
        });
    }

    /// A worker (a task under a lead): its done goes to its lead with its report, never asked of the user.
    pub fn is_worker(&self, agent: &AgentIdentity) -> bool {
        self.workers.get().is_some_and(|test| test(agent))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<InboxEvent> {
        self.events.subscribe()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn asks(&self) -> Vec<Ask> {
        self.lock().asks.clone()
    }

    /// The asks `keep` takes, copied alone: the inbox keeps tens of thousands (60 MB), most of agents long gone.
    pub fn asks_of(&self, keep: impl Fn(&Ask) -> bool) -> Vec<Ask> {
        self.lock().asks.iter().filter(|a| keep(a)).cloned().collect()
    }

    pub fn ask(&self, id: &str) -> Option<Ask> {
        // An agent may write an id back in capitals ("[zero: asked K2M4P6]"): ids differ in more than case.
        self.lock().asks.iter().find(|a| a.id.eq_ignore_ascii_case(id)).cloned()
    }

    pub fn open_asks(&self) -> Vec<Ask> {
        self.lock().asks.iter().filter(|a| !a.state.is_final()).cloned().collect()
    }

    pub fn offline(&self) -> HashSet<String> {
        self.lock().offline.clone()
    }

    /// The latest identity known for an agent.
    pub fn identity(&self, name: &str) -> Option<AgentIdentity> {
        identity(&self.lock().asks, name)
    }

    /// `keep_id` keeps the caller's id (a drop client names its files by it) unless it is taken.
    pub fn create(&self, incoming: Ask, keep_id: bool) -> Ask {
        self.create_as(incoming, keep_id, false)
    }

    /// Zero's own note of a change to who reaches this machine (`Ask::security`), `title` and `text`.
    pub fn note_security(&self, title: &str, text: String) -> Ask {
        let agent = crate::ask::AgentIdentity { name: "Zero".into(), ..Default::default() };
        let mut ask = Ask::new(AskKind::Note, title, agent, 0);
        ask.body = text;
        self.create_as(ask, false, true)
    }

    fn create_as(&self, incoming: Ask, keep_id: bool, security: bool) -> Ask {
        self.create_with(incoming, keep_id, security, Review::None)
    }

    fn create_with(&self, incoming: Ask, keep_id: bool, security: bool, review: Review) -> Ask {
        let mut ask = incoming.clone();
        if self.about(&mut ask).is_err() {
            ask.about = None;
            let _ = self.about(&mut ask);
        }
        let mut state = self.lock();
        // Done is confirmed through `done` alone (its token, or the user's word): never taken as a client sent it.
        ask.confirmed = false;
        // Nor which ask it shares the outcome of: zerod's own to find (a run its own task already asks for).
        ask.same_as = None;
        ask.done_check = false;
        ask.mcp_made = false;
        ask.moving = None;
        ask.loop_change = None;
        ask.origin = None;
        ask.askpass = None;
        ask.security = security;
        // Nor a run's answer: only the user's, given after it was made, or zerod's own review's (Inbox::review). Nor its
        // kind allowed for the task: the agent's `--allow` grants nothing, as each run is the user's rules' or reviewer's.
        (ask.approved_by, ask.review) = (None, None);
        if ask.kind == AskKind::Run {
            (ask.answer, ask.choice, ask.run, ask.exit_code, ask.allow) = (None, None, None, None, None);
            // Its first option is the one that runs it (`declines`), so it says so, whatever label the client sent.
            match ask.options.first_mut() {
                Some(first) => *first = "Run".into(),
                None => ask.options.push("Run".into()),
            }
        }
        // A run's card says what approving means in zerod's words, apart from the agent's why: where it runs and
        // where its output goes.
        // And when Zero stops it.
        ask.ended_by = None;
        if ask.kind == AskKind::Run {
            let place = ask.cwd.as_deref().map(|cwd| format!(", in {cwd}")).unwrap_or_default();
            let quiet = crate::stuck::span(run_limit(state.run_limit, &ask).as_secs());
            ask.terms = Some(format!(
                "Runs as you, outside the task's limits{place}. Its output goes to the task: the task can do and read what you \
                can. Zero stops it if it prints nothing for {quiet}."
            ));
        } else {
            ask.terms = None;
        }
        if !keep_id || incoming.id.is_empty() || state.asks.iter().any(|a| a.id == incoming.id) {
            ask.id = crate::ask::new_id()
        }
        // The options are the agent's guesses: the user can always answer in their own words instead.
        if ask.kind == AskKind::Choice && !ask.options.is_empty() && !ask.options.iter().any(|o| Ask::expects_text(o)) {
            ask.options.push("Something else…".into());
        }
        ask.state = AskState::Waiting;
        let requested = incoming.expires_at.0 - incoming.created_at.0;
        let ttl = if requested > 0 { requested } else { state.default_ttl };
        ask.created_at = Time::now();
        ask.expires_at = Time(ask.created_at.0 + ttl);
        if matches!(ask.kind, AskKind::Note | AskKind::Message) {
            ask.state = AskState::Answered;
            ask.answered_at = Some(ask.created_at);
        }
        // What's known about the agent carries into every later item, however little the caller said.
        ask.agent.name = resolve(&state.asks, &ask.agent);
        if let Some(known) = identity(&state.asks, &ask.agent.name) {
            let a = &mut ask.agent;
            a.session = a.session.clone().or(known.session);
            a.label = a.label.clone().or(known.label);
            a.account = a.account.clone().or(known.account);
            a.runtime = a.runtime.clone().or(known.runtime);
            a.reference = a.reference.clone().or(known.reference);
            a.launch = a.launch.clone().or(known.launch);
        }
        // Saying where it is again within ten minutes, nothing else between, rewrites the last note.
        if ask.kind == AskKind::Note
            && !ask.security
            && ask.status.is_none()
            && let Some(i) = state.asks.iter().rposition(|a| a.agent.name == ask.agent.name && a.kind != AskKind::Message)
            && state.asks[i].kind == AskKind::Note
            && !state.asks[i].security
            && state.asks[i].status.is_none()
            && ask.created_at.0 - state.asks[i].created_at.0 < 600
        {
            let last = &mut state.asks[i];
            last.body = ask.body;
            last.title = ask.title;
            last.needs = ask.needs;
            last.request = ask.request;
            last.created_at = ask.created_at;
            last.answered_at = Some(ask.created_at);
            let last = last.clone();
            drop(state);
            self.changed(&last);
            return last;
        }
        // Run without a card, by the user's rule or Zero's reviewer: made running, its record the line it was run by.
        if ask.kind == AskKind::Run
            && let Review::Ran { by, line, folder, git } = &review
        {
            (ask.state, ask.answer, ask.choice, ask.approved_by) = (AskState::Pending, Some(line.clone()), Some(0), Some(by.clone()));
            if let Some((judged, _)) = folder {
                ask.cwd = Some(judged.clone())
            }
            state.asks.push(ask.clone());
            drop(state);
            self.changed(&ask);
            let pinned = git.as_ref().map(|git| crate::run_rules::git_exports(Some(git))).unwrap_or_default();
            self.run_within(ask.clone(), folder.as_ref().map(|(_, task)| task.clone()), pinned);
            return ask;
        }
        if let Review::Card(why) = review {
            ask.review = Some(why)
        }
        // A run its task already asks for, unanswered: one card, one run, both asks told the outcome. Another task's
        // is never folded in: a run's output goes to the task whose card the user approved, and no other.
        if ask.kind == AskKind::Run
            && let Some(original) = state.asks.iter().rev().find(|a| {
                a.kind == AskKind::Run
                    && a.agent.name == ask.agent.name
                    && a.state == AskState::Waiting
                    && a.same_as.is_none()
                    && a.command == ask.command
                    && a.cwd == ask.cwd
                    && ask.created_at.0 - a.created_at.0 < 600
            })
        {
            ask.same_as = Some(original.id.clone());
        }
        state.asks.push(ask.clone());
        let expires = !matches!(ask.kind, AskKind::Note | AskKind::Message);
        drop(state);
        self.changed(&ask);
        if expires {
            self.schedule_expiry(&ask.id, ttl)
        }
        ask
    }

    fn schedule_expiry(&self, id: &str, seconds: i64) {
        let (me, key) = (self.me.clone(), format!("expire-{id}"));
        let id = id.to_string();
        let timer = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(seconds.max(0) as u64)).await;
            if let Some(inbox) = me.upgrade() {
                inbox.expire(&id)
            }
        });
        if let Some(old) = self.lock().timers.insert(key, timer) {
            old.abort()
        }
    }

    /// Picks option `index`.
    pub fn choose(&self, id: &str, index: usize) {
        let Some(ask) = self.ask(id).filter(|a| a.state == AskState::Waiting && index < a.options.len()) else { return };
        self.stage(id, ask.options[index].clone(), declines(&ask, index), Some(index));
    }

    /// Picks a text option with its text: the answer reads "label: text", or the label alone when empty.
    pub fn answer(&self, id: &str, index: usize, text: &str) {
        let Some(ask) = self.ask(id).filter(|a| a.state == AskState::Waiting && index < a.options.len()) else { return };
        let label = ask.options[index].trim_end_matches(['…', '.', ' ']).to_string();
        let text = text.trim();
        let answer = if text.is_empty() { label } else { format!("{label}: {text}") };
        self.stage(id, answer, declines(&ask, index), Some(index));
    }

    /// A typed reply; on a run, only a reason to decline it.
    pub fn reply(&self, id: &str, text: &str) {
        let Some(ask) = self.ask(id).filter(|a| a.state == AskState::Waiting) else { return };
        self.stage(id, text.into(), ask.kind == AskKind::Run, None);
    }

    /// Whether the user answered this ask while this inbox was open (choose, answer, reply), rather than its answer
    /// being read back from the log, which any of the user's processes can write.
    pub fn answered_here(&self, id: &str) -> bool {
        self.lock().answered_here.contains(id)
    }

    pub fn take_back(&self, id: &str) -> bool {
        let mut state = self.lock();
        let Some(ask) = state.asks.iter_mut().find(|a| a.id == id && a.state == AskState::Pending) else { return false };
        ask.state = AskState::Waiting;
        ask.answer = None;
        ask.choice = None;
        let ask = ask.clone();
        if let Some(timer) = state.timers.remove(id) {
            timer.abort()
        }
        drop(state);
        self.changed(&ask);
        true
    }

    pub fn dismiss(&self, id: &str) {
        let mut state = self.lock();
        let before = state.asks.len();
        state.asks.retain(|a| a.id != id || !a.state.is_final());
        if state.asks.len() != before {
            let _ = self.events.send(InboxEvent::Removed(id.into()));
        }
    }

    pub fn cancel_run(&self, id: &str) {
        let Some(handle) = self.ask(id).and_then(|a| a.run) else { return };
        // The user's Stop: it ends as stopped, and its agent is told the user stopped it, never that Zero lost it. Only
        // while it runs: one that already ended by itself keeps its real end.
        self.update(id, |a| {
            if a.state != AskState::Running {
                return false;
            }
            a.status = Some("stopped".into());
            true
        });
        let runs = self.runs();
        tokio::spawn(async move { runs.stop(&handle).await });
    }

    /// Takes back an open ask: the agent withdrew it, or the user answered it some other way. Nobody is told.
    /// `zero done`: an agent's word that its task is done, taken in two. Without a token it isn't done yet: the agent
    /// is told what done means and given a token; with that token (once, within DONE_WINDOW) the task is done,
    /// confirmed. A bare "done" cost an agent nothing to say, and it said it when a piece felt finished (committed, not
    /// shipped), putting the task away.
    pub fn done(&self, agent: &AgentIdentity, said: &str, token: Option<&str>) -> Result<(), String> {
        // Done in two, and the user asked when unsure, is a lead's word to the user. A worker's goes to its lead with its
        // report, which judges it: taken at its word.
        if self.is_worker(agent) {
            self.confirm(agent, said, "done");
            return Ok(());
        }
        if token.is_some()
            && let Some(refused) = self.done_unanswered(agent)
        {
            return Err(refused);
        }
        let quoted = said.replace('"', "'");
        self.second_word(agent, said, token, "done", || {
            format!(
                "Not marked done yet. Done means one of these, not a piece that feels finished:\n\
            - the user said the task is done;\n\
            - the work is finished end to end: merged, deployed and checked, its ticket closed, nothing left that \
            anyone has to do for it. Committed, pushed, or sent for review is not done.\n\
            If one of those is so, confirm within 5 minutes: zero done \"{quoted}\" --confirm {{token}}\n\
            Unsure? Ask the user instead, and their answer decides: zero done \"{quoted}\" --ask"
            )
        })
    }

    /// `zero blocked`: an agent's word that its task can't go on at all, taken in two as done is: red on the board,
    /// so it's kept for what's big. Waiting on a review or CI is Waiting; what the user can give is an ask.
    pub fn blocked(&self, agent: &AgentIdentity, said: &str, token: Option<&str>) -> Result<(), String> {
        let quoted = said.replace('"', "'");
        self.second_word(agent, said, token, "blocked", || {
            format!(
                "Not marked blocked yet. Blocked means the task can't go on at all, on any \
            part of it, until something outside you and the user changes: an outage, access only another team can \
            grant, a dependency broken upstream. A worker is blocked too when it can't go on without a decision only its \
            lead or the user can make (its lead takes it to them). It shows red, so keep it for that.\n\
            - Waiting on a review, CI, a deploy or QA is waiting: zero note \"…\" --waiting.\n\
            - Something the user can give (an answer, access, a decision) is an ask: zero ask.\n\
            If it is blocked, confirm within 5 minutes: zero blocked \"{quoted}\" --confirm {{token}}"
            )
        })
    }

    /// Done or blocked, confirmed with the token the first call gave: a note with that status the board believes.
    fn second_word(
        &self, agent: &AgentIdentity, said: &str, token: Option<&str>, status: &str, meaning: impl Fn() -> String,
    ) -> Result<(), String> {
        let key = format!("{status} {}", agent.name);
        let mut state = self.lock();
        let Some(token) = token else {
            let token = crate::ask::new_id();
            state.done_tokens.insert(key, (token.clone(), std::time::Instant::now()));
            return Err(meaning().replace("{token}", &token));
        };
        let good = state.done_tokens.get(&key).is_some_and(|(kept, at)| kept == token && at.elapsed() < DONE_WINDOW);
        if !good {
            return Err(format!("That token isn't good (wrong, used, or older than 5 minutes): run zero {status} again."));
        }
        state.done_tokens.remove(&key);
        drop(state);
        self.confirm(agent, said, status);
        Ok(())
    }

    /// The agent asked the user whether its task is done (`zero done --ask`), and they haven't said Done: the question is
    /// open, or closed some other way (expired, withdrawn, Not yet). Their answer decides, so its own token can't: an
    /// agent took silence for a yes. Once it's closed, the user's own words to the task since (done, said in chat) are
    /// theirs to read: Zero can't tell what they mean. While it's open, their word in chat means withdrawing it first.
    fn done_unanswered(&self, agent: &AgentIdentity) -> Option<String> {
        let question = self.lock().asks.iter().rev().find(|a| a.done_check && a.agent.name == agent.name).cloned()?;
        let id = &question.id;
        if question.state == AskState::Answered && question.choice == Some(0) {
            return None;
        }
        if !question.state.is_final() {
            return Some(format!(
                "Not marked done: you asked the user whether it's done (ask {id}), and they haven't answered. Their answer \
                 decides, and silence isn't a yes: end your turn [zero: asked {id}]. If they said it's done in chat, \
                 withdraw the ask (zero withdraw {id}) and confirm again."
            ));
        }
        let session = agent.reference.as_deref().or_else(|| agent.name.strip_prefix("zerod-"));
        let items = session.zip(self.conversations.get()).and_then(|(session, read)| read(session, true)).unwrap_or_default();
        let spoke_since = items.iter().any(|i| {
            matches!(&i.kind, crate::model::ItemKind::User { text, .. } if crate::daemon::users_own(text))
                && i.at.is_some_and(|at| at >= question.created_at.0 * 1000)
        });
        (!spoke_since).then(|| {
            format!(
                "Not marked done: you asked the user whether it's done (ask {id}), and it closed without their Done. Their \
                 answer decides, and silence isn't a yes. Carry on with what's left, or ask again: zero done \"…\" --ask"
            )
        })
    }

    /// `zero done --ask`: the user asked whether the task is done; their Done confirms it (finish).
    pub fn ask_done(&self, agent: &AgentIdentity, said: &str) -> Ask {
        let ttl = self.lock().default_ttl;
        let mut question = Ask::new(AskKind::Choice, "Is this task done?", agent.clone(), ttl);
        question.body = said.to_string();
        question.options = vec!["Done".into(), "Not yet…".into()];
        question.waits = Some(false);
        let created = self.create(question, false);
        self.update(&created.id, |a| {
            a.done_check = true;
            true
        });
        self.ask(&created.id).unwrap_or(created)
    }

    /// The user's own word on where a task stands (done, waiting, blocked): taken as its agent's confirmed note.
    pub fn mark(&self, agent: &AgentIdentity, status: &str) {
        self.confirm(agent, &format!("You marked it {status}."), status)
    }

    /// The task done or blocked, confirmed: a note the board takes as said.
    fn confirm(&self, agent: &AgentIdentity, said: &str, status: &str) {
        let mut note = Ask::new(AskKind::Note, "Update", agent.clone(), 0);
        note.body = said.to_string();
        note.status = Some(status.into());
        let created = self.create(note, false);
        self.update(&created.id, |a| {
            a.confirmed = true;
            true
        });
    }

    pub fn withdraw(&self, id: &str, reason: Option<&str>) {
        let Some(id) = self.ask(id).map(|a| a.id) else { return };
        let id = id.as_str();
        // A command under way stops with it: nothing else would stop it, and with its ask closed the user had no way to.
        let running = self.ask(id).filter(|a| a.state == AskState::Running).and_then(|a| a.run);
        let updated = self.update(id, |a| {
            if a.state.is_final() {
                return false;
            }
            a.status = Some("withdrawn".into());
            a.answer = reason.map(String::from);
            a.choice = None;
            true
        });
        if updated {
            if let Some(timer) = self.lock().timers.remove(id) {
                timer.abort()
            }
            if let Some(handle) = running {
                self.append_output(id, "\n(Stopped: the agent withdrew it.)\n");
                let runs = self.runs();
                tokio::spawn(async move { runs.stop(&handle).await });
            }
            self.finish(id, AskState::Expired, None);
        }
    }

    fn stage(&self, id: &str, answer: String, declined: bool, choice: Option<usize>) {
        self.update(id, |a| {
            a.state = AskState::Pending;
            a.answer = Some(answer);
            a.choice = choice;
            true
        });
        let (me, key, delay) = (self.me.clone(), id.to_string(), self.lock().take_back);
        let id = id.to_string();
        let timer = tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            if let Some(inbox) = me.upgrade() {
                inbox.commit(&id, declined)
            }
        });
        if let Some(old) = self.lock().timers.insert(key, timer) {
            old.abort()
        }
    }

    fn commit(&self, id: &str, declined: bool) {
        let mut state = self.lock();
        state.timers.remove(id);
        state.answered_here.insert(id.into());
        drop(state);
        let Some(ask) = self.ask(id).filter(|a| a.state == AskState::Pending) else { return };
        if declined {
            self.finish(id, AskState::Declined, None)
        } else if ask.kind == AskKind::Run {
            self.run(ask)
        } else if ask.moving.is_some() {
            match self.mover.get().cloned() {
                Some(apply) => self.apply_approved(ask, apply),
                None => self.finish(id, AskState::Declined, None),
            }
        } else if ask.loop_change.is_some() {
            match self.looper.get().cloned() {
                Some(apply) => self.apply_approved(ask, apply),
                None => self.finish(id, AskState::Declined, None),
            }
        } else if ask.mcp.is_some() {
            match self.mcp.get().cloned().filter(|_| ask.mcp_made) {
                Some(apply) => self.apply_mcp(ask, apply),
                None => {
                    self.update(id, |a| {
                        a.output = "Zero didn't make this ask: nothing was kept. Propose it again.".into();
                        true
                    });
                    self.finish(id, AskState::Declined, None)
                }
            }
        } else {
            self.finish(id, AskState::Answered, None)
        }
    }

    fn expire(&self, id: &str) {
        if self.ask(id).is_some_and(|a| a.state == AskState::Waiting) {
            self.finish(id, AskState::Expired, None)
        }
    }

    fn finish(&self, id: &str, state: AskState, exit_code: Option<i32>) {
        let mut held = self.lock();
        if let Some(timer) = held.timers.remove(&format!("expire-{id}")) {
            timer.abort()
        }
        // A run's askpass ends with it: its token refused from now on, a helper still waiting let go.
        held.askpass_tokens.retain(|_, run| run != id);
        held.passwords.remove(id);
        drop(held);
        // Asked whether its task is done, the user said Done: done, confirmed.
        if state == AskState::Answered
            && let Some(question) = self.ask(id).filter(|a| a.done_check && a.choice == Some(0))
        {
            self.confirm(&question.agent, &question.body, "done");
        }
        self.update(id, |a| {
            a.state = state;
            a.askpass = None;
            a.answered_at = Some(Time::now());
            if exit_code.is_some() {
                a.exit_code = exit_code
            }
            true
        });
        self.deliver_answer(id);
        let Some(done) = self.ask(id) else { return };
        let twins: Vec<String> =
            self.lock().asks.iter().filter(|a| a.same_as.as_deref() == Some(id) && !a.state.is_final()).map(|a| a.id.clone()).collect();
        for twin in twins {
            self.update(&twin, |a| {
                a.output = done.output.clone();
                a.answer = done.answer.clone();
                a.choice = done.choice;
                true
            });
            self.finish(&twin, state, done.exit_code);
        }
    }

    /// Changes an ask, logs it and tells everyone; false when `change` declined to.
    fn update(&self, id: &str, change: impl FnOnce(&mut Ask) -> bool) -> bool {
        let mut state = self.lock();
        let Some(ask) = state.asks.iter_mut().find(|a| a.id == id) else { return false };
        if !change(ask) {
            return false;
        }
        let ask = ask.clone();
        drop(state);
        self.changed(&ask);
        true
    }

    fn changed(&self, ask: &Ask) {
        self.write_log(ask);
        let _ = self.events.send(InboxEvent::Ask(Box::new(ask.clone())));
    }

    /// The MCP server approved: kept and given out, then the ask answered with what its task is told.
    fn apply_mcp(&self, ask: Ask, apply: McpApply) {
        let id = ask.id.clone();
        self.update(&id, |a| {
            a.state = AskState::Running;
            true
        });
        let me = self.me.clone();
        tokio::spawn(async move {
            let said = apply(ask).await.unwrap_or_else(|error| format!("Zero couldn't keep it: {error}"));
            let Some(inbox) = me.upgrade() else { return };
            inbox.update(&id, |a| {
                a.output = said;
                true
            });
            inbox.finish(&id, AskState::Answered, None);
        });
    }

    /// The move or loop change the user approved: its outcome the answer. A task that moved hears nothing here: it was
    /// put away, and its words would bring it back; one that didn't hears why.
    fn apply_approved(&self, ask: Ask, apply: McpApply) {
        let id = ask.id.clone();
        self.update(&id, |a| {
            a.state = AskState::Running;
            true
        });
        let me = self.me.clone();
        tokio::spawn(async move {
            let outcome = apply(ask).await;
            let Some(inbox) = me.upgrade() else { return };
            inbox.update(&id, |a| {
                match &outcome {
                    Ok(said) => {
                        a.output = said.clone();
                        if let Some(moving) = a.moving.as_mut() {
                            moving["moved"] = true.into()
                        }
                    }
                    Err(why) if a.moving.is_some() => a.output = format!("Not moved: {why}"),
                    // A loop's: approved, but not done (its CLI exits 1).
                    Err(why) => (a.output, a.status) = (why.clone(), Some("failed".into())),
                }
                true
            });
            inbox.finish(&id, AskState::Answered, None);
        });
    }

    /// Runs the command where zerod's restart can't reach it (runs.rs), in its folder through the user's login shell,
    /// and follows it to its end: its output into the ask as it comes, then its exit code.
    fn run(&self, ask: Ask) {
        self.run_within(ask, None, String::new())
    }

    /// A run, and for one the reviewer judged, the task's folder its own must still be in as it starts (a link
    /// repointed meanwhile isn't followed elsewhere), and zerod's exports that pin its git (run_rules::git_exports).
    fn run_within(&self, ask: Ask, task: Option<String>, pinned: String) {
        let id = ask.id.clone();
        if let Some(task) = task
            && crate::run_rules::inside(ask.cwd.as_deref().unwrap_or_default(), &task).as_deref() != ask.cwd.as_deref()
        {
            self.append_output(&id, "Zero didn't run it: its folder changed after the reviewer judged it.\n");
            return self.finish(&id, AskState::Declined, None);
        }
        self.update(&id, |a| {
            a.state = AskState::Running;
            true
        });
        let token: String = crate::noise::random::<32>().iter().map(|b| format!("{b:02x}")).collect();
        self.lock().askpass_tokens.insert(token.clone(), id.clone());
        let (me, runs) = (self.me.clone(), self.runs());
        // A run without a card: git in it with its hooks, file monitor and pager off (zerod's words before it).
        let command = ask.command.clone().unwrap_or_default();
        let safe = ask.approved_by.as_ref().map(|_| crate::run_rules::safe_prefix() + &pinned).unwrap_or_default();
        tokio::spawn(async move {
            let started = runs.start(&id, &format!("{safe}{command}"), ask.cwd.as_deref(), &token).await;
            let Some(inbox) = me.upgrade() else { return };
            match started {
                Ok(handle) => {
                    inbox.update(&id, |a| {
                        a.run = Some(handle.clone());
                        true
                    });
                    inbox.follow(&id, handle);
                }
                Err(error) => {
                    inbox.append_output(&id, &format!("zero: {error}\n"));
                    inbox.finish(&id, AskState::Answered, Some(127));
                }
            }
        });
    }

    /// Reads a run's files until it ends: what it printed into its ask, then its outcome. Nothing knows of it any more
    /// and no exit code was kept: lost, said so (runs.rs).
    fn follow(&self, id: &str, handle: String) {
        let (me, id, runs) = (self.me.clone(), id.to_string(), self.runs());
        tokio::spawn(async move {
            let Some((out, exit)) = runs.files(&handle) else {
                if let Some(inbox) = me.upgrade() {
                    inbox.lose(&id)
                }
                return;
            };
            let (mut offset, mut carry) = (0u64, vec![]);
            loop {
                let ended = exit.exists();
                let printed = read_from(&out, &mut offset);
                let Some(inbox) = me.upgrade() else { return };
                if !printed.is_empty() {
                    inbox.append_output(&id, &crate::runs::plain(&mut carry, &printed))
                }
                let Some(ask) = inbox.ask(&id) else { return };
                let (own, grace) = {
                    let state = inbox.lock();
                    (state.run_limit, state.run_grace)
                };
                let limit = run_limit(own, &ask);
                let over = |a: &mut Ask| {
                    let late = a.state == AskState::Running && a.status.is_none();
                    if late {
                        a.status = Some("timeout".into())
                    }
                    late
                };
                // Its limit counts from its last output, as its output file's time says: one still printing is never
                // stopped, and a run taken over from the zerod before keeps its quiet time.
                let quiet = std::fs::metadata(&out).and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
                if !ended && quiet.is_some_and(|quiet| quiet > limit) && inbox.update(&id, over) {
                    drop(inbox);
                    let how = runs.stop_gently(&handle, grace).await;
                    let Some(inbox) = me.upgrade() else { return };
                    let ran = crate::stuck::span((Time::now().0 - ask.answered_at.unwrap_or(ask.created_at).0).max(0) as u64);
                    let said = format!(
                        "it printed nothing for {} (Zero's limit for a run without output; `zero run --expect 2h` raises \
                        it), after {ran} in all. {how}",
                        crate::stuck::span(limit.as_secs())
                    );
                    inbox.update(&id, |a| {
                        a.ended_by = Some(said.clone());
                        true
                    });
                    continue;
                }
                if ended {
                    if let Some(said) = inbox.ask(&id).and_then(|a| a.ended_by) {
                        inbox.append_output(&id, &format!("\n(Zero stopped it: {said}.)\n"));
                    }
                    inbox.output_ended(&id);
                    let code = std::fs::read_to_string(&exit).ok().and_then(|c| c.trim().parse().ok());
                    // Withdrawn while it ran (and stopped): its outcome kept, its ask left withdrawn, not answered.
                    if inbox.ask(&id).is_some_and(|a| a.status.as_deref() == Some("withdrawn")) {
                        inbox.update(&id, |a| {
                            a.exit_code = Some(code.unwrap_or(-1));
                            true
                        });
                    } else {
                        inbox.finish(&id, AskState::Answered, Some(code.unwrap_or(-1)));
                    }
                    drop(inbox);
                    runs.release(&handle).await;
                    return;
                }
                if !runs.alive(&handle).await && !exit.exists() {
                    // Ended between the two looks: its exit code is there now.
                    tokio::time::sleep(crate::runs::POLL).await;
                    if exit.exists() {
                        continue;
                    }
                    let withdrawn = inbox.ask(&id).is_some_and(|a| a.status.as_deref() == Some("withdrawn"));
                    inbox.lose(&id);
                    // Stopped on purpose: nothing to keep of it.
                    if withdrawn {
                        drop(inbox);
                        runs.release(&handle).await
                    }
                    return;
                }
                drop(inbox);
                tokio::time::sleep(crate::runs::POLL).await;
            }
        });
    }

    /// A run whose outcome nobody knows (cut off with nothing kept of how it ended): never a success or an expiry,
    /// which read as "it never ran". Its agent is told to check before running it again.
    fn lose(&self, id: &str) {
        // Withdrawn and stopped: gone as it was meant to, nothing lost (and it stays withdrawn).
        if self.ask(id).is_some_and(|a| a.status.as_deref() == Some("withdrawn")) {
            return;
        }
        // Stopped by the user, or by Zero at its time limit: its end is known.
        if self.ask(id).is_some_and(|a| matches!(a.status.as_deref(), Some("stopped" | "timeout"))) {
            return self.finish(id, AskState::Answered, None);
        }
        self.update(id, |a| {
            a.status = Some("lost".into());
            true
        });
        self.finish(id, AskState::Answered, None);
    }

    fn append_output(&self, id: &str, chunk: &str) {
        let mut state = self.lock();
        let State { asks, printed, .. } = &mut *state;
        let Some(ask) = asks.iter_mut().find(|a| a.id == id) else { return };
        // ponytail: a run taken over from the zerod before starts its count at the output it kept.
        let seen = printed.entry(id.into()).or_insert_with(|| ask.output.len());
        *seen += chunk.len();
        ask.output.push_str(chunk);
        if ask.output.len() > OUTPUT_KEPT + 64 * 1024 {
            // The log keeps the end; the waiting agent already got everything as it streamed.
            let mut cut = ask.output.len() - OUTPUT_KEPT;
            while !ask.output.is_char_boundary(cut) {
                cut += 1
            }
            let end = ask.output.split_off(cut);
            ask.output = format!("{}{end}", kept_only_the_end(*seen));
        }
        drop(state);
        let _ = self.events.send(InboxEvent::Output { id: id.into(), chunk: chunk.into() });
    }

    /// A run's output once it has ended: its count of what it printed, said in full (the last cut may be before its
    /// last bytes).
    fn output_ended(&self, id: &str) {
        let mut state = self.lock();
        let State { asks, printed, .. } = &mut *state;
        let Some(seen) = printed.remove(id) else { return };
        let Some(ask) = asks.iter_mut().find(|a| a.id == id) else { return };
        if let Some(rest) = ask.output.strip_prefix(KEPT_ONLY_THE_END)
            && let Some((_, end)) = rest.split_once('\n')
        {
            ask.output = format!("{}{end}", kept_only_the_end(seen));
        }
    }

    /// Whether an agent's `zero ask` waits on ask `id`'s connection: one that hung up (its tool moved it to the
    /// background and stopped it) gets the answer as an --async ask's agent does, now if it's in; one that waits again
    /// reads it there. ponytail: an answer in the moment between a hang-up and waiting again goes both ways.
    pub fn on_the_line(&self, id: &str, on: bool) {
        let waits = if on { None } else { Some(false) };
        let changed = self.update(id, |a| {
            let change = a.waits != waits && !(on && a.state.is_final());
            if change {
                a.waits = waits
            }
            change
        });
        if changed && !on {
            self.deliver_answer(id)
        }
    }

    /// Types the answer into the session of an agent that asked with --async and so isn't waiting for it; again
    /// when the user retries a failed delivery.
    pub fn deliver_answer(&self, id: &str) {
        let Some(ask) = self.ask(id) else { return };
        if ask.waits != Some(false)
            || ask.moving.as_ref().is_some_and(|m| m["moved"] == true)
            || ask.status.as_deref() == Some("withdrawn")
            || (ask.same_as.is_some() && ask.state == AskState::Expired)
            || !ask.state.is_final()
        {
            return;
        }
        let text = Inbox::delivery_text(&ask);
        self.update(id, |a| {
            a.delivery = Some(Delivery::Sending);
            true
        });
        let (me, id, name) = (self.me.clone(), id.to_string(), ask.agent.name.clone());
        // A task on another machine: told over the link (Ask::origin).
        if ask.origin.is_some() {
            let Some(deliver) = self.elsewhere.get().cloned() else { return };
            tokio::spawn(async move {
                let delivered = deliver(ask).await.is_ok();
                if let Some(inbox) = me.upgrade() {
                    inbox.update(&id, |a| {
                        a.delivery = Some(if delivered { Delivery::Delivered } else { Delivery::Failed });
                        true
                    });
                }
            });
            return;
        }
        tokio::spawn(async move {
            let Some(inbox) = me.upgrade() else { return };
            let outcome = inbox.reach(&name, &text).await;
            inbox.update(&id, |a| {
                a.delivery = Some(if outcome.is_ok() { Delivery::Delivered } else { Delivery::Failed });
                true
            });
            if let Ok((identity, runtime)) = outcome {
                inbox.watch_reply(identity, text, runtime)
            }
        });
    }

    /// What an agent that isn't waiting is told: the answer, or for a run, how it went and the end of its output.
    pub fn delivery_text(ask: &Ask) -> String {
        let id = &ask.id;
        if ask.state == AskState::Expired {
            return format!(
                "Your ask {id} (\"{}\") expired without an answer from the user. Go on with what you recommended (or, \
                with none, what you would have), and say in your next message that you did; but what others will see or can't be \
                undone (a push, a merge, a message, a production change) waits for the user's word: ask again when they're back.",
                ask.title
            );
        }
        let reason = ask.answer.as_ref().map(|a| format!(": {a}")).unwrap_or_else(|| ".".into());
        if (ask.mcp.is_some() || ask.moving.is_some() || ask.loop_change.is_some()) && ask.state == AskState::Answered {
            return format!("The user approved your ask {id} (\"{}\"). {}", ask.title, ask.output);
        }
        if ask.kind != AskKind::Run {
            return if ask.state == AskState::Answered {
                format!("The user answered your ask {id} (\"{}\"): {}", ask.title, ask.answer.as_deref().unwrap_or(""))
            } else {
                format!("The user declined your ask {id} (\"{}\"){reason}", ask.title)
            };
        }
        let command = ask.command.as_deref().unwrap_or("");
        if ask.state != AskState::Answered && ask.approved_by.is_some() {
            return format!("Zero didn't run your command {id} (`{command}`): {}", ask.output.trim());
        }
        if ask.state != AskState::Answered {
            return format!("The user rejected your command {id} (`{command}`){reason}");
        }
        if ask.status.as_deref() == Some("lost") {
            return format!(
                "{} your command {id} (`{command}`), but Zero lost track of it while it ran: it may or may not have \
                finished. Check what it did before running it again.",
                if ask.approved_by.is_some() { "Zero ran" } else { "The user ran" }
            );
        }
        let lines: Vec<&str> = ask.output.split('\n').collect();
        let tail = lines[lines.len().saturating_sub(40)..].join("\n");
        let tail = tail.chars().rev().take(3000).collect::<Vec<_>>().into_iter().rev().collect::<String>();
        let tail = tail.trim();
        let printed = if tail.is_empty() { "It printed nothing.".to_string() } else { format!("Last of its output:\n```\n{tail}\n```") };
        if ask.status.as_deref() == Some("stopped") {
            return format!("The user stopped your command {id} (`{command}`) while it ran. {printed}");
        }
        if ask.status.as_deref() == Some("timeout") {
            let why = ask.ended_by.as_deref().unwrap_or("it ran past its time limit");
            return format!("Zero stopped your command {id} (`{command}`): {why}. {printed}");
        }
        let code = ask.exit_code.unwrap_or(0);
        let verdict = if code == 0 { "It succeeded (exit 0).".to_string() } else { format!("It FAILED with exit {code}.") };
        // Its git pinned to none (run_rules::git_exports): why git failed in it, and what works.
        let git_off = if ask.output.contains("/dev/null/none") {
            " git was off in it: Zero pins git in a run it makes without a card to the repository the task started in, \
            and here it has none it can trust (none known, or one the task could have made or changed), so git found \
            no repository. To have the user run it with git as it is, ask again with zero run --card: a card the user \
            approves, never a rule or the reviewer."
        } else {
            ""
        };
        match &ask.approved_by {
            Some(_) => format!(
                "Zero ran your command {id} (`{command}`) without a card ({}). {verdict} {printed}{git_off}",
                ask.answer.as_deref().unwrap_or_default()
            ),
            None => format!("The user ran your command {id} (`{command}`). {verdict} {printed}"),
        }
    }

    /// The user's words to an agent: delivered into its session (started again if it isn't running), then shown.
    pub async fn message(&self, text: &str, to: &str) -> Result<(), String> {
        let (identity, runtime) = self.reach(to, text).await?;
        let mut item = Ask::new(AskKind::Message, "Message", identity.clone(), 3600);
        item.body = text.into();
        item.status = Some("sent".into());
        self.create(item, false);
        // A slash command opens a picker in the agent's terminal; anything else gets an answer worth reading back.
        if !is_slash_command(text) {
            self.watch_reply(identity, text.into(), runtime)
        }
        Ok(())
    }

    /// The agent's answer to something it was sent comes back as a note from it.
    fn watch_reply(&self, identity: AgentIdentity, text: String, runtime: Arc<dyn Runtime>) {
        let me = self.me.clone();
        tokio::spawn(async move {
            let Some(reply) = runtime.reply(&identity, &text).await else { return };
            let Some(inbox) = me.upgrade() else { return };
            let mut note = Ask::new(AskKind::Note, "Replied", identity.clone(), 7 * 86400);
            note.body = reply;
            note.status = Some("done".into());
            inbox.create(note, false);
            inbox.relabel(&identity).await;
        });
    }

    /// Connects to the agent's session and types `text` into it.
    async fn reach(&self, name: &str, text: &str) -> Result<(AgentIdentity, Arc<dyn Runtime>), String> {
        let mut identity = self.identity(name).ok_or_else(|| format!("Zero doesn't know {name}"))?;
        let runtime = self.runtime_for(&identity).ok_or_else(|| format!("No way to reach {name}"))?;
        // An agent from before sessions were recorded: its session is the one that began with its first prompt.
        if identity.session.is_none() {
            let first = self.lock().asks.iter().find(|a| a.agent.name == name && a.kind == AskKind::Message).map(|a| a.body.clone());
            if let Some(first) = first
                && let Some(session) = runtime.find_session(&identity, &first).await
            {
                identity.session = Some(session);
                self.rebind(name, &identity);
            }
        }
        let connected = runtime.connect(&identity).await?;
        if connected != identity {
            self.rebind(name, &connected);
            identity = connected
        }
        {
            let mut state = self.lock();
            state.offline.remove(name);
            let sent = state.sent.entry(name.into()).or_default();
            sent.push((text.into(), Time::now()));
            let keep = sent.len().saturating_sub(10);
            sent.drain(..keep);
        }
        runtime.send(text, &identity).await?;
        Ok((identity, runtime))
    }

    fn runtime_for(&self, identity: &AgentIdentity) -> Option<Arc<dyn Runtime>> {
        self.runtimes.iter().find(|r| r.can_reach(identity)).cloned()
    }

    /// The agents whose sessions aren't running, and those Zero can reach, by name and sorted.
    pub fn agents(&self) -> (Vec<String>, Vec<String>) {
        let mut offline: Vec<String> = self.offline().into_iter().collect();
        let mut identities: HashMap<String, AgentIdentity> = HashMap::new();
        for ask in self.asks() {
            identities.insert(ask.agent.name.clone(), ask.agent);
        }
        let mut reachable: Vec<String> = identities.into_values().filter(|i| self.runtime_for(i).is_some()).map(|i| i.name).collect();
        offline.sort();
        reachable.sort();
        (offline, reachable)
    }

    pub fn can_message(&self, name: &str) -> bool {
        self.identity(name).is_some_and(|i| self.runtime_for(&i).is_some())
    }

    /// Moves everything recorded under one name to the identity the runtime reported.
    fn rebind(&self, name: &str, identity: &AgentIdentity) {
        let changed: Vec<Ask> = {
            let mut state = self.lock();
            state
                .asks
                .iter_mut()
                .filter(|a| a.agent.name == name)
                .map(|a| {
                    a.agent = identity.clone();
                    a.clone()
                })
                .collect()
        };
        for ask in changed {
            self.changed(&ask)
        }
    }

    /// Takes the runtime's current name for the agent as its label.
    pub async fn relabel(&self, identity: &AgentIdentity) {
        let Some(runtime) = self.runtime_for(identity) else { return };
        let Some(label) = runtime.display_name(identity).await else { return };
        if self.identity(&identity.name).and_then(|i| i.label).as_deref() == Some(label.as_str()) {
            return;
        }
        let last = {
            let mut state = self.lock();
            for ask in state.asks.iter_mut().filter(|a| a.agent.name == identity.name) {
                ask.agent.label = Some(label.clone())
            }
            state.asks.iter().rev().find(|a| a.agent.name == identity.name).cloned()
        };
        if let Some(last) = last {
            self.changed(&last)
        }
    }

    /// A prompt arrived in an agent's session (the plugin's prompt hook reports it): "zero" when Zero typed it;
    /// otherwise the user did, in the terminal, so the agent's open questions are answered there and withdrawn.
    /// Runs, and steps for the user to run themselves (a question with its command), stay open: only the user can
    /// run them, whatever they typed.
    pub fn prompted(&self, identity: &AgentIdentity, text: &str) -> &'static str {
        let name = resolve(&self.lock().asks, identity);
        if let Some(session) = &identity.session
            && let Some(mut known) = self.identity(&name)
            && known.session.as_ref() != Some(session)
        {
            known.session = Some(session.clone());
            known.label = None;
            self.rebind(&name, &known);
            if let Some(me) = self.me.upgrade() {
                tokio::spawn(async move { me.relabel(&known).await });
            }
        }
        let clean = text.trim();
        let ours = self.lock().sent.get(&name).is_some_and(|sent| {
            sent.iter()
                .any(|(words, at)| Time::now().0 - at.0 < 600 && clean.starts_with(&words.trim().chars().take(120).collect::<String>()))
        });
        if ours {
            return "zero";
        }
        let open: Vec<String> = self
            .lock()
            .asks
            .iter()
            .filter(|a| {
                a.agent.name == name
                    && a.kind != AskKind::Run
                    && a.command.is_none()
                    && a.same_as.is_none()
                    && matches!(a.state, AskState::Waiting | AskState::Pending)
            })
            .map(|a| a.id.clone())
            .collect();
        for id in open {
            self.withdraw(&id, Some("The user replied in the chat"))
        }
        "human"
    }

    /// Takes the agent out of the bar: a closing note in its timeline, its open asks expired, and its process
    /// stopped unless it's already gone. Anything it says afterwards brings it back.
    pub fn close_agent(&self, name: &str, stop: bool) {
        let Some(last) = self.lock().asks.iter().rev().find(|a| a.agent.name == name).cloned() else { return };
        if self.is_closed(name) && !self.has_open_asks(name) {
            return;
        }
        let open: Vec<String> = self
            .lock()
            .asks
            .iter()
            .filter(|a| a.agent.name == name && matches!(a.state, AskState::Waiting | AskState::Pending))
            .map(|a| a.id.clone())
            .collect();
        for id in open {
            self.finish(&id, AskState::Expired, None)
        }
        let mut note = Ask::new(AskKind::Note, "Closed", last.agent.clone(), 3600);
        note.body = if stop { "Closed by the user".into() } else { "Closed in its runtime".into() };
        note.status = Some("closed".into());
        self.create(note, false);
        if stop && let Some(runtime) = self.runtime_for(&last.agent) {
            tokio::spawn(async move { runtime.stop(&last.agent).await });
        }
    }

    /// True when closing the agent would also stop a running process.
    pub fn can_stop(&self, name: &str) -> bool {
        self.identity(name).is_some_and(|i| !self.lock().offline.contains(name) && self.runtime_for(&i).is_some())
    }

    fn has_open_asks(&self, name: &str) -> bool {
        self.lock().asks.iter().any(|a| a.agent.name == name && matches!(a.state, AskState::Waiting | AskState::Pending))
    }

    pub fn is_closed(&self, name: &str) -> bool {
        self.lock().asks.iter().rev().find(|a| a.agent.name == name && a.kind != AskKind::Message).and_then(|a| a.status.as_deref())
            == Some("closed")
    }

    pub async fn switch_model(&self, name: &str, model: Option<&str>, level: Option<&str>) -> Result<(), String> {
        let identity = self.identity(name).ok_or_else(|| format!("Zero doesn't know {name}"))?;
        self.runtime_for(&identity).ok_or_else(|| format!("No way to reach {name}"))?.switch_model(&identity, model, level).await
    }

    /// Which agents still run (every few seconds): stopped ones go grey, closed ones leave, titles catch up; once a
    /// minute, what has left the window goes.
    pub async fn refresh_liveness(&self) {
        let mut identities: HashMap<String, AgentIdentity> = HashMap::new();
        for ask in self.asks().into_iter().filter(|a| a.state != AskState::Expired) {
            identities.insert(ask.agent.name.clone(), ask.agent);
        }
        let all: Vec<AgentIdentity> = identities.values().cloned().collect();
        let mut stopped = HashSet::new();
        for runtime in &self.runtimes {
            stopped.extend(runtime.offline(&all).await)
        }
        self.lock().offline = stopped.clone();
        let open: Vec<AgentIdentity> = all.iter().filter(|a| !self.is_closed(&a.name)).cloned().collect();
        for runtime in &self.runtimes {
            for name in runtime.gone(&open).await {
                self.close_agent(&name, false)
            }
        }
        for identity in all.iter().filter(|i| i.session.is_some()) {
            self.relabel(identity).await
        }
        let agents = self.agents();
        if std::mem::replace(&mut self.lock().agents, agents.clone()) != agents {
            let _ = self.events.send(InboxEvent::Agents { offline: agents.0, reachable: agents.1 });
        }
        let tick = {
            let mut state = self.lock();
            state.ticks += 1;
            state.ticks
        };
        if tick % 12 != 1 {
            return;
        }
        self.trim(Time::now());
    }

    /// Lets go of what has left the window (`window`), telling clients (`Removed`) so they let go of it too.
    pub fn trim(&self, now: Time) {
        let removed: Vec<String> = {
            let mut state = self.lock();
            let mut keep = window(&state.asks, now).into_iter();
            let mut removed = vec![];
            state.asks.retain(|a| {
                let kept = keep.next().unwrap_or(true);
                if !kept {
                    removed.push(a.id.clone())
                }
                kept
            });
            removed
        };
        if removed.len() >= TRIMMED_AT_ONCE {
            let _ = self.events.send(InboxEvent::Trimmed);
            return;
        }
        for id in removed {
            let _ = self.events.send(InboxEvent::Removed(id));
        }
    }

    /// The first line of a prompt, cut to five words, as an agent's label; none when too short to name anything.
    pub fn gist(prompt: &str) -> Option<String> {
        let line = prompt.lines().next().unwrap_or("");
        let words: Vec<String> = line
            .split(' ')
            .map(|w| w.trim_matches(|c: char| c.is_ascii_punctuation() && c != '\'').to_string())
            .filter(|w| !w.is_empty())
            .collect();
        if words.len() < 3 {
            return None;
        }
        let kept = words[..words.len().min(5)].join(" ");
        let mut chars = kept.chars();
        let first = chars.next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
        Some(first + chars.as_str() + if words.len() > 5 { "…" } else { "" })
    }

    fn write_log(&self, ask: &Ask) {
        let Some(path) = &self.log else { return };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(mut line) = serde_json::to_vec(ask) else { return };
        line.push(b'\n');
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(&line);
        }
    }

    /// Just before a restart's exec: each running run's askpass token (memory alone had them) kept for the new build,
    /// in a file of the user's alone beside the log. `load` reads it once, for the runs it follows again.
    pub fn keep_askpass_for_restart(&self) {
        let Some(log) = &self.log else { return };
        let held = self.lock();
        let running = |id: &String| held.asks.iter().any(|a| &a.id == id && a.state == AskState::Running);
        let tokens: Vec<(&String, &String)> = held.askpass_tokens.iter().filter(|(_, id)| running(id)).collect();
        if let Ok(data) = serde_json::to_vec(&tokens)
            && let Err(error) = crate::integrations::write_private(&log.with_file_name(ASKPASS_KEPT), &data)
        {
            eprintln!("zerod: couldn't keep the runs' askpass tokens for the restart: {error}")
        }
    }

    /// Replays the log: the latest line per id wins, and what's kept of it is `window`'s. An answer still being staged waits again; a run that was running died with whatever ran it.
    fn load(&self) {
        let Some(path) = &self.log else { return };
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let mut by_id: HashMap<String, Ask> = HashMap::new();
        let mut order: Vec<String> = vec![];
        for line in text.lines() {
            let Ok(ask) = serde_json::from_str::<Ask>(line) else { continue };
            if !by_id.contains_key(&ask.id) {
                order.push(ask.id.clone())
            }
            by_id.insert(ask.id.clone(), ask);
        }
        let all: Vec<Ask> = order.iter().filter_map(|id| by_id.remove(id)).collect();
        let mut kept = vec![];
        let mut died = vec![];
        let mut running = vec![];
        for mut ask in all {
            // Its helper's wait ended with the zerod before (its token with it): its sudo fails, nothing waits here.
            // ponytail: a run's sudo asking past a restart fails, and so does one after an install of an unsigned build
            // and before the restart (its helper is other code than the one read at start); keep tokens across
            // restarts if that comes up.
            ask.askpass = None;
            // The zerod before held the connections `zero ask` waited on: none is on the line now. One still alive
            // waits again (on_the_line); for the rest, the answer goes to the task as an --async ask's does.
            if !ask.state.is_final() && ask.waits.is_none() {
                ask.waits = Some(false)
            }
            if ask.state == AskState::Pending {
                ask.state = AskState::Waiting;
                ask.answer = None;
                ask.choice = None;
            }
            // A run under way: followed again from its files, its output read afresh from them. One from before runs
            // were kept apart from zerod has nothing to follow: lost, said so.
            if ask.state == AskState::Running {
                match ask.run.clone() {
                    Some(handle) => {
                        ask.output.clear();
                        running.push((ask.id.clone(), handle))
                    }
                    None => {
                        ask.state = AskState::Answered;
                        ask.status = Some("lost".into());
                        ask.answered_at = Some(Time::now());
                        died.push(ask.clone());
                    }
                }
            }
            kept.push(ask)
        }
        let window = window(&kept, Time::now());
        let mut keep = window.into_iter();
        kept.retain(|_| keep.next().unwrap_or(true));
        let waiting: Vec<(String, i64)> =
            kept.iter().filter(|a| a.state == AskState::Waiting).map(|a| (a.id.clone(), a.expires_at.0 - Time::now().0)).collect();
        // The askpass tokens the build before kept for its runs (keep_askpass_for_restart): read once, and taken only
        // for a run followed again here.
        let file = path.with_file_name(ASKPASS_KEPT);
        let tokens: Vec<(String, String)> =
            std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        let _ = std::fs::remove_file(&file);
        {
            let mut held = self.lock();
            held.asks = kept;
            for (token, id) in tokens {
                if running.iter().any(|(run, _)| *run == id) {
                    held.askpass_tokens.insert(token, id);
                }
            }
        }
        for ask in died {
            self.write_log(&ask)
        }
        // Expiry timers need a runtime; an inbox opened outside one (a script) just doesn't expire.
        if tokio::runtime::Handle::try_current().is_ok() {
            for (id, seconds) in waiting {
                self.schedule_expiry(&id, seconds)
            }
            for (id, handle) in running {
                self.follow(&id, handle)
            }
        }
    }
}

/// The runs' askpass tokens kept across a restart's exec, beside the log (keep_askpass_for_restart).
const ASKPASS_KEPT: &str = "restart-askpass.json";

/// How long a run's command may be: all of it shows on its card, wrapped, with nothing folded or scrolled away.
const COMMAND: usize = 1000;
/// And its folder's path, which zerod's own line on the card names.
const FOLDER: usize = 300;

/// How long a run may go without output: past it Zero stops it (Runs::stop_gently). A run still printing goes on.
pub const RUN_LIMIT: Duration = Duration::from_secs(30 * 60);
/// The most an agent's `--expect` raises it to, and for a run without a card.
const RUN_LIMIT_MOST: Duration = Duration::from_secs(24 * 3600);
const RUN_LIMIT_UNSEEN: Duration = Duration::from_secs(4 * 3600);
/// How long each signal that stops a run at its limit waits before the next.
pub const RUN_GRACE: Duration = Duration::from_secs(10);

/// A run's limit: Zero's own (`own`), raised to what its agent expects (`--expect`), never past a day, nor past 4 hours
/// for one without a card, which no one approved.
fn run_limit(own: Duration, ask: &Ask) -> Duration {
    let most = if ask.approved_by.is_some() { RUN_LIMIT_UNSEEN } else { RUN_LIMIT_MOST };
    ask.expect.map(Duration::from_secs).unwrap_or(own).max(own).min(most.max(own))
}

/// For approve and run every option after the first declines; a permission
/// declines only with a "Deny" option.
fn declines(ask: &Ask, index: usize) -> bool {
    match ask.kind {
        AskKind::Permission => ask.options.get(index).is_some_and(|o| o.starts_with("Deny")),
        AskKind::Run | AskKind::Approve => index >= 1,
        _ => false,
    }
}

fn identity(asks: &[Ask], name: &str) -> Option<AgentIdentity> {
    asks.iter().rev().find(|a| a.agent.name == name).map(|a| a.agent.clone())
}

/// The name Zero knows an agent by: its own, or that of the agent on the same runtime reference.
fn resolve(asks: &[Ask], agent: &AgentIdentity) -> String {
    if identity(asks, &agent.name).is_some() {
        return agent.name.clone();
    }
    if let Some(reference) = &agent.reference
        && let Some(owner) = asks.iter().rev().find(|a| a.agent.reference.as_ref() == Some(reference))
    {
        return owner.agent.name.clone();
    }
    agent.name.clone()
}

/// Claude Code's own slash commands, whose pickers live in its terminal.
fn is_slash_command(message: &str) -> bool {
    const BUILT_IN: [&str; 26] = [
        "add-dir",
        "agents",
        "clear",
        "compact",
        "config",
        "context",
        "cost",
        "doctor",
        "effort",
        "export",
        "help",
        "hooks",
        "init",
        "login",
        "logout",
        "mcp",
        "memory",
        "model",
        "permissions",
        "plugin",
        "resume",
        "review",
        "rewind",
        "status",
        "usage",
        "vim",
    ];
    message.strip_prefix('/').and_then(|rest| rest.split_whitespace().next()).is_some_and(|word| BUILT_IN.contains(&word))
}

/// Where Zero keeps attachments (pasted images, an ask's pictures): beside the inbox's log, as the app has them; else (a
/// test's inbox) a temporary folder.
fn attachments_dir(log: Option<&Path>) -> PathBuf {
    log.and_then(Path::parent)
        .map(|dir| dir.join("attachments"))
        .unwrap_or_else(|| std::env::temp_dir().join(format!("zero-attachments-{}", std::process::id())))
}

/// Where detached runs keep their files: beside the inbox's log, else (an inbox with none, a test's) a temporary folder.
fn runs_dir(log: Option<&Path>) -> PathBuf {
    log.and_then(Path::parent)
        .map(|dir| dir.join("runs"))
        .unwrap_or_else(|| std::env::temp_dir().join(format!("zero-runs-{}", std::process::id())))
}

/// What a file holds past `offset`, and the offset moved past it.
fn read_from(path: &Path, offset: &mut u64) -> Vec<u8> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else { return vec![] };
    if file.seek(SeekFrom::Start(*offset)).is_err() {
        return vec![];
    }
    let mut bytes = vec![];
    let _ = file.read_to_end(&mut bytes);
    *offset += bytes.len() as u64;
    bytes
}

/// Which asks the inbox keeps, at start and every minute after: what isn't final, the last day, each agent's latest
/// (its dot) unless that's its "Closed" (every archived task's last word), and every `security` note. The log keeps everything; neither zerod nor
/// the apps following it hold days of notes.
fn window(asks: &[Ask], now: Time) -> Vec<bool> {
    let cutoff = now.0 - 86400;
    let latest: HashMap<&str, &str> = asks.iter().map(|a| (a.agent.name.as_str(), a.id.as_str())).collect();
    asks.iter()
        .map(|ask| {
            let recent = ask.answered_at.unwrap_or(ask.created_at).0 > cutoff;
            let its_latest = latest.get(ask.agent.name.as_str()) == Some(&ask.id.as_str()) && ask.status.as_deref() != Some("closed");
            // Zero's word of a change to who reaches this machine stays until it is dismissed.
            !ask.state.is_final() || recent || its_latest || ask.security
        })
        .collect()
}
