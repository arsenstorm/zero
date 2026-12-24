//! Moving a task to another machine (`zero move`, moving.rs): its folders copied over the two zerods' own link, its
//! conversation picked up there by a new lead, its MCP servers carried with their values, and the task here put away
//! only once the other machine has it. Two zerods joined over a plug, as in federation.rs.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use zerod::model::{Change, ItemKind, Provider, Status};

use crate::federation::{Mac, mac, pair, plug};
use crate::tunnel::call;

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git").args(["-c", "commit.gpgsign=false"]).args(args).current_dir(dir).output().unwrap();
    assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
}

/// A git repo with one file committed.
pub(crate) fn repo(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("notes.md"), "kept").unwrap();
    git(dir, &["init", "-q"]);
    git(dir, &["add", "."]);
    git(dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "first"]);
}

/// An idle Claude task in `cwd`, named.
pub(crate) async fn task_in(mac: &Mac, cwd: &Path) -> String {
    let options = zerod::daemon::Options { cwd: Some(cwd.to_str().unwrap().into()), ..Default::default() };
    let id = mac.zerod.daemon.start(Provider::Claude, "hi", options).unwrap();
    crate::common::until(&mac.zerod.daemon.session(&id).unwrap(), |c| !c.items.is_empty()).await;
    mac.change(&id, Change::Status { status: Status::Idle, turn: None, error: None });
    mac.zerod.daemon.label(&id, Some("Defense"), None).unwrap();
    id
}

/// Two Macs paired zerod to zerod, A linked out to B. No trust switch: every device is at one level (the user,
/// 2026-12-05), and the page has none to turn on.
pub(crate) async fn trusted_pair(name: &str) -> (Mac, Mac, tokio::task::JoinHandle<()>) {
    let (a, b) = (mac(&format!("{name}-a")).await, mac(&format!("{name}-b")).await);
    pair(&a, &b);
    for (here, there) in [(&a, &b), (&b, &a)] {
        here.zerod
            .integrations
            .change_device(&there.device(), |d| {
                d.mac = Some("plugged".into());
                Ok(())
            })
            .unwrap();
    }
    let link = plug(&a, &b);
    linked(&a, &b).await;
    (a, b, link)
}

/// Until A's link to B is up and B has said it honours a forwarded request's level.
async fn linked(a: &Mac, b: &Mac) {
    for _ in 0..500 {
        if call(&a.socket, json!({"op": "home", "device": b.device()})).await.is_ok() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await
    }
    panic!("A never linked to B")
}

/// Its conversation's words and what's queued for it.
fn texts(mac: &Mac, id: &str) -> String {
    let conversation = mac.zerod.daemon.session(id).map(|s| s.snapshot()).unwrap();
    conversation
        .items
        .iter()
        .map(|item| match &item.kind {
            ItemKind::User { text, .. } | ItemKind::Agent { text, .. } => text.clone(),
            ItemKind::Notice { text, .. } => text.clone(),
            _ => String::new(),
        })
        .chain(mac.zerod.daemon.waiting_words(id).into_iter().map(|q| q.text))
        .collect::<Vec<_>>()
        .join("\n")
}

fn moving(id: &str, to: &str, path: &Path) -> Value {
    json!({"op": "move", "session": id, "args": {"to": to, "path": path}})
}

