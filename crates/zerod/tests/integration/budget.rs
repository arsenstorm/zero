//! A memory budget for Zero's tasks on a machine (budget.rs): over it, the tasks using the most are told, once per
//! crossing; over it while memory is short too, the largest process tree a task started is stopped, one at a time.
//! And where heavy work goes instead. The memory numbers here are made up: the judge never reads the kernel.

use serde_json::json;
use zerod::budget::{Budget, Kind, Tree};

use crate::federation::{mac, pair, plug};
use crate::tunnel::call;

const GB: u64 = 1 << 30;
const MB: u64 = 1 << 20;

fn tree(task: &str, kind: Kind, name: &str, memory: u64) -> Tree {
    Tree { task: task.into(), kind, name: name.into(), memory, id: format!("{task}-{name}") }
}

/// A task: its CLI, an MCP server, and the commands it runs.
fn task(id: &str, cli: u64, mcp: u64, commands: &[(&str, u64)]) -> Vec<Tree> {
    let mut trees = vec![tree(id, Kind::Cli, "claude", cli), tree(id, Kind::Mcp, "playwright-mcp", mcp)];
    trees.extend(commands.iter().map(|(name, memory)| tree(id, Kind::Command, name, *memory)));
    trees
}

#[test]
fn under_the_budget_nothing_is_said_and_memory_is_not_read() {
    let mut budget = Budget::default();
    let trees = task("a", GB, GB, &[("npm test", GB)]);
    let acts = budget.judge(8 * GB, &trees, None, || panic!("memory read while under the budget"));
    assert!(acts.tell.is_empty() && acts.stop.is_none());
}

#[test]
fn over_the_budget_the_task_using_most_is_told_once_per_crossing() {
    let mut budget = Budget::default();
    let heavy = [task("a", GB, GB, &[("npx playwright test", 6 * GB), ("tsc --watch", 512 * MB)]), task("b", GB, 0, &[])].concat();
    let acts = budget.judge(8 * GB, &heavy, None, || false);
    assert_eq!(acts.tell.len(), 1, "{:?}", acts.tell);
    let told = &acts.tell[0];
    assert_eq!(told.task, "a");
    assert!(told.words.contains("9.5 GB of 8.0 GB"), "{}", told.words);
    assert!(told.words.contains("`npx playwright test` 6.0 GB, `tsc --watch` 512 MB"), "its largest trees first: {}", told.words);
    assert!(!told.words.contains("claude"), "its CLI isn't one to stop: {}", told.words);
    assert!(acts.stop.is_none(), "memory isn't short: nothing stopped");

    assert!(budget.judge(8 * GB, &heavy, None, || false).tell.is_empty(), "still over: told already");
    // Back just under: not re-armed (a total on the line would tell every few samples).
    let under = [task("a", GB, GB, &[("npx playwright test", 5 * GB)]), task("b", GB, 0, &[])].concat();
    budget.judge(8 * GB, &under, None, || false);
    assert!(budget.judge(8 * GB, &heavy, None, || false).tell.is_empty(), "8.0 of 8 GB is inside the margin: no new crossing");
    let well_under = task("a", GB, GB, &[]);
    budget.judge(8 * GB, &well_under, None, || false);
    assert_eq!(budget.judge(8 * GB, &heavy, None, || false).tell.len(), 1, "well under, then over: a new crossing");
}

#[test]
fn enough_tasks_are_told_to_cover_the_excess() {
    let mut budget = Budget::default();
    let trees =
        [task("a", GB, 0, &[("next build", 4 * GB)]), task("b", GB, 0, &[("vitest", 3 * GB)]), task("c", GB, 0, &[("node", 2 * GB)])]
            .concat();
    // 12 GB of 4: 8 over. a (5) and b (4) cover it; c isn't told.
    let told: Vec<String> = budget.judge(4 * GB, &trees, None, || false).tell.into_iter().map(|t| t.task).collect();
    assert_eq!(told, ["a", "b"]);
}

