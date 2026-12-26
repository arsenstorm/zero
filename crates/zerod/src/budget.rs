//! A memory budget for Zero's tasks on one machine, and the machine its heavy work goes to instead (the user,
//! 2026-12-23: a linked M1 held 31.9 GB in its tasks' browsers, workerd and node). Both are the user's, set for any
//! machine from any linked one, and kept in the shared state (shared.rs) as `machine/<short id>/limits`.
//!
//! What's measured is what uses.rs counts (each task's CLI, its MCP servers and its commands, with all they started)
//! and the task's `zero server` processes. Over the budget, the tasks using the most are told, once per crossing, with
//! their largest process trees. Over it while memory is short too (memory.rs, the Memory is short card's test), the
//! largest command or server a task started is stopped, its task told first: never a CLI, an MCP server or zerod. One
//! stop at a time: the next only from a fresh sample still over and short.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::server::Zerod;

const GB: u64 = 1 << 30;
const EVERY: Duration = Duration::from_secs(5);
/// A crossing ends only below this share of the budget (tenths), so a total on the line isn't told every few samples.
// ponytail: a fixed 90%; a margin by size if small budgets flap.
const REARM: u64 = 9;
/// The largest trees named to a task.
const NAMED: usize = 3;
/// Smaller trees are never stopped: with the CLIs alone over the budget, a task's `ls` or `zero wait` is no help.
// ponytail: a fixed floor; a share of the budget if budgets get small.
const WORTH_STOPPING: u64 = 256 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cli,
    Mcp,
    Command,
    Server,
}

/// A process and all it started, as one: a task's CLI alone, or one of its children with theirs, or a server of its.
#[derive(Clone, Debug)]
pub struct Tree {
    pub task: String,
    pub kind: Kind,
    pub name: String,
    pub memory: u64,
    /// How the measure finds it again to stop it.
    pub id: String,
}

impl Tree {
    fn stoppable(&self) -> bool {
        matches!(self.kind, Kind::Command | Kind::Server)
    }
}

#[derive(Debug)]
pub struct Told {
    pub task: String,
    pub words: String,
}

#[derive(Debug)]
pub struct Stopping {
    pub task: String,
    pub tree: Tree,
    /// For its agent, before the stop.
    pub words: String,
    /// For the user, in the task's conversation and on the Memory is short card.
    pub notice: String,
}

#[derive(Debug, Default)]
pub struct Acts {
    pub tell: Vec<Told>,
    pub stop: Option<Stopping>,
}

/// Whether the tasks were told of this crossing.
#[derive(Default)]
pub struct Budget {
    told: bool,
}

impl Budget {
    /// What one sample calls for: `limit` the budget, `heavy_on` the machine heavy work goes to by name, `short`
    /// whether memory is short now (read only once over the budget).
    pub fn judge(&mut self, limit: u64, trees: &[Tree], heavy_on: Option<&str>, short: impl FnOnce() -> bool) -> Acts {
        let total: u64 = trees.iter().map(|t| t.memory).sum();
        if total.saturating_mul(10) < limit.saturating_mul(REARM) {
            self.told = false;
        }
        if total <= limit {
            return Acts::default();
        }
        let of = format!("{} of {}", size(total), size(limit));
        let mut acts = Acts::default();
        if !self.told {
            self.told = true;
            let mut tasks: BTreeMap<&str, u64> = BTreeMap::new();
            trees.iter().for_each(|t| *tasks.entry(&t.task).or_default() += t.memory);
            let mut tasks: Vec<(&str, u64)> = tasks.into_iter().collect();
            tasks.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
            let (excess, mut covered) = (total - limit, 0);
            for (task, own) in tasks {
                if covered >= excess {
                    break;
                }
                covered += own;
                acts.tell.push(Told { task: task.into(), words: tell(task, own, &of, trees, heavy_on) });
            }
        }
        if short()
            && let Some(tree) = trees.iter().filter(|t| t.stoppable() && t.memory >= WORTH_STOPPING).max_by_key(|t| t.memory)
        {
            let what = format!("`{}` ({})", tree.name, size(tree.memory));
            let why = format!("memory is short on this machine, and Zero's tasks use {of}, the most the user lets them use here");
            let after = match heavy_on {
                Some(machine) => format!("Run it on {machine} instead: {}.", spawn_on(machine)),
                None => "Don't start it again here until memory frees up.".into(),
            };
            acts.stop = Some(Stopping {
                task: tree.task.clone(),
                tree: tree.clone(),
                words: format!("Zero stopped {what}: {why}. {after}"),
                notice: format!("Zero stopped {what} for this task: {why}."),
            });
        }
        acts
    }
}