#[tokio::test]
async fn a_task_moves_with_its_folder_its_conversation_and_its_mcp_servers() {
    let (a, b, _link) = trusted_pair("move-1").await;
    let project = a.home.join("work/defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    // A worker in a folder of its own that doesn't move: it works in its lead's there.
    let helper = a.home.join("helper");
    std::fs::create_dir_all(&helper).unwrap();
    let worker = task_in(&a, &helper).await;
    a.zerod.daemon.set_parent(&worker, Some(&id), None).unwrap();
    let server = json!({"name": "agentmail", "url": "https://mcp.example/mcp",
        "headers": [{"name": "Authorization", "value": "Bearer kept", "from": "file"}]});
    a.zerod.daemon.mcp_servers.save(serde_json::from_value(server).unwrap()).unwrap();
    let said = a.zerod.daemon.get(&id).unwrap().items.len();
    a.zerod.daemon.schedule(&id, 4_000_000_000, "Check the deploy").unwrap();

    // --path names the folder itself when one folder moves.
    let cwd = b.home.join("landing/defense");
    let moved = call(&a.socket, moving(&id, &b.device(), &cwd)).await.unwrap();

    let new = moved["session"].as_str().unwrap().to_string();
    let there = b.zerod.daemon.get(&new).expect("the task on B");
    assert_eq!(there.cwd, cwd.to_str().unwrap());
    assert_eq!(std::fs::read_to_string(cwd.join("notes.md")).unwrap(), "kept");
    assert!(cwd.join(".git").is_dir(), "its repo comes with it");
    assert_eq!(there.label.as_deref(), Some("Defense"));
    assert!(there.items.len() >= said, "its conversation comes with it");
    assert!(there.thread.is_some(), "a Claude Code session made there, for its new folder");
    let map = format!("{} is now {}", project.display(), cwd.display());
    for _ in 0..500 {
        if texts(&b, &new).contains(&map) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await
    }
    assert!(texts(&b, &new).contains(&map), "told the path map: {}", texts(&b, &new));
    let carried = b.zerod.daemon.mcp_servers.list();
    let header = &carried.iter().find(|s| s.name == "agentmail").expect("its MCP server").headers[0];
    assert_eq!(header.value.as_deref(), Some("Bearer kept"));

    assert_eq!(b.zerod.daemon.schedules(Some(&new)).len(), 1, "its schedule wakes it there");
    let workers = b.zerod.daemon.workers(&new);
    assert_eq!(workers.len(), 1, "its idle worker moves with it");
    assert_eq!(workers[0].cwd, cwd.to_str().unwrap());
    assert!(texts(&b, &workers[0].id).contains(&map), "the worker is told the path map too");
    assert!(a.zerod.daemon.get(&worker).is_none(), "and put away here with its lead");
    assert!(a.zerod.daemon.schedules(Some(&id)).is_empty(), "and nothing wakes it here");
    assert!(a.zerod.daemon.get(&id).is_none(), "put away here once B has it");
    assert!(project.join("notes.md").is_file(), "its folder here kept");
    let archived = a.zerod.daemon.archived(10);
    assert!(archived.iter().any(|t| t["id"] == id.as_str()), "{archived:?}");
}

/// Claude Code's memory of the project (`~/.claude/projects/<its folder>/memory`) comes along to the folder's new place,
/// merged into what that machine has, nothing there overwritten.
#[tokio::test]
async fn a_moved_task_keeps_claude_codes_memory_of_its_project() {
    let (a, b, _link) = trusted_pair("move-memory").await;
    let project = a.home.join("work/defense");
    repo(&project);
    let memory = zerod::handoff::claude_folder(&a.home, project.to_str().unwrap()).join("memory");
    std::fs::create_dir_all(memory.join("notes")).unwrap();
    std::fs::write(memory.join("MEMORY.md"), "A's index").unwrap();
    std::fs::write(memory.join("notes/deploy.md"), "deploy steps").unwrap();
    let id = task_in(&a, &project).await;
    // B remembers something of that place already.
    let cwd = b.home.join("landing/defense");
    std::fs::create_dir_all(&cwd).unwrap();
    let theirs = zerod::handoff::claude_folder(&b.home, cwd.to_str().unwrap()).join("memory");
    std::fs::create_dir_all(&theirs).unwrap();
    std::fs::write(theirs.join("MEMORY.md"), "B's index").unwrap();

    call(&a.socket, moving(&id, &b.device(), &cwd)).await.unwrap();

    assert_eq!(std::fs::read_to_string(theirs.join("notes/deploy.md")).unwrap(), "deploy steps");
    assert_eq!(std::fs::read_to_string(theirs.join("MEMORY.md")).unwrap(), "B's index", "nothing there overwritten");
}

#[tokio::test]
async fn a_move_to_a_machine_not_paired_zerod_to_zerod_is_refused_and_changes_nothing() {
    let (a, b) = (mac("move-2-a").await, mac("move-2-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    linked(&a, &b).await;
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    let landing = b.home.join("landing");

    let refused = call(&a.socket, moving(&id, &b.device(), &landing)).await.unwrap_err();

    assert!(refused.contains("paired zerod to zerod"), "{refused}");
    assert!(a.zerod.daemon.get(&id).is_some());
    assert!(!landing.exists(), "nothing copied");
    assert_eq!(b.zerod.daemon.list().len(), 0);
}

#[tokio::test]
async fn a_move_waits_for_the_task_to_be_between_turns_with_nothing_open() {
    let (a, b, _link) = trusted_pair("move-3").await;
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    let landing = b.home.join("landing");

    a.change(&id, Change::Status { status: Status::Working, turn: Some("t".into()), error: None });
    let refused = call(&a.socket, moving(&id, &b.device(), &landing)).await.unwrap_err();
    assert!(refused.contains("turn"), "{refused}");

    a.change(&id, Change::Status { status: Status::Idle, turn: None, error: None });
    // Asked as the task's own `zero ask` asks it.
    let agent = zerod::bridge::identity(&a.zerod.daemon.get(&id).unwrap(), &zerod::bridge::hostname());
    a.zerod.inbox.create(zerod::ask::Ask::new(zerod::ask::AskKind::Question, "Which one?", agent, 3600), false);
    let refused = call(&a.socket, moving(&id, &b.device(), &landing)).await.unwrap_err();
    assert!(refused.contains("open"), "{refused}");
    assert!(!landing.exists() && b.zerod.daemon.list().is_empty());
}

#[tokio::test]
async fn a_move_never_writes_over_a_folder_there_that_has_something_in_it() {
    let (a, b, _link) = trusted_pair("move-4").await;
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    let landing = b.home.join("landing");
    std::fs::create_dir_all(landing.join("defense")).unwrap();
    std::fs::write(landing.join("defense/mine.txt"), "theirs").unwrap();

    let refused = call(&a.socket, moving(&id, &b.device(), &landing.join("defense"))).await.unwrap_err();

    assert!(refused.contains(landing.join("defense").to_str().unwrap()), "{refused}");
    assert_eq!(std::fs::read_to_string(landing.join("defense/mine.txt")).unwrap(), "theirs");
    assert!(a.zerod.daemon.get(&id).is_some() && b.zerod.daemon.list().is_empty());
}

#[tokio::test]
async fn a_worktree_moves_with_its_main_repo_and_still_works_there() {
    let (a, b, _link) = trusted_pair("move-5").await;
    let main = a.home.join("repos/defense-agent");
    repo(&main);
    let tree = a.home.join("trees/hardening");
    git(&main, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    let id = task_in(&a, &tree).await;
    let landing = b.home.join("landing");

    let request = json!({"op": "move", "session": id, "args": {"to": b.device(), "path": landing}});
    call(&a.socket, request).await.unwrap();

    let (moved_tree, moved_main) = (landing.join("hardening"), landing.join("defense-agent"));
    assert!(moved_main.join(".git").is_dir(), "its main repo comes too");
    let status = Command::new("git").args(["status", "--porcelain"]).current_dir(&moved_tree).output().unwrap();
    assert!(status.status.success(), "the worktree works there: {}", String::from_utf8_lossy(&status.stderr));
    let pointer = std::fs::read_to_string(moved_tree.join(".git")).unwrap();
    assert!(pointer.contains(moved_main.to_str().unwrap()), "{pointer}");
}

#[tokio::test]
async fn a_task_asking_to_move_makes_a_card_and_the_users_yes_moves_it() {
    let (a, b, _link) = trusted_pair("move-6").await;
    a.zerod.inbox.configure(std::time::Duration::ZERO, 3600);
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    let inside = id.clone();
    a.zerod.daemon.set_inside(std::sync::Arc::new(move |_, session| session == inside));
    let agents = a.home.join("agents.sock");
    tokio::spawn(zerod::server::serve_agents(a.zerod.clone(), agents.clone()));
    while tokio::net::UnixStream::connect(&agents).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    let landing = b.home.join("landing");

    let asked = call(&agents, moving(&id, &b.device(), &landing)).await.unwrap();

    let card = asked["id"].as_str().expect("a card, not a move").to_string();
    assert!(b.zerod.daemon.list().is_empty() && a.zerod.daemon.get(&id).is_some(), "nothing moves before the user says");
    let open = a.zerod.inbox.ask(&card).unwrap();
    assert!(open.title.starts_with("Move "), "{}", open.title);
    call(&a.socket, json!({"op": "choose", "ask": card, "option": 0})).await.unwrap();
    for _ in 0..500 {
        if a.zerod.inbox.ask(&card).is_some_and(|ask| ask.state.is_final()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await
    }
    let done = a.zerod.inbox.ask(&card).unwrap();
    assert_eq!(b.zerod.daemon.list().len(), 1, "moved on the user's Yes: {:?} {} {:?}", done.state, done.output, done.moving);
    assert!(a.zerod.daemon.get(&id).is_none(), "put away here, and not brought back by the card's answer");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(a.zerod.daemon.get(&id).is_none(), "still put away");
}

#[tokio::test]
async fn a_task_whose_folder_isnt_one_moved_gets_its_own_place_there() {
    let (a, b, _link) = trusted_pair("move-7").await;
    let (agent, saved) = (a.home.join("projects/defense-agent"), a.home.join("saved/defense-hardening"));
    repo(&agent);
    std::fs::create_dir_all(&saved).unwrap();
    std::fs::write(saved.join("plan.md"), "plan").unwrap();
    let scratch = a.home.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(scratch.join("loose.txt"), "stays").unwrap();
    let id = task_in(&a, &scratch).await;
    let landing = b.home.join("elsewhere");

    let request = json!({"op": "move", "session": id,
        "args": {"to": b.device(), "path": landing, "folders": [agent, saved]}});
    let moved = call(&a.socket, request).await.unwrap();

    let there = b.zerod.daemon.get(moved["session"].as_str().unwrap()).unwrap();
    assert_eq!(there.cwd, landing.join("scratch").to_str().unwrap(), "its own place, not the first folder's");
    assert!(landing.join("scratch").is_dir() && !landing.join("scratch/loose.txt").exists(), "made, and nothing copied in");
    assert_eq!(std::fs::read_to_string(landing.join("defense-hardening/plan.md")).unwrap(), "plan");
    assert!(landing.join("defense-agent/.git").is_dir());
}

#[tokio::test]
async fn a_move_that_fails_there_after_the_copy_leaves_the_task_here_as_it_was() {
    use std::os::unix::fs::PermissionsExt;
    let (a, b, _link) = trusted_pair("move-8").await;
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    a.zerod.daemon.schedule(&id, 4_000_000_000, "Check the deploy").unwrap();
    // Copied over, then nowhere to unpack it.
    let landing = b.home.join("locked");
    std::fs::create_dir_all(&landing).unwrap();
    std::fs::set_permissions(&landing, std::fs::Permissions::from_mode(0o555)).unwrap();

    let refused = call(&a.socket, moving(&id, &b.device(), &landing.join("defense"))).await.unwrap_err();

    std::fs::set_permissions(&landing, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!refused.is_empty());
    assert!(b.zerod.daemon.list().is_empty(), "no task there");
    assert_eq!(std::fs::read_dir(&landing).unwrap().count(), 0, "nothing left half there");
    assert!(a.zerod.daemon.get(&id).is_some(), "the task stays here");
    assert_eq!(a.zerod.daemon.schedules(Some(&id)).len(), 1, "with what wakes it");
    assert!(project.join("notes.md").is_file());
    // And a move once the place is fixed goes through.
    let moved = call(&a.socket, moving(&id, &b.device(), &landing.join("defense"))).await.unwrap();
    assert!(b.zerod.daemon.get(moved["session"].as_str().unwrap()).is_some());
}

/// A device below Owner answers no move card: the task leaves only on the owner's word. The page in the standalone
/// approves at Work by design (own.rs), so this holds for the other builds.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_device_below_owner_cant_say_yes_to_a_move() {
    use crate::tunnel::{code, hello, host, phone, relay};
    let (dir, relay) = (crate::common::temp_dir("move-9"), relay().await);
    let (socket, zerod, mac) = host(&dir, &relay, "mv9").await;
    let agent = zerod::ask::AgentIdentity { name: "agent".into(), ..Default::default() };
    let mut card = zerod::ask::Ask::new(zerod::ask::AskKind::Approve, "Move it?", agent, 3600);
    card.options = vec!["Move it".into(), "Keep it here".into()];
    let card = zerod.inbox.create_move(card, json!({"task": "nothing", "to": "nowhere"}));
    let invite = code(&socket, "work").await;
    let mut paired = phone(&relay, "mv9", mac.public(), &zerod::noise::Key::random(), hello("Phone", &invite.code)).await.unwrap();

    let refused = paired.call(json!({"op": "choose", "ask": card.id, "option": 0})).await.unwrap_err();

    assert!(refused.contains("owner"), "{refused}");
    assert!(!zerod.inbox.ask(&card.id).unwrap().state.is_final());
}

#[tokio::test]
async fn a_worktree_inside_its_main_repo_is_copied_once_with_it() {
    let (a, b, _link) = trusted_pair("move-10").await;
    let main = a.home.join("zero");
    repo(&main);
    let tree = main.join("build-dev/move-wt");
    git(&main, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    let id = task_in(&a, &tree).await;
    let landing = b.home.join("landing");

    let moved = call(&a.socket, moving(&id, &b.device(), &landing.join("zero"))).await.unwrap();

    let (moved_main, moved_tree) = (landing.join("zero"), landing.join("zero/build-dev/move-wt"));
    let there = b.zerod.daemon.get(moved["session"].as_str().unwrap()).unwrap();
    assert_eq!(there.cwd, moved_tree.to_str().unwrap());
    assert!(!landing.join("move-wt").exists(), "copied once, inside its main repo");
    let names: Vec<_> = std::fs::read_dir(&landing).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, vec![std::ffi::OsString::from("zero")], "nothing else left there");
    let status = Command::new("git").args(["status", "--porcelain"]).current_dir(&moved_tree).output().unwrap();
    assert!(status.status.success(), "the worktree works there: {}", String::from_utf8_lossy(&status.stderr));
    assert!(std::fs::read_to_string(moved_tree.join(".git")).unwrap().contains(moved_main.to_str().unwrap()));
}

#[tokio::test]
async fn two_folders_landing_in_one_place_are_refused_before_anything_is_copied() {
    let (a, b, _link) = trusted_pair("move-11").await;
    let (one, two) = (a.home.join("a/defense"), a.home.join("b/defense"));
    std::fs::create_dir_all(&one).unwrap();
    std::fs::create_dir_all(&two).unwrap();
    let id = task_in(&a, &one).await;
    let landing = b.home.join("landing");

    let request = json!({"op": "move", "session": id, "args": {"to": b.device(), "path": landing, "folders": [one, two]}});
    let refused = call(&a.socket, request).await.unwrap_err();

    assert!(refused.contains("same place"), "{refused}");
    assert!(!landing.exists() && b.zerod.daemon.list().is_empty() && a.zerod.daemon.get(&id).is_some());
}

/// The source asks for the finish again when no answer came in time: a second finish while the first unpacks waits for
/// it and answers with the same task, never a second one or "is there already".
#[tokio::test]
async fn a_finish_asked_twice_at_once_makes_one_task() {
    let (a, b, _link) = trusted_pair("move-12").await;
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    let landing = b.home.join("landing");
    let (here, mv) = (a.device(), "00ff00ff00ff00ff");
    let folders = json!([{"from": project}]);
    let begin = json!({"move": mv, "folders": folders, "cwd": project, "home": a.home, "path": landing.join("defense")});
    zerod::moving::peer(&b.zerod, &here, "peerMoveBegin", &begin).await.unwrap();
    let tar = Command::new("tar").args(["-cf", "-", "-C"]).arg(&project).arg(".").output().unwrap().stdout;
    let part = json!({"move": mv, "folder": 0, "part": 0, "data": zerod::images::base64(&tar)});
    zerod::moving::peer(&b.zerod, &here, "peerMovePart", &part).await.unwrap();
    let task = json!({"id": id, "cwd": project, "task": a.zerod.daemon.moving(&id).unwrap()});
    let finish = json!({"move": mv, "tasks": [task], "servers": [], "from": "A"});

    let (one, two) = tokio::join!(
        zerod::moving::peer(&b.zerod, &here, "peerMoveFinish", &finish),
        zerod::moving::peer(&b.zerod, &here, "peerMoveFinish", &finish)
    );

    let (one, two) = (one.unwrap(), two.unwrap());
    assert_eq!(one["session"], two["session"]);
    assert_eq!(b.zerod.daemon.list().len(), 1, "one task made");
    assert!(landing.join("defense/notes.md").is_file());
}

#[tokio::test]
async fn a_task_named_by_its_title_keeps_that_name_there() {
    // Seen 2026-12-11: "Plan Defense work from transcript" (a title, no label) arrived as "Claude Code in worktrees".
    let (a, b, _link) = trusted_pair("move-title").await;
    let project = a.home.join("plan");
    repo(&project);
    let id = task_in(&a, &project).await;
    a.zerod.daemon.label(&id, None, None).unwrap();
    a.change(&id, Change::Title { title: Some("Plan Defense work".into()) });
    let landing = b.home.join("landing");

    let moved = call(&a.socket, moving(&id, &b.device(), &landing)).await.unwrap();

    let there = b.zerod.daemon.get(moved["session"].as_str().unwrap()).expect("the task on B");
    assert_eq!(zerod::bridge::label(&there), "Plan Defense work");
}

/// The task moved away answers on its old id where it went, as do its workers: the page opens the new task, never
/// "This task is gone".
#[tokio::test]
async fn a_moved_tasks_old_id_answers_where_it_went() {
    let (a, b, _link) = trusted_pair("move-13").await;
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    let worker = task_in(&a, &project).await;
    a.zerod.daemon.set_parent(&worker, Some(&id), None).unwrap();

    let moved = call(&a.socket, moving(&id, &b.device(), &b.home.join("landing"))).await.unwrap();

    let new = moved["session"].as_str().unwrap();
    for op in ["get", "recent", "items"] {
        let answer = call(&a.socket, json!({"op": op, "session": id})).await.unwrap();
        assert_eq!(answer["movedTo"], json!({"device": b.device(), "session": new}), "{op}");
    }
    let new_worker = b.zerod.daemon.workers(new)[0].id.clone();
    let answer = call(&a.socket, json!({"op": "get", "session": worker})).await.unwrap();
    assert_eq!(answer["movedTo"], json!({"device": b.device(), "session": new_worker}));
    let never = call(&a.socket, json!({"op": "get", "session": "01a2000000000000"})).await.unwrap_err();
    assert!(never.starts_with("No session"), "{never}");
}

fn worked(mac: &Mac, id: &str, n: usize, kind: ItemKind) {
    use zerod::model::{Item, ItemStatus};
    let item = Item { at: None, id: format!("w{n}"), turn: None, kind, status: ItemStatus::Done };
    mac.zerod.daemon.session(id).unwrap().change(Change::Item { item });
}

/// A task in a folder of many projects worked in two: those two are suggested, the biggest first, and not the folder.
#[tokio::test]
async fn the_git_roots_a_task_worked_in_are_suggested_biggest_first() {
    let (a, _b, _link) = trusted_pair("move-14").await;
    let projects = a.home.join("worktrees");
    let (agent, hardening, untouched) = (projects.join("defense-agent"), projects.join("saved/defense-hardening"), projects.join("other"));
    for repo_dir in [&agent, &hardening, &untouched] {
        repo(repo_dir);
    }
    std::fs::write(agent.join("big.bin"), vec![7u8; 300_000]).unwrap();
    std::fs::create_dir_all(agent.join("src")).unwrap();
    let id = task_in(&a, &projects).await;
    let cwd = projects.to_str().unwrap().to_string();
    let command = |command: &str| ItemKind::Command {
        command: command.into(),
        cwd: cwd.clone(),
        output: String::new(),
        exit_code: Some(0),
        duration_ms: None,
        description: String::new(),
    };
    worked(&a, &id, 1, command("cd saved/defense-hardening && git status"));
    worked(&a, &id, 2, ItemKind::Tool { name: "Read".into(), detail: format!("{}/notes.md", agent.display()), output: String::new() });
    let change = zerod::model::FileChange {
        path: format!("{}/src/main.rs", agent.display()),
        kind: "add".into(),
        move_path: None,
        diff: String::new(),
    };
    worked(&a, &id, 3, ItemKind::FileChange { changes: vec![change] });
    worked(&a, &id, 4, command("ls"));
    // Repos it only named in passing, outside its folder and the home folder's own: not its to move.
    let outside = crate::common::temp_dir("move-14-outside");
    repo(&outside);
    worked(&a, &id, 5, command(&format!("{}/bin/tool --help", outside.display())));

    let suggested = call(&a.socket, json!({"op": "moveFolders", "session": id})).await.unwrap();

    let real = |p: &Path| std::fs::canonicalize(p).unwrap().to_string_lossy().into_owned();
    let paths: Vec<&str> = suggested.as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
    assert_eq!(paths, vec![real(&agent), real(&hardening)], "{suggested}");
    assert!(suggested[0]["size"].as_u64().unwrap() > suggested[1]["size"].as_u64().unwrap());
}

/// The Move dialog browses the target machine's folders and asks the task's machine for suggestions.
#[test]
fn the_move_dialogs_reads_are_made_on_another_machine() {
    for op in ["browseFolders", "moveFolders", "placeInWorkspace"] {
        assert!(zerod::federation::FORWARD.contains(&op), "{op}");
    }
}

/// A task in a workspace the other machine hasn't got keeps it there: it shows in Zero's until that workspace comes
/// (workspaces are shared state), never dropped.
#[tokio::test]
async fn a_moved_task_keeps_its_workspace_even_before_the_other_machine_has_it() {
    let (a, b, _link) = trusted_pair("move-15").await;
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    let workspace = zerod::workspaces::Workspace {
        id: "better-stack".into(),
        name: "Better Stack".into(),
        glyph: "".into(),
        color: "".into(),
        plain_answers: None,
        tasks: vec![],
    };
    a.zerod.daemon.workspaces.save(workspace).unwrap();
    a.zerod.daemon.place_in_workspace(&id, Some("better-stack")).unwrap();
    let server = json!({"name": "linear", "url": "https://mcp.example/linear", "workspaces": ["better-stack"]});
    a.zerod.daemon.mcp_servers.save(serde_json::from_value(server).unwrap()).unwrap();

    let moved = call(&a.socket, moving(&id, &b.device(), &b.home.join("landing"))).await.unwrap();

    let there = b.zerod.daemon.get(moved["session"].as_str().unwrap()).unwrap();
    assert_eq!(there.workspace.as_deref(), Some("better-stack"));
    let given = b.zerod.daemon.mcp_servers.for_workspace(&b.zerod.daemon.workspace_of(&there));
    assert!(given.iter().any(|s| s.name == "linear"), "its workspace's server is given to it there now");
    assert!(b.zerod.daemon.mcp_servers.for_workspace("better-stack").iter().any(|s| s.name == "linear"), "and once the workspace comes");
}

/// Through the link: the Move dialog browses the target, asks the task's machine for its folders, and an old id there
/// answers where its task went, as it is.
#[tokio::test]
async fn the_move_dialogs_reads_and_an_old_id_answer_through_the_link() {
    let (a, b, _link) = trusted_pair("move-16").await;
    let project = b.home.join("defense");
    repo(&project);
    let id = task_in(&b, &project).await;
    let pointer = json!({"01a2111111111111": {"device": "elsewhere", "session": "01a2222222222222"}});
    std::fs::write(b.zerod.daemon.home().join("moved.json"), pointer.to_string()).unwrap();

    let browsed = call(&a.socket, json!({"op": "browseFolders", "device": b.device()})).await;
    let suggested = call(&a.socket, json!({"op": "moveFolders", "session": id, "device": b.device()})).await.unwrap();
    let gone = call(&a.socket, json!({"op": "recent", "session": "01a2111111111111", "device": b.device()})).await.unwrap();

    assert!(browsed.is_ok(), "{browsed:?}");
    assert_eq!(suggested[0]["path"], std::fs::canonicalize(&project).unwrap().to_str().unwrap());
    assert_eq!(gone, json!({"movedTo": {"device": "elsewhere", "session": "01a2222222222222"}}));
}

/// A moved task runs as this machine's sign-in: with none it started Claude Code signed out ("Not logged in"), as
/// the moved defense task did on compute, 2026-12-12.
#[tokio::test]
async fn a_moved_task_runs_as_a_sign_in_of_the_machine_it_moved_to() {
    let (a, b, _link) = trusted_pair("move-signin").await;
    let account = b
        .zerod
        .daemon
        .signins
        .save(zerod::signins::SignIn {
            id: String::new(),
            cli: Provider::Claude,
            kind: zerod::signins::Kind::ClaudeHome,
            label: "claude@example.com".into(),
            plan: None,
            variable: None,
            pending: false,
            at_limit: None,
        })
        .unwrap();
    let project = a.home.join("signed");
    repo(&project);
    let id = task_in(&a, &project).await;

    let moved = call(&a.socket, moving(&id, &b.device(), &b.home.join("landing"))).await.unwrap();

    let there = b.zerod.daemon.get(moved["session"].as_str().unwrap()).expect("the task on B");
    assert_eq!(there.signin.as_deref(), Some(account.id.as_str()));
}

/// A task already moved with no sign-in (before the move gave one) starts as this machine's account all the same:
/// every account is on every machine, so nothing is the user's to switch. Seen on compute, 2026-12-12.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn a_task_with_no_sign_in_starts_as_an_account_of_this_machine() {
    let (a, b, _link) = trusted_pair("move-unsigned").await;
    let account = b
        .zerod
        .daemon
        .signins
        .save(zerod::signins::SignIn {
            id: String::new(),
            cli: Provider::Claude,
            kind: zerod::signins::Kind::ClaudeHome,
            label: "claude@example.com".into(),
            plan: None,
            variable: None,
            pending: false,
            at_limit: None,
        })
        .unwrap();
    let project = a.home.join("unsigned");
    repo(&project);
    let id = task_in(&a, &project).await;
    let moved = call(&a.socket, moving(&id, &b.device(), &b.home.join("landing"))).await.unwrap();
    let there = moved["session"].as_str().unwrap();
    b.change(there, Change::SignedIn { signin: None });
    call(&b.socket, json!({"op": "restartAgent", "session": there})).await.unwrap();

    call(&b.socket, json!({"op": "send", "session": there, "text": "carry on"})).await.unwrap();

    let session = b.zerod.daemon.session(there).unwrap();
    crate::common::until(&session, |c| c.signin.is_some()).await;
    assert_eq!(b.zerod.daemon.get(there).unwrap().signin.as_deref(), Some(account.id.as_str()));
}

/// Move on a task of another machine, from this one's page: made there, to this machine ("here", as the page has no
/// key of this machine's), and the answer names the task as this machine has it now, so the page opens it here. The
/// standalone's alone, as a page's move is (OWN_OPS): Zero itself makes it for its own app only.
#[tokio::test]
async fn a_task_on_another_machine_moves_here_from_this_ones_page() {
    let (a, b, _link) = trusted_pair("move-here").await;
    let _back = plug(&b, &a);
    linked(&b, &a).await;
    let project = b.home.join("work/defense");
    repo(&project);
    let id = task_in(&b, &project).await;
    let theirs = format!("{id}@{}", b.short());
    let landing = a.home.join("landing");

    // The page picks the folder they go in (`into`), as with several.
    let asked = call(&a.socket, json!({"op": "move", "session": theirs, "args": {"to": "here", "into": landing}})).await;
    if !zerod::own::isolated() {
        assert!(asked.unwrap_err().contains("isn't open to this device"));
        assert!(b.zerod.daemon.get(&id).is_some(), "still on B");
        return;
    }
    let moved = asked.expect("moved from A");

    let here = moved["session"].as_str().expect("its id here");
    assert!(!here.contains('@'), "a task of this machine: {moved}");
    let there = a.zerod.daemon.get(here).expect("A has it");
    assert_eq!(there.cwd, landing.join("defense").to_str().unwrap());
    assert!(b.zerod.daemon.get(&id).is_none(), "put away on B");
}

/// The same to a third machine: the answer names the task as that machine has it, by its suffixed id.
#[tokio::test]
async fn a_task_on_another_machine_moves_on_to_a_third_from_this_ones_page() {
    if !zerod::own::isolated() {
        return;
    }
    let (a, b, c) = (mac("move-third-a").await, mac("move-third-b").await, mac("move-third-c").await);
    let mut links = vec![];
    for (here, there) in [(&a, &b), (&b, &c)] {
        pair(here, there);
        for (one, other) in [(here, there), (there, here)] {
            one.zerod
                .integrations
                .change_device(&other.device(), |d| {
                    d.mac = Some("plugged".into());
                    Ok(())
                })
                .unwrap();
        }
    }
    for (here, there) in [(&a, &b), (&b, &c), (&c, &b)] {
        links.push(plug(here, there));
        linked(here, there).await;
    }
    let project = b.home.join("work/defense");
    repo(&project);
    let id = task_in(&b, &project).await;
    let landing = c.home.join("landing");

    let moved = call(&a.socket, moving(&format!("{id}@{}", b.short()), &c.device(), &landing)).await.expect("moved from A");

    let (there, at) = moved["session"].as_str().and_then(|s| s.split_once('@')).expect("its id on C");
    assert_eq!(at, c.short(), "{moved}");
    assert!(c.zerod.daemon.get(there).is_some(), "C has it");
    assert!(b.zerod.daemon.get(&id).is_none(), "put away on B");
}

/// One folder and a task outside it: the folder lands on --path itself, the task's own place beside it, not inside.
#[tokio::test]
async fn path_names_the_one_folder_itself_and_the_tasks_own_place_goes_beside_it() {
    let (a, b, _link) = trusted_pair("move-path").await;
    let agent = a.home.join("projects/defense-agent");
    repo(&agent);
    let scratch = a.home.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let id = task_in(&a, &scratch).await;
    let at = b.home.join("work/agent");

    let request = json!({"op": "move", "session": id, "args": {"to": b.device(), "path": at, "folders": [agent]}});
    let moved = call(&a.socket, request).await.unwrap();

    assert!(at.join(".git").is_dir() && at.join("notes.md").is_file(), "on the folder itself");
    assert!(!at.join("defense-agent").exists(), "not in it");
    let there = b.zerod.daemon.get(moved["session"].as_str().unwrap()).unwrap();
    assert_eq!(there.cwd, b.home.join("work/scratch").to_str().unwrap());
}

/// The page picks the folder they go in (`into`), one folder or several.
#[tokio::test]
async fn the_pages_into_is_the_folder_they_land_in() {
    let (a, b, _link) = trusted_pair("move-into").await;
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    let landing = b.home.join("landing");

    let moved = call(&a.socket, json!({"op": "move", "session": id, "args": {"to": b.device(), "into": landing}})).await.unwrap();

    let there = b.zerod.daemon.get(moved["session"].as_str().unwrap()).unwrap();
    assert_eq!(there.cwd, landing.join("defense").to_str().unwrap());
}

fn git_out(dir: &Path, args: &[&str]) -> String {
    let done = Command::new("git").args(args).current_dir(dir).output().unwrap();
    String::from_utf8_lossy(&done.stdout).trim().to_string()
}

/// `from` cloned to `to`: the same repo at the same commit.
fn clone(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    git(to.parent().unwrap(), &["clone", "-q", from.to_str().unwrap(), to.to_str().unwrap()]);
}

fn commit(dir: &Path, message: &str) {
    git(dir, &["add", "."]);
    git(dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", message]);
}

/// Seen 2026-12-23: the task's old home there held the same repo at the same commit, and a move wanted to land on it.
/// A clone of the same repo at the same commit with nothing of its own is taken: the task's changes and new files are
/// written over it, nothing there deleted, its .git and ignored files its own still.
#[tokio::test]
async fn a_move_lands_on_a_clean_clone_of_the_same_repo_at_the_same_commit() {
    let (a, b, _link) = trusted_pair("move-reuse").await;
    let project = a.home.join("tiktok-data");
    repo(&project);
    std::fs::write(project.join(".gitignore"), ".env\n").unwrap();
    std::fs::write(project.join("gone.md"), "tracked").unwrap();
    commit(&project, "more");
    let there = b.home.join("Work/tiktok-data");
    clone(&project, &there);
    std::fs::write(project.join("notes.md"), "changed").unwrap();
    std::fs::create_dir_all(project.join("drafts")).unwrap();
    std::fs::write(project.join("drafts/new.md"), "A's draft").unwrap();
    std::fs::write(project.join(".env"), "A's").unwrap();
    std::fs::remove_file(project.join("gone.md")).unwrap();
    std::fs::write(there.join(".env"), "B's").unwrap();
    // The move brings this one: it isn't B's own change.
    std::fs::create_dir_all(there.join("drafts")).unwrap();
    std::fs::write(there.join("drafts/new.md"), "B's draft").unwrap();
    let id = task_in(&a, &project).await;

    let moved = call(&a.socket, moving(&id, &b.device(), &there)).await.unwrap();

    let task = b.zerod.daemon.get(moved["session"].as_str().unwrap()).expect("the task on B");
    assert_eq!(task.cwd, there.to_str().unwrap());
    assert!(moved["said"].as_str().unwrap().contains("reused"), "{moved}");
    assert_eq!(std::fs::read_to_string(there.join("notes.md")).unwrap(), "changed");
    assert_eq!(std::fs::read_to_string(there.join("drafts/new.md")).unwrap(), "A's draft");
    assert_eq!(std::fs::read_to_string(there.join(".env")).unwrap(), "B's", "an ignored file there is kept");
    assert!(there.join("gone.md").is_file(), "nothing there deleted");
    assert_eq!(git_out(&there, &["config", "remote.origin.url"]), project.to_str().unwrap(), "its .git is its own");
    let names: Vec<_> = std::fs::read_dir(b.home.join("Work")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, vec![std::ffi::OsString::from("tiktok-data")], "nothing left beside it");
}

#[tokio::test]
async fn a_move_never_lands_on_the_same_repo_with_changes_of_its_own_or_at_another_commit() {
    let (a, b, _link) = trusted_pair("move-reuse-no").await;
    let project = a.home.join("tiktok-data");
    repo(&project);
    let there = b.home.join("Work/tiktok-data");
    clone(&project, &there);
    std::fs::write(there.join("mine.txt"), "theirs").unwrap();
    let id = task_in(&a, &project).await;

    let refused = call(&a.socket, moving(&id, &b.device(), &there)).await.unwrap_err();
    assert!(refused.contains(there.to_str().unwrap()), "{refused}");
    assert_eq!(std::fs::read_to_string(there.join("mine.txt")).unwrap(), "theirs");

    commit(&there, "theirs");
    let refused = call(&a.socket, moving(&id, &b.device(), &there)).await.unwrap_err();
    assert!(refused.contains(there.to_str().unwrap()), "{refused}");

    assert!(a.zerod.daemon.get(&id).is_some() && b.zerod.daemon.list().is_empty());
    let names: Vec<_> = std::fs::read_dir(b.home.join("Work")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, vec![std::ffi::OsString::from("tiktok-data")], "nothing left beside it");
}

/// A folder inside a repo isn't that repo: its clone there is never landed on, as git would see none of the folder's
/// changes in what's copied.
#[tokio::test]
async fn a_move_of_a_folder_inside_a_repo_never_lands_on_a_clone_of_that_repo() {
    let (a, b, _link) = trusted_pair("move-reuse-inside").await;
    let project = a.home.join("tiktok-data");
    repo(&project);
    std::fs::create_dir_all(project.join("app")).unwrap();
    std::fs::write(project.join("app/main.rs"), "fn main() {}").unwrap();
    commit(&project, "app");
    let there = b.home.join("Work/tiktok-data");
    clone(&project, &there);
    std::fs::write(project.join("app/main.rs"), "changed").unwrap();
    let id = task_in(&a, &project.join("app")).await;

    let refused = call(&a.socket, moving(&id, &b.device(), &there.join("app"))).await.unwrap_err();

    assert!(refused.contains(there.join("app").to_str().unwrap()), "{refused}");
    assert_eq!(std::fs::read_to_string(there.join("app/main.rs")).unwrap(), "fn main() {}");
    assert!(a.zerod.daemon.get(&id).is_some() && b.zerod.daemon.list().is_empty());
}

/// Re-pointing on one machine (`zero move --path DIR`, no --to): an idle task pointed at another clone of its repo at
/// the same commit. Nothing is copied; Claude Code's session file and memory go with it.
#[tokio::test]
async fn a_task_is_pointed_at_another_clone_of_its_repo_on_this_machine() {
    let a = mac("repoint").await;
    let nested = a.home.join("Work/tiktok-data/tiktok-data");
    repo(&nested);
    let home = a.home.join("Work/clone");
    clone(&nested, &home);
    let id = task_in(&a, &nested).await;
    let thread = a.zerod.daemon.get(&id).unwrap().thread.expect("a Claude Code session");
    let old = zerod::handoff::claude_folder(&a.home, nested.to_str().unwrap());
    std::fs::create_dir_all(old.join("memory")).unwrap();
    std::fs::write(old.join(format!("{thread}.jsonl")), "the session").unwrap();
    std::fs::write(old.join("memory/MEMORY.md"), "the index").unwrap();
    std::fs::write(nested.join("draft.md"), "uncommitted").unwrap();

    let pointed = call(&a.socket, json!({"op": "move", "session": id, "args": {"path": home}})).await.unwrap();

    assert_eq!(pointed["session"], id.as_str(), "the same task: {pointed}");
    assert_eq!(a.zerod.daemon.get(&id).unwrap().cwd, home.to_str().unwrap());
    let new = zerod::handoff::claude_folder(&a.home, home.to_str().unwrap());
    assert_eq!(std::fs::read_to_string(new.join(format!("{thread}.jsonl"))).unwrap(), "the session");
    assert_eq!(std::fs::read_to_string(new.join("memory/MEMORY.md")).unwrap(), "the index");
    assert!(!home.join("draft.md").exists(), "nothing copied");
    assert!(nested.join("draft.md").is_file(), "its old folder kept");
    let told = texts(&a, &id);
    assert!(told.contains(home.to_str().unwrap()) && told.contains("draft.md"), "{told}");
}

#[tokio::test]
async fn a_task_is_pointed_elsewhere_only_between_turns_and_at_the_same_repo_and_commit() {
    let a = mac("repoint-no").await;
    let project = a.home.join("defense");
    repo(&project);
    let id = task_in(&a, &project).await;
    let other = a.home.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("else.md"), "another repo").unwrap();
    git(&other, &["init", "-q"]);
    commit(&other, "else");
    let ahead = a.home.join("ahead");
    clone(&project, &ahead);
    std::fs::write(ahead.join("more.md"), "more").unwrap();
    commit(&ahead, "ahead");
    let same = a.home.join("same");
    clone(&project, &same);
    // The same commit, but another place in it.
    std::fs::create_dir_all(same.join("sub")).unwrap();
    let point = |to: &Path| json!({"op": "move", "session": id, "args": {"path": to}});

    a.change(&id, Change::Status { status: Status::Working, turn: Some("t".into()), error: None });
    let refused = call(&a.socket, point(&same)).await.unwrap_err();
    assert!(refused.contains("turn"), "{refused}");
    a.change(&id, Change::Status { status: Status::Idle, turn: None, error: None });
    for wrong in [&other, &ahead, &same.join("sub")] {
        let refused = call(&a.socket, point(wrong)).await.unwrap_err();
        assert!(refused.contains("same"), "{refused}");
    }
    assert_eq!(a.zerod.daemon.get(&id).unwrap().cwd, project.to_str().unwrap());

    // --to this machine is the same as none.
    let request = json!({"op": "move", "session": id, "args": {"to": a.device(), "path": same}});
    call(&a.socket, request).await.unwrap();
    assert_eq!(a.zerod.daemon.get(&id).unwrap().cwd, same.to_str().unwrap());
}

/// An agent's own op, no card: a lead points its idle worker; a task with no say over it is refused.
#[tokio::test]
async fn a_lead_points_its_idle_worker_elsewhere_with_no_card() {
    let a = mac("repoint-agent").await;
    a.zerod.inbox.configure(std::time::Duration::ZERO, 3600);
    let project = a.home.join("defense");
    repo(&project);
    let same = a.home.join("same");
    clone(&project, &same);
    let lead = task_in(&a, &project).await;
    let worker = task_in(&a, &project).await;
    a.zerod.daemon.set_parent(&worker, Some(&lead), None).unwrap();
    let stranger = task_in(&a, &a.home).await;
    let inside = |task: &str| {
        let task = task.to_string();
        a.zerod.daemon.set_inside(std::sync::Arc::new(move |_, session| session == task));
    };
    let agents = a.home.join("agents.sock");
    tokio::spawn(zerod::server::serve_agents(a.zerod.clone(), agents.clone()));
    while tokio::net::UnixStream::connect(&agents).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    let point = |by: &str| json!({"op": "move", "session": by, "args": {"task": worker, "path": same}});

    inside(&stranger);
    let refused = call(&agents, point(&stranger)).await.unwrap_err();
    assert!(refused.contains("under"), "{refused}");
    inside(&lead);
    call(&agents, point(&lead)).await.unwrap();

    assert_eq!(a.zerod.daemon.get(&worker).unwrap().cwd, same.to_str().unwrap());
    assert!(a.zerod.inbox.open_asks().is_empty(), "no card");
}