#[test]
fn over_and_short_the_largest_command_or_server_is_stopped_never_a_cli_or_mcp_server() {
    let mut budget = Budget::default();
    let trees = [
        task("a", 3 * GB, 5 * GB, &[("npx playwright test", 4 * GB)]),
        vec![tree("b", Kind::Cli, "codex", GB), tree("b", Kind::Server, "workerd (server web)", 2 * GB)],
    ]
    .concat();
    let acts = budget.judge(8 * GB, &trees, Some("compute"), || true);
    let stop = acts.stop.expect("memory short and over: a stop");
    assert_eq!((stop.task.as_str(), stop.tree.name.as_str()), ("a", "npx playwright test"), "the largest it may stop");
    assert!(stop.words.contains("Zero stopped `npx playwright test` (4.0 GB)"), "{}", stop.words);
    assert!(stop.words.contains("zero spawn --on \"compute\""), "where heavy work goes: {}", stop.words);
    assert!(stop.notice.contains("npx playwright test") && stop.notice.contains("15.0 GB of 8.0 GB"), "{}", stop.notice);
    assert!(acts.tell.iter().any(|t| t.task == "a" && t.words.contains("compute")), "told first, naming compute: {:?}", acts.tell);

    // The next sample, still over and short: the next largest, once the last stop is done.
    let after: Vec<Tree> = trees.iter().filter(|t| t.name != "npx playwright test").cloned().collect();
    let next = budget.judge(8 * GB, &after, Some("compute"), || true);
    assert_eq!(next.stop.map(|s| s.tree.name), Some("workerd (server web)".into()));
    assert!(next.tell.is_empty(), "told once per crossing");
}

#[test]
fn nothing_a_task_may_stop_nothing_is_stopped() {
    let mut budget = Budget::default();
    let acts = budget.judge(GB, &task("a", 2 * GB, 2 * GB, &[]), None, || true);
    assert!(acts.stop.is_none());
    assert_eq!(acts.tell.len(), 1);
    assert!(acts.tell[0].words.contains("Stop what you no longer need"), "{}", acts.tell[0].words);
}