fn tell(task: &str, own: u64, of: &str, trees: &[Tree], heavy_on: Option<&str>) -> String {
    let mut largest: Vec<&Tree> = trees.iter().filter(|t| t.task == task && t.stoppable()).collect();
    largest.sort_by_key(|t| std::cmp::Reverse(t.memory));
    let named: Vec<String> = largest.iter().take(NAMED).map(|t| format!("`{}` {}", t.name, size(t.memory))).collect();
    let named = if named.is_empty() { String::new() } else { format!("; the largest: {}", named.join(", ")) };
    let advice = match heavy_on {
        Some(machine) => format!(
            "Stop what you no longer need, and run browsers, test suites, builds and dev servers on {machine} instead: {}.",
            spawn_on(machine)
        ),
        None => "Stop what you no longer need, and run heavy work one piece at a time.".into(),
    };
    format!("Zero's tasks on this machine use {of}, the most the user lets them use here. Yours use {}{named}. {advice}", size(own))
}

fn spawn_on(machine: &str) -> String {
    format!("`zero spawn --on \"{machine}\"` starts a worker there")
}

/// "9.5 GB", "512 MB".
fn size(bytes: u64) -> String {
    if bytes >= GB { format!("{:.1} GB", bytes as f64 / GB as f64) } else { format!("{} MB", bytes >> 20) }
}

// The settings.

/// A machine's limits, as the shared state keeps them: its device key, then what the user set.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub device: String,
    pub memory_budget: Option<u64>,
    /// The device key of the machine its heavy work goes to.
    pub heavy_work_on: Option<String>,
    /// How long a dev server goes unused before it sleeps (daemon/servers.rs): none, 15 minutes; 0, never.
    #[serde(default)]
    pub server_idle_minutes: Option<u64>,
}

fn key(device: &str) -> String {
    format!("machine/{}/limits", crate::federation::short(device))
}

fn own_device(zerod: &Zerod) -> Option<String> {
    zerod.integrations.tunnel.key().map(|key| crate::images::base64(&key.public()))
}

/// This machine's limits: none set, or no tunnel key yet, none.
pub fn limits(zerod: &Zerod) -> Limits {
    let Some(device) = own_device(zerod) else { return Limits::default() };
    zerod.daemon.shared.get(&key(&device)).and_then(|v| serde_json::from_value(v).ok()).unwrap_or(Limits { device, ..Default::default() })
}

pub fn op(zerod: &Zerod, op: &str, args: &Value) -> Result<Value, String> {
    match op {
        // This machine's own first, always, marked `me` (a browser can't learn its key), then each other set.
        "machineLimits" => {
            let own = own_device(zerod).map(|_| limits(zerod));
            let device = own.as_ref().map(|own| json!(own.device));
            let all = zerod.daemon.shared.under("machine/").into_iter().filter(|(k, _, _)| k.ends_with("/limits"));
            let others = all.map(|(_, value, _)| value).filter(|v| device.as_ref() != Some(&v["device"]));
            let own = own.map(|own| {
                let mut own = json!(own);
                own["me"] = json!(true);
                own
            });
            Ok(json!(own.into_iter().chain(others).collect::<Vec<_>>()))
        }
        "setMachineLimits" => set(zerod, args),
        other => Err(format!("Unknown op {other}")),
    }
}

