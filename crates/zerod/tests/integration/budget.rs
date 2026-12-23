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
        all.as_array().unwrap().iter().find(|l| l["device"] == json!(m1.device())).cloned()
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