/// Set from one machine's page for another: kept in the shared state, so the other has it once they link.
#[tokio::test]
async fn a_machines_limits_are_set_from_another_and_reach_it() {
    let (compute, m1) = (mac("budget-compute").await, mac("budget-m1").await);
    pair(&compute, &m1);
    let set = json!({"op": "setMachineLimits", "args": {"machine": m1.device(), "memoryBudget": 8 * GB, "heavyWorkOn": compute.device()}});
    call(&compute.socket, set).await.unwrap();
    let _link = plug(&compute, &m1);
    let limits = || async {
        let all = call(&m1.socket, json!({"op": "machineLimits"})).await.unwrap();
        all.as_array().unwrap().iter().find(|l| l["device"] == json!(m1.device()) && !l["memoryBudget"].is_null()).cloned()
    };
    let mut seen = None;
    for _ in 0..500 {
        seen = limits().await;
        if seen.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let seen = seen.expect("M1 has its limits");
    assert_eq!((seen["memoryBudget"].as_u64(), seen["heavyWorkOn"].as_str()), (Some(8 * GB), Some(compute.device().as_str())));
    assert_eq!(zerod::budget::limits(&m1.zerod).memory_budget, Some(8 * GB), "M1 reads its own");

    let to_itself = json!({"op": "setMachineLimits", "args": {"machine": m1.device(), "heavyWorkOn": m1.device()}});
    assert!(call(&compute.socket, to_itself).await.is_err(), "heavy work never goes to the machine it's sent from");
    let too_small = json!({"op": "setMachineLimits", "args": {"memoryBudget": 100 * MB}});
    assert!(call(&compute.socket, too_small).await.is_err(), "under 1 GB stops everything");
    call(&compute.socket, json!({"op": "setMachineLimits", "args": {"machine": m1.device(), "memoryBudget": null}})).await.unwrap();
    let cleared = call(&compute.socket, json!({"op": "machineLimits"})).await.unwrap();
    let row = cleared.as_array().unwrap().iter().find(|l| l["device"] == json!(m1.device())).cloned().unwrap();
    assert!(row["memoryBudget"].is_null() && row["heavyWorkOn"] == json!(compute.device()), "only what's given changes: {row}");
}

#[test]
fn a_small_tree_is_never_stopped() {
    let mut budget = Budget::default();
    // The CLIs alone over the budget: a task's `ls` frees nothing worth its stop.
    let trees = [task("a", 5 * GB, 2 * GB, &[("ls", 4 * MB)]), task("b", 3 * GB, 0, &[("zero wait 01a2", 20 * MB)])].concat();
    assert!(budget.judge(8 * GB, &trees, None, || true).stop.is_none());
}

/// The page sets it as it sets Settings (`configure`): a browser's, never a phone's, a linked Mac's or the extension's.
#[test]
fn the_page_sets_limits_as_it_sets_settings() {
    use zerod::devices::{Kind, Level, grants_on};
    for kind in [Kind::Browser, Kind::Phone, Kind::Mac, Kind::Extension] {
        assert_eq!(grants_on(kind, Level::Work, "setMachineLimits"), grants_on(kind, Level::Work, "configure"), "{kind:?}");
        assert!(grants_on(kind, Level::Work, "machineLimits") || kind == Kind::Extension, "{kind:?} reads them");
    }
}

/// Real processes: a stand-in CLI with a command under it (a shell, as CLIs run commands). The command is measured
/// and stopped; the CLI stays.
#[tokio::test]
async fn a_tasks_command_is_measured_and_stopped_its_cli_kept() {
    use std::os::unix::process::CommandExt;
    let cli = std::process::Command::new("/bin/sh").args(["-c", "sh -c 'sleep 60; true' & wait"]).process_group(0).spawn().unwrap();
    let root = cli.id() as i32;
    struct Reap(std::process::Child);
    impl Drop for Reap {
        fn drop(&mut self) {
            unsafe { libc::kill(-(self.0.id() as i32), libc::SIGKILL) };
            let _ = self.0.wait();
        }
    }
    let _reap = Reap(cli);
    let mut found = None;
    for _ in 0..100 {
        let (trees, stops) = zerod::budget::measure(&[("t".into(), root)], &[]);
        if let Some(command) = trees.iter().find(|t| t.kind == Kind::Command && t.name.contains("sleep 60")) {
            assert!(trees.iter().any(|t| t.kind == Kind::Cli && t.task == "t"), "{trees:?}");
            assert!(command.memory > 0, "{command:?}");
            found = stops.into_iter().find(|(id, _)| *id == command.id).map(|(_, how)| how);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let Some(zerod::budget::How::Process(thing)) = found else { panic!("the command wasn't measured") };
    let child = thing.pid().unwrap();
    zerod::left::stop(&thing).await.unwrap();
    let alive = |pid: i32| unsafe { libc::kill(pid, 0) } == 0;
    for _ in 0..100 {
        if !alive(child) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(!alive(child), "the command was stopped");
    assert!(alive(root), "its CLI was kept");
}

#[tokio::test]
async fn heavy_work_never_goes_to_the_machine_itself_by_any_name() {
    let one = mac("budget-self").await;
    let by_name = zerod::server::own_name(&one.zerod);
    let set = json!({"op": "setMachineLimits", "args": {"heavyWorkOn": by_name}});
    assert!(call(&one.socket, set).await.is_err(), "by its name too");
}

/// A browser can't learn this machine's own key: its entry is always there, marked `me`, with nulls when nothing is
/// set. Another machine's entry isn't marked.
#[tokio::test]
async fn this_machines_own_limits_are_listed_first_and_marked_me() {
    let (here, other) = (mac("budget-me").await, mac("budget-me-other").await);
    pair(&here, &other);
    let listed = call(&here.socket, json!({"op": "machineLimits"})).await.unwrap();
    assert_eq!(
        listed,
        json!([{"device": here.device(), "me": true, "memoryBudget": null, "heavyWorkOn": null, "serverIdleMinutes": null}]),
        "nothing set yet"
    );

    let set = json!({"op": "setMachineLimits", "args": {"machine": other.device(), "memoryBudget": 8 * GB}});
    call(&here.socket, set).await.unwrap();
    call(&here.socket, json!({"op": "setMachineLimits", "args": {"heavyWorkOn": other.device()}})).await.unwrap();
    let listed = call(&here.socket, json!({"op": "machineLimits"})).await.unwrap();
    let rows = listed.as_array().unwrap();
    assert_eq!(rows.len(), 2, "{listed}");
    assert_eq!(
        rows[0],
        json!({"device": here.device(), "me": true, "memoryBudget": null, "heavyWorkOn": other.device(), "serverIdleMinutes": null}),
        "{listed}"
    );
    assert_eq!(rows[1]["device"], json!(other.device()));
    assert!(rows[1]["me"] != json!(true), "another machine's isn't marked: {listed}");
}

#[tokio::test]
async fn a_machines_server_idle_time_is_set_with_its_limits() {
    let one = mac("budget-idle").await;
    let set = |minutes: serde_json::Value| json!({"op": "setMachineLimits", "args": {"serverIdleMinutes": minutes}});
    assert!(zerod::budget::limits(&one.zerod).server_idle_minutes.is_none(), "unset: the default");
    call(&one.socket, set(json!(30))).await.unwrap();
    assert_eq!(zerod::budget::limits(&one.zerod).server_idle_minutes, Some(30));
    call(&one.socket, set(json!(0))).await.unwrap();
    assert_eq!(zerod::budget::limits(&one.zerod).server_idle_minutes, Some(0), "0: never");
    assert!(call(&one.socket, set(json!("soon"))).await.is_err(), "minutes, as a number");
    call(&one.socket, set(json!(null))).await.unwrap();
    assert!(zerod::budget::limits(&one.zerod).server_idle_minutes.is_none());
}

/// On Linux a sandboxed task's process is bwrap, whose child (the sandbox's first process, bwrap too) runs the CLI and
/// takes on what its commands left behind. The CLI is found under both and kept; what was left is the task's to stop.
#[test]
fn a_sandboxed_tasks_cli_is_found_under_its_bwraps() {
    use std::collections::HashMap;
    // compute, 2026-12-24: zerod, bwrap, bwrap, claude, and Chrome's crash handlers a Playwright run left.
    // From 2026-12-26, `zerod sandbox` (9) stays to supervise the outer bwrap.
    let names =
        HashMap::from([(9, "zerod"), (10, "bwrap"), (11, "bwrap"), (12, "claude"), (13, "chrome_crashpad"), (14, "chrome_crashpad")]);
    let children = HashMap::from([(9, vec![10]), (10, vec![11]), (11, vec![14, 12, 13])]);
    let started = HashMap::from([(10, 100), (11, 100), (12, 100), (13, 5000), (14, 5001)]);
    let under = |root| {
        zerod::budget::cli_under(
            root,
            |pid| names.get(&pid).map(|n| n.to_string()),
            |pid| children.get(&pid).cloned().unwrap_or_default(),
            |pid| started.get(&pid).copied().unwrap_or(0),
        )
    };
    assert_eq!(under(10), (12, vec![13, 14]), "the CLI, then what was left");
    assert_eq!(under(9), (12, vec![13, 14]), "under the sandbox's supervisor too");
    assert_eq!(under(12), (12, vec![]), "no sandbox (macOS, Full access): its process is its CLI");
}

/// A view a zerod before 2026-12-26 left in a task's group (its outer bwrap ended, the view re-parented to systemd) is
/// ended; one zerod holds, a child of one started since, a process of the task's that isn't a view, or a view under
/// zerod (handed over, not yet attached) never is.
#[test]
fn a_view_nothing_holds_in_a_tasks_group_is_a_stray() {
    use std::collections::HashMap;
    // 20: the task's CLI tree's root; 21 its inner bwrap; 22 a bwrap it started since; 30 an orphaned view, 31 a dev
    // server it holds; 40 a detached command of a Full-access task; 50 a handed-over agent's outer bwrap.
    let info = HashMap::from([
        (20, ("zerod", 1)),
        (21, ("bwrap", 20)),
        (22, ("bwrap", 21)),
        (30, ("bwrap", 2338)),
        (31, ("node", 30)),
        (40, ("vite", 2338)),
        (50, ("bwrap", 7)),
    ]);
    let strays = zerod::budget::strays(
        &[20, 21, 22, 30, 31, 40, 50],
        &[20, 21],
        |pid| info.get(&pid).map(|(n, p)| (n.to_string(), *p)),
        |pid| pid == 50,
    );
    assert_eq!(strays, vec![30]);
}

/// By hand, on a machine with live tasks (it only reads /proc): `ZERO_LIVE=task=pid,…`, each pid a process zerod
/// started for a task (its CLI, or the outer bwrap of a sandboxed one). What it would stop is never a CLI or its sandbox.
#[test]
#[ignore]
fn live_tasks_offer_no_cli_or_sandbox_to_stop() {
    let live = std::env::var("ZERO_LIVE").expect("ZERO_LIVE=task=pid,…");
    let roots: Vec<(String, i32)> =
        live.split(',').filter_map(|p| p.split_once('=')).filter_map(|(t, pid)| Some((t.to_string(), pid.parse().ok()?))).collect();
    let (trees, stops) = zerod::budget::measure(&roots, &[]);
    for tree in &trees {
        eprintln!("{} {:?} {} {} MB stoppable={}", tree.task, tree.kind, tree.name, tree.memory >> 20, stops.contains_key(&tree.id));
    }
    assert_eq!(trees.iter().filter(|t| t.kind == Kind::Cli).count(), roots.len(), "each task's CLI found");
    for tree in trees.iter().filter(|t| stops.contains_key(&t.id)) {
        assert!(!["claude", "codex", "opencode", "bwrap", "zerod"].contains(&tree.name.as_str()), "{tree:?}");
    }
}