/// The user's change to one machine's limits (this one unless `machine` names a linked Mac by its key): each field
/// given is set, null clears it, one left out stays.
fn set(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let own = own_device(zerod).ok_or("This machine has no tunnel key yet")?;
    let device = match args["machine"].as_str().filter(|m| !m.is_empty() && **m != own) {
        Some(other) => crate::moving::machine(zerod, other)?.key,
        None => own,
    };
    let mut limits: Limits = zerod.daemon.shared.get(&key(&device)).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    limits.device = device.clone();
    if let Some(budget) = args.get("memoryBudget") {
        limits.memory_budget = match budget {
            Value::Null => None,
            budget => Some(budget.as_u64().filter(|b| *b >= GB).ok_or("A memory budget is at least 1 GB, in bytes")?),
        };
    }
    if let Some(minutes) = args.get("serverIdleMinutes") {
        limits.server_idle_minutes = match minutes {
            Value::Null => None,
            minutes => Some(minutes.as_u64().ok_or("A server's idle time is in whole minutes (0: never)")?),
        };
    }
    if let Some(on) = args.get("heavyWorkOn") {
        let own = own_device(zerod);
        let on = match on.as_str().filter(|on| !on.is_empty()) {
            None => None,
            Some(on) if own.as_deref() == Some(on) || on.eq_ignore_ascii_case(&crate::server::own_name(zerod)) => own,
            Some(on) => Some(crate::moving::machine(zerod, on)?.key),
        };
        if on.as_deref().is_some_and(|on| crate::federation::short(on) == crate::federation::short(&device)) {
            return Err("Heavy work goes to another machine than its own".into());
        }
        limits.heavy_work_on = on;
    }
    zerod.daemon.shared.write(&key(&device), Some(json!(limits)))?;
    Ok(json!(limits))
}

// Watching.

/// The last stop, for the Memory is short card: when (ms) and what.
static STOPPED: Mutex<Option<(i64, String)>> = Mutex::new(None);

/// The Memory is short card's `memory` (memory.rs), with what Zero stopped for the budget lately (`stopped`).
pub fn shortage() -> Value {
    let Some(shortage) = crate::memory::shortage() else { return Value::Null };
    let mut said = json!(shortage);
    said["stopped"] = last_stop().unwrap_or(Value::Null);
    said
}

/// What Zero stopped in the last ten minutes.
fn last_stop() -> Option<Value> {
    let stopped = STOPPED.lock().unwrap();
    let (at, text) = stopped.as_ref().filter(|(at, _)| crate::now_ms() - at < 10 * 60 * 1000)?;
    Some(json!({"at": at, "text": text}))
}

/// Every few seconds: tasks told where their heavy work goes (adapter.rs), servers' idle time set (daemon/servers.rs),
/// on Linux each task's processes in its cgroup under the budget (cgroup.rs, `own`: the user's own zerod alone, as a
/// test's would move whatever runs it), and, with a budget set, the budget kept.
pub async fn follow(zerod: Zerod, own: bool) {
    let mut budget = Budget::default();
    let mut tick = tokio::time::interval(EVERY);
    let (mut groups, mut why_not) = (None, None);
    let mut limited = None;
    loop {
        tick.tick().await;
        // Tried each round until made: said once for each reason it can't be.
        if groups.is_none() && own && cfg!(target_os = "linux") {
            match crate::cgroup::Groups::open() {
                Ok(made) => groups = Some(made),
                Err(why) if why_not.as_ref() != Some(&why) => {
                    eprintln!("zerod: tasks run without memory groups: {why}");
                    why_not = Some(why);
                }
                Err(_) => {}
            }
        }
        let limits = limits(&zerod);
        let heavy_on = limits.heavy_work_on.as_deref().and_then(|on| crate::moving::machine(&zerod, on).ok()).map(|d| d.name);
        crate::adapter::set_heavy_work_on(heavy_on.clone());
        crate::daemon::Daemon::set_server_idle_minutes(limits.server_idle_minutes);
        let roots: Vec<(String, i32)> = zerod.daemon.sessions().iter().filter_map(|s| Some((s.id(), s.pid()?))).collect();
        let servers: Vec<(String, String, i32)> = (zerod.daemon.servers(None).into_iter())
            .filter(|s| s.pid != 0 && zerod.daemon.servers.alive(s))
            .map(|s| (s.task, s.name, s.pid as i32))
            .collect();
        if let Some(groups) = &groups {
            if limited != Some(limits.memory_budget) {
                groups.limit(limits.memory_budget);
                limited = Some(limits.memory_budget);
            }
            place(&zerod, groups, &roots, &servers);
        }
        let Some(limit) = limits.memory_budget else { continue };
        let (trees, stops) = measure(&roots, &servers);
        let acts = budget.judge(limit, &trees, heavy_on.as_deref(), || crate::memory::shortage().is_some());
        // A parked task is never woken for it (a CLI started is more memory): a server of its is stopped untold.
        let running = |task: &str| zerod.daemon.session(task).ok().and_then(|s| s.pid()).is_some();
        for told in acts.tell.iter().filter(|t| running(&t.task)) {
            zerod.daemon.tell_now(&told.task, &told.words);
        }
        let Some(stopping) = acts.stop else { continue };
        if running(&stopping.task) {
            zerod.daemon.tell_now(&stopping.task, &stopping.words);
        }
        zerod.daemon.notice(&stopping.task, &stopping.notice);
        *STOPPED.lock().unwrap() = Some((crate::now_ms(), stopping.notice.clone()));
        // Done before the next sample: one stop at a time.
        let stopped = match stops.get(&stopping.tree.id) {
            Some(How::Process(thing)) => crate::left::stop(thing).await,
            Some(How::Server(name)) => zerod.daemon.stop_server(&stopping.task, name, false).await,
            None => Ok(()),
        };
        if let Err(why) = stopped {
            eprintln!("zerod: couldn't stop {} for the memory budget: {why}", stopping.tree.name);
        }
    }
}

/// Each task's processes into its group: its CLI's tree (its sandbox's, on Linux) and its servers'. What they start
/// later is born there.
fn place(zerod: &Zerod, groups: &crate::cgroup::Groups, roots: &[(String, i32)], servers: &[(String, String, i32)]) {
    let mut pids: BTreeMap<&str, Vec<i32>> = BTreeMap::new();
    let all = roots.iter().map(|(task, pid)| (task, *pid)).chain(servers.iter().map(|(task, _, pid)| (task, *pid)));
    for (task, root) in all {
        let (into, mut stack) = (pids.entry(task.as_str()).or_default(), vec![root]);
        while let Some(pid) = stack.pop() {
            into.push(pid);
            stack.extend(crate::uses::children(pid));
        }
    }
    for (task, pids) in &pids {
        groups.place(task, pids);
    }
    // What a zerod before this fix left: views whose outer bwrap ended without them (a stop, the CLI exiting), each
    // still holding its agent or dev servers, re-parented to systemd and out of every task's sight (compute,
    // 2026-12-25). Their first process ended, the kernel ends the rest of each.
    let zerod_pid = std::process::id() as i32;
    for (task, members) in groups.members() {
        let known = pids.get(task.as_str()).map(Vec::as_slice).unwrap_or_default();
        let info = |pid| crate::uses::info(pid).map(|i| (i.name().to_string(), i.ppid as i32));
        for pid in strays(&members, known, info, |pid| crate::peer::descends_from(pid, zerod_pid)) {
            eprintln!("zerod: ended a sandbox of task {task} that nothing of zerod's held (pid {pid})");
            crate::sys::kill(pid, crate::sys::SIGKILL);
        }
    }
    let live: Vec<String> = zerod.daemon.list().into_iter().map(|c| c.id).collect();
    groups.sweep(&live.iter().map(String::as_str).collect::<Vec<_>>());
}

/// The views in a task's group (`members`) that nothing zerod holds for the task is under: a bwrap neither in a tree
/// zerod placed (`known`), nor a child of one (started since they were read), nor under zerod itself (an agent handed
/// over and not yet attached, a server's). `info`: a process's name and parent.
pub fn strays(members: &[i32], known: &[i32], info: impl Fn(i32) -> Option<(String, i32)>, ours: impl Fn(i32) -> bool) -> Vec<i32> {
    (members.iter().copied())
        .filter(|pid| !known.contains(pid))
        .filter(|pid| info(*pid).is_some_and(|(name, parent)| name == "bwrap" && !known.contains(&parent)))
        .filter(|pid| !ours(*pid))
        .collect()
}

/// How a tree is stopped: a process and what it started (left.rs), or a server by its name, through its supervisor.
pub enum How {
    Process(crate::left::Thing),
    Server(String),
}

/// A task's CLI and what its commands left behind, under its sandbox. On Linux a sandboxed task's process is `zerod
/// sandbox`, whose only child is bwrap, whose only child, bwrap too, is the sandbox's first process (bwrap.rs, --unshare-pid): it runs the CLI, its first
/// child, and takes on the orphans of the CLI's commands. Not sandboxed, the task's process is its CLI. Without this,
/// the inner bwrap was taken for an MCP server holding the whole task (compute, 2026-12-24): nothing to stop.
pub fn cli_under(
    root: i32, name: impl Fn(i32) -> Option<String>, children: impl Fn(i32) -> Vec<i32>, started: impl Fn(i32) -> u64,
) -> (i32, Vec<i32>) {
    let bwrap = |pid| name(pid).as_deref() == Some("bwrap");
    // `zerod sandbox`, which stays as the outer bwrap's parent (bwrap.rs `supervise`).
    if !bwrap(root) && name(root).as_deref() != Some("zerod") {
        return (root, vec![]);
    }
    let mut top = root;
    while let [only] = *children(top).as_slice()
        && bwrap(only)
    {
        top = only;
    }
    let mut under = children(top);
    under.sort_by_key(|pid| (started(*pid), *pid));
    let Some((&cli, left)) = under.split_first() else { return (root, vec![]) };
    let mut left = left.to_vec();
    left.sort_unstable();
    (cli, left)
}

/// Each running task's trees now (`roots`: each task's CLI pid; `servers`: each server's task, name and pid), and how
/// to stop those it may.
pub fn measure(roots: &[(String, i32)], servers: &[(String, String, i32)]) -> (Vec<Tree>, HashMap<String, How>) {
    let (mut trees, mut stops) = (vec![], HashMap::new());
    let finder = crate::left::Finder::default();
    let mut cpu = HashMap::new();
    let name = |pid| crate::uses::info(pid).map(|i| i.name().to_string());
    let started = |pid| crate::uses::info(pid).map_or(0, |i| i.start_sec);
    for (task, root) in roots {
        let task = task.clone();
        let (pid, left) = cli_under(*root, name, crate::uses::children, started);
        let Some(cli) = crate::uses::info(pid) else { continue };
        let own = crate::uses::rusage(pid).map_or(0, |(_, memory)| memory);
        trees.push(Tree { task: task.clone(), kind: Kind::Cli, name: cli.name().into(), memory: own, id: format!("cli-{pid}") });
        for child in crate::uses::children(pid) {
            let Some(thing) = finder.thing(child, cli.pgid, None, &mut cpu) else { continue };
            let kind = match crate::uses::kind_of(child, cli.start_sec) {
                crate::uses::Kind::Command => Kind::Command,
                _ => Kind::Mcp,
            };
            trees.push(Tree { task: task.clone(), kind, name: thing.name.clone(), memory: thing.memory, id: thing.id.clone() });
            stops.insert(thing.id.clone(), How::Process(thing));
        }
        // What its commands left behind (a test run's browser), the sandbox's to hold now: the task's to stop.
        for orphan in left {
            let Some(thing) = finder.thing(orphan, cli.pgid, None, &mut cpu) else { continue };
            trees.push(Tree {
                task: task.clone(),
                kind: Kind::Command,
                name: thing.name.clone(),
                memory: thing.memory,
                id: thing.id.clone(),
            });
            stops.insert(thing.id.clone(), How::Process(thing));
        }
    }
    for (task, server, pid) in servers {
        let Some(thing) = finder.thing(*pid, 0, None, &mut cpu) else { continue };
        let id = format!("server-{task}-{server}");
        let name = format!("{} (server {server})", thing.name);
        trees.push(Tree { task: task.clone(), kind: Kind::Server, name, memory: thing.memory, id: id.clone() });
        stops.insert(id, How::Server(server.clone()));
    }
    (trees, stops)
}
