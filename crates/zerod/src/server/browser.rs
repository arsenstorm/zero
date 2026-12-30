//! Browsers over the socket: a task's browser calls, each browser's state and settings, and setting them up.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Request, Zerod, unknown};

pub(super) async fn handle(zerod: &Zerod, request: Request) -> Result<Value, String> {
    match request.op.as_str() {
        "browserCall" => call(zerod, &request).await,
        // The task page's strip (a session's), or the browsers to pick from: with `macs`, each linked machine's too.
        "browsers" => {
            ended_grants(zerod);
            let mut rows = zerod.browsers.strip(request.session.as_deref()).as_array().cloned().unwrap_or_default();
            match request.session.as_deref() {
                Some(session) => {
                    if let Some(row) = strip_elsewhere(zerod, session).await {
                        rows.iter_mut().for_each(|row| row["used"] = json!(false));
                        rows.push(row);
                    }
                }
                None if request.macs == Some(true) => {
                    let mut theirs = browsers_elsewhere(zerod, "zero").await;
                    if rows.iter().any(|row| row["used"] == true) {
                        theirs.iter_mut().for_each(|row| row["used"] = json!(false));
                    }
                    rows.extend(theirs);
                }
                None => {}
            }
            Ok(json!(rows))
        }
        "browserState" => {
            zerod
                .browsers
                .tell_state(&request.session()?, request.browser.as_ref().and_then(|b| b["state"].as_str()).ok_or("Which state?")?);
            Ok(Value::Null)
        }
        // Safari tried (Settings › Browsers): its automation session started, as browser_compare starts it.
        "checkSafari" => {
            zerod.browsers.safari().ok_or("Safari isn't set up in Zero")?.check().await?;
            Ok(Value::Null)
        }
        // Firefox opened under remote control (Settings › Browsers), its extension installed.
        "openFirefox" => {
            zerod.browsers.firefox().ok_or("Firefox isn't set up in Zero")?.ensure().await?;
            Ok(Value::Null)
        }
        // A Chrome debugger command from Zero's extension in Firefox, done through Firefox's remote control.
        "firefox" => {
            let args = request.args.as_ref().ok_or("Which command?")?;
            let firefox = zerod.browsers.firefox().ok_or("Firefox isn't set up in Zero")?;
            firefox
                .command(
                    args["tab"].as_i64().ok_or("Which tab?")?,
                    args["nonce"].as_str(),
                    args["method"].as_str().ok_or("Which method?")?,
                    &args["params"],
                )
                .await
        }
        "browserSettings" => Ok(zerod.browsers.settings()),
        "saveBrowserSettings" => zerod.browsers.save_settings(request.browser.as_ref().ok_or("Which settings?")?),
        // The page's pick of a task's browser (New task, the task page): as the task's own browser_select.
        // The task page's strip: Stop, Take over (all its tabs) and Hand back, said to the browser driving the task.
        "browserControl" => {
            let session = zerod.daemon.resolve(&request.session()?)?;
            let action = request.action.as_deref().ok_or("stop, hold or release?")?;
            // A browser on a linked machine drives it: said there, which holds the task's tabs.
            if let Some((_, key)) = machine_of(zerod, &session) {
                let asked = json!({"task": session, "control": action});
                return crate::federation::ask_peer(zerod, &key, "peerBrowser", asked, Duration::from_secs(10)).await.map(|_| Value::Null);
            }
            zerod.browsers.control(&session, action).map(|_| Value::Null)
        }
        // The link extension as a file, for a paired page to save: never served to an unpaired request (no route has it).
        "extensionZip" => {
            let zip = crate::browser::EXTENSION_ZIP.ok_or("This Zero was built without its extension: build it with make standalone")?;
            let version = crate::browser::EXTENSION_VERSION;
            Ok(json!({
                "name": format!("zero-chrome-{version}.zip"),
                "id": crate::browser::LINK_EXTENSION,
                "version": version,
                "data": crate::images::base64(zip),
            }))
        }
        // The extension asks which of it the standalone has: newer, its popup says an update is in the standalone's page.
        "extensionVersion" => Ok(json!({"version": crate::browser::EXTENSION_VERSION})),
        "browserPick" => {
            let session = request.session()?;
            let want = request.browser.as_ref().and_then(Value::as_str).ok_or("Which browser? Its id or name")?;
            pick(zerod, Some(&session), want).await.map(|_| Value::Null)
        }
        "browserSetup" => setup(),
        // Zero Browser started for Zero.app (its side panel) if it isn't: its pid, which Zero.app reaches it by.
        "zeroBrowser" => Ok(json!({"pid": zerod.browsers.start_zero_browser()?})),
        other => unknown(other),
    }
}

/// A browser tool called by a task (or Zero), in its own group of tabs.
async fn call(zerod: &Zerod, request: &Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    let session = request.session.as_deref();
    let conversation = session.and_then(|s| daemon.summary(s));
    // A task's group is its own; its window is its team's (its lead's, through every level).
    let mut lead = conversation.clone();
    while let Some(parent) = lead.as_ref().and_then(|c| c.parent.clone()).and_then(|p| daemon.summary(&p)) {
        lead = Some(parent)
    }
    let task = json!({
        "session": session, "group": session.unwrap_or("zero"), "window": lead.as_ref().map(|l| l.id.as_str()).unwrap_or("zero"),
        "name": conversation.as_ref().map(crate::bridge::label).unwrap_or_else(|| "Zero".into()),
        "state": "working",
        // What the group is called: Zero, and the work's reference when it has one (its own, else its lead's).
        "ticket": conversation.as_ref().and_then(|c| c.ticket.clone()).or_else(|| lead.as_ref().and_then(|l| l.ticket.clone())),
    });
    let tool = request.tool.as_deref().ok_or("Which tool?")?;
    let mut args = request.args.clone().unwrap_or(json!({}));
    let lead = task["window"].as_str().filter(|l| Some(*l) != session).map(String::from);
    // A task's browsers are every linked machine's too.
    match (tool, session) {
        ("browser_list", Some(session)) => return list(zerod, session, lead.as_deref()).await,
        ("browser_select", Some(session)) => {
            let want = args["browser"].as_str().ok_or("Which browser? Its id or name from browser_list")?;
            return select(zerod, session, &task, want).await;
        }
        _ => {}
    }
    // browser_tabs' and browser_tab_new's browser: picked as browser_select picks it, before anything is asked of the
    // browser it names (its Read only card, below).
    if crate::browser::names_tabs(tool)
        && let Some(want) = args.as_object_mut().and_then(|a| a.remove("browser"))
    {
        let want = want.as_str().ok_or("browser: its id or name from browser_list")?;
        match session {
            Some(session) => select(zerod, session, &task, want).await?,
            None => zerod.browsers.call(session, task.clone(), "browser_select", json!({"browser": want})).await?,
        };
    }
    if let Some(conversation) = &conversation
        && let Err(why) = review(zerod, conversation, tool, &args).await
    {
        zerod.browsers.refused(session, &task, tool, "reviewer", &args);
        return Err(why);
    }
    ended_grants(zerod);
    // ponytail: browser_compare stays here; across machines, each machine's browsers compare on their own.
    if let Some(session) = session.filter(|_| tool != "browser_compare")
        && let Some(id) = elsewhere(zerod, session, lead.as_deref()).await
    {
        zerod.browsers.checked(Some(session), &task, tool, &args)?;
        return call_elsewhere(zerod, session, &task, tool, args, &id).await;
    }
    let mut task = task;
    if let (Some(conversation), Some(session)) = (&conversation, session)
        && let Some((id, name)) = zerod.browsers.needs_grant(session, &task, tool, &args)
    {
        let (identity, label) = (crate::bridge::identity(conversation, &crate::bridge::hostname()), crate::bridge::label(conversation));
        task["once"] = json!(grant(zerod, session, identity, &label, &task, &id, &name, tool, &args).await?);
    }
    zerod.browsers.call(session, task, tool, args).await
}

/// How long a call made on a linked machine may take there: the call's own two minutes, and its card's wait.
const ELSEWHERE: Duration = Duration::from_secs(200);
/// What a task waiting for a browser is told once one connects, here or on a linked machine.
const BACK: &str = "Zero for Chrome is connected again: carry on with the browser work.";

/// The browsers on each linked machine online, as `session` would use them: ids suffixed with the machine
/// (`id@machine`), names with its name ("Chrome M4"). ponytail: asked of each machine in turn, a few at most.
async fn browsers_elsewhere(zerod: &Zerod, session: &str) -> Vec<Value> {
    let mut rows = vec![];
    for (short, key) in crate::federation::online(zerod) {
        let Ok(theirs) = crate::federation::ask_peer(zerod, &key, "peerBrowsers", json!({"task": session}), Duration::from_secs(10)).await
        else {
            continue;
        };
        rows.extend(theirs.as_array().into_iter().flatten().filter_map(|row| suffixed(zerod, &short, row)));
    }
    rows
}

/// A linked machine's row of a browser, as it is here: its id suffixed with the machine, its name with the machine's.
fn suffixed(zerod: &Zerod, short: &str, row: &Value) -> Option<Value> {
    let (id, name) = (row["id"].as_str()?, row["name"].as_str()?);
    let machine = crate::federation::name(zerod, short);
    let mut row = row.clone();
    (row["id"], row["name"]) = (json!(format!("{id}@{short}")), json!(format!("{name} {machine}")));
    row["machine"] = json!(machine);
    Some(row)
}

/// The linked machine online that `session`'s browser is on (its pick `id@machine`): its short id and key.
fn machine_of(zerod: &Zerod, session: &str) -> Option<(String, String)> {
    let id = zerod.browsers.picked(session, None)?;
    let (_, short) = crate::federation::split(&id)?;
    crate::federation::online(zerod).into_iter().find(|(s, _)| s == short)
}

/// The strip's row for `session` whose browser is on a linked machine: read there (driving, held, stopped).
async fn strip_elsewhere(zerod: &Zerod, session: &str) -> Option<Value> {
    let (short, key) = machine_of(zerod, session)?;
    let id = zerod.browsers.picked(session, None)?;
    let asked = json!({"task": session, "strip": true});
    let rows = crate::federation::ask_peer(zerod, &key, "peerBrowsers", asked, Duration::from_secs(10)).await.ok()?;
    rows.as_array()?.iter().filter_map(|row| suffixed(zerod, &short, row)).find(|row| row["id"] == id.as_str())
}

/// Whether `want` names a browser on a linked machine online (`id@machine`).
pub(super) fn is_elsewhere(zerod: &Zerod, want: &str) -> bool {
    crate::federation::split(want).is_some_and(|(_, short)| crate::federation::online(zerod).iter().any(|(s, _)| s == short))
}

/// A browser picked for `session` (None: only checked) by its id or name here, or as `id@machine`, one a linked machine
/// online lists: its id. One of this machine's own, suffixed, is its own id.
pub(super) async fn pick(zerod: &Zerod, session: Option<&str>, want: &str) -> Result<String, String> {
    let Some((id, short)) = crate::federation::split(want) else { return zerod.browsers.pick_for(session, want) };
    if short == crate::federation::own_short(zerod) {
        return zerod.browsers.pick_for(session, id);
    }
    if !crate::federation::online(zerod).iter().any(|(s, _)| s == short) {
        return zerod.browsers.pick_for(session, want).map_err(|_| format!("No browser {want}: is its machine online?"));
    }
    let rows = browsers_elsewhere(zerod, session.unwrap_or("zero")).await;
    if !rows.iter().any(|row| row["id"] == want) {
        return Err(format!("No browser {want}: browser_list says which are connected"));
    }
    if let Some(session) = session {
        zerod.browsers.choose_elsewhere(session, want);
    }
    Ok(want.to_string())
}

/// The browser elsewhere a task with none of its own here uses: the one the user's default is on a linked machine.
fn default_of(rows: &[Value]) -> Option<String> {
    rows.iter().find(|row| row["used"] == true && row["connected"] == true).and_then(|row| row["id"].as_str().map(String::from))
}

/// The row of browser `id`, paired here, connected on a linked machine.
fn connected_there(rows: &[Value], id: &str) -> Option<String> {
    let there = |row: &&str| row.rsplit_once('@').is_some_and(|(key, _)| key == id);
    rows.iter().filter(|row| row["connected"] == true).filter_map(|row| row["id"].as_str()).find(there).map(String::from)
}

/// Where `session`'s call goes if not here: its pick (or its lead's) on a linked machine, else, with no browser of its
/// own here, the user's default where it's connected, kept as its pick.
async fn elsewhere(zerod: &Zerod, session: &str, lead: Option<&str>) -> Option<String> {
    if let Some(id) = zerod.browsers.picked(session, lead).filter(|id| id.contains('@')) {
        // Its lead's: its own from now on, as a pick here is kept by the call that uses it.
        if zerod.browsers.picked(session, None).as_deref() != Some(id.as_str()) {
            zerod.browsers.choose_elsewhere(session, &id);
        }
        return Some(id);
    }
    if crate::federation::online(zerod).is_empty() {
        return None;
    }
    // Paired here as on every machine (integrations.rs `take_devices`), but connected on a linked one: used there.
    if let Some(id) = zerod.browsers.gone(session, lead) {
        let there = connected_there(&browsers_elsewhere(zerod, session).await, &id);
        if let Some(there) = &there {
            zerod.browsers.choose_elsewhere(session, there);
        }
        return there;
    }
    if zerod.browsers.has_own(session, lead) {
        return None;
    }
    let id = default_of(&browsers_elsewhere(zerod, session).await)?;
    zerod.browsers.choose_elsewhere(session, &id);
    Some(id)
}

/// browser_list: this machine's browsers and every linked machine's, the one the task uses marked.
async fn list(zerod: &Zerod, session: &str, lead: Option<&str>) -> Result<Value, String> {
    let mut rows: Vec<Value> = zerod.browsers.list(Some(session)).as_array().cloned().unwrap_or_default();
    let theirs = browsers_elsewhere(zerod, session).await;
    // One paired here as everywhere, connected on a linked machine alone: listed there.
    rows.retain(|row| row["connected"] == true || row["id"].as_str().is_none_or(|id| connected_there(&theirs, id).is_none()));
    let picked = zerod.browsers.picked(session, lead).filter(|id| id.contains('@'));
    let gone = zerod.browsers.gone(session, lead).and_then(|id| connected_there(&theirs, &id));
    let used = picked.or(gone).or_else(|| (!zerod.browsers.has_own(session, lead)).then(|| default_of(&theirs)).flatten());
    if used.is_some() {
        rows.iter_mut().for_each(|row| row["used"] = json!(false));
    }
    for mut row in theirs {
        row["used"] = json!(used.is_some() && row["id"].as_str() == used.as_deref());
        rows.push(row);
    }
    Ok(json!({"content": [{"type": "text", "text": serde_json::to_string_pretty(&rows).unwrap_or_default()}]}))
}

/// browser_select: a browser here, else one on a linked machine by its id (`id@machine`) or its name there.
async fn select(zerod: &Zerod, session: &str, task: &Value, want: &str) -> Result<Value, String> {
    let mut why = format!("No browser {want}: browser_list says which are connected");
    if !want.contains('@') {
        match zerod.browsers.call(Some(session), task.clone(), "browser_select", json!({"browser": want})).await {
            Err(here) if !crate::federation::online(zerod).is_empty() => why = here,
            said => return said,
        }
    }
    let rows = browsers_elsewhere(zerod, session).await;
    let named = |row: &&Value| row["id"] == want || row["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(want));
    let row = rows.iter().find(named).ok_or(why)?;
    let (id, name) = (row["id"].as_str().unwrap_or(want), row["name"].as_str().unwrap_or(want));
    zerod.browsers.choose_elsewhere(session, id);
    Ok(json!({"content": [{"type": "text", "text": format!("This task uses {name} ({id}) from now on.")}]}))
}

/// A task's call in its browser on a linked machine: made there, as that machine's own task's (`peer`), its files read
/// here first and what it keeps kept here.
async fn call_elsewhere(zerod: &Zerod, session: &str, task: &Value, tool: &str, args: Value, id: &str) -> Result<Value, String> {
    let (browser, short) = crate::federation::split(id).ok_or("Which browser?")?;
    let machine = crate::federation::name(zerod, short);
    let Some((_, key)) = crate::federation::online(zerod).into_iter().find(|(s, _)| s == short) else {
        zerod.browsers.wait(session);
        return Err(format!(
            "{machine} isn't online, so its browser {id} can't be reached. End your turn rather than retrying: Zero tells this task when it's back. Or browser_select another from browser_list."
        ));
    };
    let args = if tool == "browser_upload" { crate::browser::with_files(args)? } else { args };
    let lead = task["window"].as_str().filter(|l| *l != session);
    let asked = json!({"task": session, "name": task["name"], "ticket": task["ticket"], "lead": lead, "browser": browser,
        "tool": tool, "args": args, "consoles": crate::browser::own_consoles()});
    let said = crate::federation::ask_peer(zerod, &key, "peerBrowser", asked, ELSEWHERE).await?;
    let mut answer = zerod.browsers.keep_media(said["answer"].clone(), session);
    if crate::browser::names_tabs(tool)
        && let Some(content) = answer["content"].as_array_mut()
    {
        let name = format!("{} {machine}", said["browser"].as_str().unwrap_or("Chrome"));
        let words = format!("These tabs are in {name} ({id}). Another browser: browser_list, then browser_select or this tool's browser.");
        content.push(json!({"type": "text", "text": words}));
    }
    Ok(answer)
}

/// What a linked machine `key` asks of this one's browsers for one of its tasks (devices::PEER_OPS): the browsers it may
/// use, a call in one, made here as a task of this machine's would make it (its own group, its tabs, Read only and its
/// card, Zero's consoles, the blocked sites), and the words its task is told of it there. The task is named
/// `id@machine` by the link's key: never by what the line says.
pub(crate) async fn peer(zerod: &Zerod, key: &str, op: &str, args: &Value) -> Result<Value, String> {
    if zerod.integrations.devices.level(key).is_none_or(|level| level == crate::devices::Level::Never) {
        return Err("No such device".into());
    }
    let own = |field: &str| args[field].as_str().filter(|t| !t.is_empty() && !t.contains('@')).map(String::from);
    let short = crate::federation::short(key);
    if op == "peerBrowserTold" {
        return told_here(zerod, &short, args);
    }
    let session = format!("{}@{short}", own("task").ok_or("Which task?")?);
    if op == "peerBrowsers" {
        // The task page's strip there: whether a browser here drives the task, holds its tab or stopped it.
        return Ok(if args["strip"] == true { zerod.browsers.strip(Some(&session)) } else { zerod.browsers.list(Some(&session)) });
    }
    // The user's own message to the task there: a browser here they stopped it in may act for it again.
    if args["resume"] == true {
        zerod.browsers.resume(&session);
        return Ok(Value::Null);
    }
    // The task page's Stop, Take over or Hand back there, for the task's tabs here.
    if let Some(action) = args["control"].as_str() {
        return zerod.browsers.control(&session, action).map(|_| Value::Null);
    }
    let machine = crate::federation::name(zerod, &short);
    let label = args["name"].as_str().and_then(crate::devices::plain_name).unwrap_or_else(|| session.clone());
    let lead = own("lead").map(|lead| format!("{lead}@{short}")).unwrap_or_else(|| session.clone());
    let ticket = args["ticket"].as_str().and_then(crate::devices::plain_name);
    let mut task = json!({"session": session, "group": session, "window": lead, "name": label, "state": "working", "ticket": ticket});
    // A browser this machine lists, by its id alone (never a name that opens one, as "firefox" would). Not connected:
    // the call below finds none, and the task waits for it (`connected_again`).
    let listed = zerod.browsers.list(Some(&session));
    if let Some(want) = args["browser"].as_str().filter(|want| listed.as_array().into_iter().flatten().any(|row| row["id"] == *want)) {
        let _ = zerod.browsers.call(Some(&session), task.clone(), "browser_select", json!({"browser": want})).await;
    }
    let tool =
        args["tool"].as_str().filter(|t| !matches!(*t, "browser_list" | "browser_select" | "browser_compare")).ok_or("Which tool?")?;
    let asked = args["args"].clone();
    ended_grants(zerod);
    if let Some((id, name)) = zerod.browsers.needs_grant(&session, &task, tool, &asked) {
        let shown = format!("{label} on {machine}");
        let identity = crate::ask::AgentIdentity {
            name: format!("zerod-{session}"),
            host: machine.clone(),
            label: Some(shown.clone()),
            reference: Some(session.clone()),
            ..Default::default()
        };
        task["once"] = json!(grant(zerod, &session, identity, &shown, &task, &id, &name, tool, &asked).await?);
    }
    let consoles: Vec<&str> = args["consoles"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    task["elsewhere"] = json!({"consoles": consoles});
    let answer = zerod.browsers.call(Some(&session), task, tool, asked).await?;
    Ok(json!({"answer": answer, "browser": zerod.browsers.used(&session).map(|(_, name)| name)}))
}

/// A browser connected here: the tasks waiting for one are told, those here and each linked machine's (which tells its
/// own waiting for one anywhere too).
pub(super) fn connected_again(zerod: &Zerod) {
    let mut elsewhere: std::collections::HashMap<String, Vec<String>> = Default::default();
    for session in zerod.browsers.take_waiting() {
        match crate::federation::split(&session) {
            Some((task, short)) => elsewhere.entry(short.to_string()).or_default().push(task.to_string()),
            None => zerod.daemon.tell_from_zero(&session, BACK),
        }
    }
    // The browsers connected here, by id: a task there that picked one paired on every machine waits for it too.
    let connected: Vec<Value> = zerod
        .browsers
        .list(None)
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["connected"] == true)
        .map(|row| row["id"].clone())
        .collect();
    for (short, key) in crate::federation::online(zerod) {
        let told = json!({"kind": "back", "tasks": elsewhere.remove(&short).unwrap_or_default(), "connected": connected});
        let zerod = zerod.clone();
        tokio::spawn(async move { crate::federation::ask_peer(&zerod, &key, "peerBrowserTold", told, Duration::from_secs(30)).await });
    }
}

/// The linked machine `key`'s link came up: tasks here waiting for a browser there (or for any) are told, if one is
/// connected there now.
pub(crate) async fn linked(zerod: Zerod, key: String) {
    if !zerod.browsers.has_waiting() {
        return;
    }
    let Ok(rows) = crate::federation::ask_peer(&zerod, &key, "peerBrowsers", json!({"task": "zero"}), Duration::from_secs(10)).await else {
        return;
    };
    let connected: Vec<&str> =
        rows.as_array().into_iter().flatten().filter(|row| row["connected"] == true).filter_map(|row| row["id"].as_str()).collect();
    if !connected.is_empty() {
        for task in zerod.browsers.take_waiting_elsewhere(&crate::federation::short(&key), &connected) {
            zerod.daemon.tell_from_zero(&task, BACK)
        }
    }
}

/// The user's own message to `session` here: a browser they stopped it in may act for it again, here or on the linked
/// machine its browser is on.
pub(super) fn resume(zerod: &Zerod, session: &str) {
    zerod.browsers.resume(session);
    let Some(id) = zerod.browsers.picked(session, None) else { return };
    let Some((_, short)) = crate::federation::split(&id) else { return };
    let Some((_, key)) = crate::federation::online(zerod).into_iter().find(|(s, _)| s == short) else { return };
    let (zerod, asked) = (zerod.clone(), json!({"task": session, "resume": true}));
    tokio::spawn(async move { crate::federation::ask_peer(&zerod, &key, "peerBrowser", asked, Duration::from_secs(30)).await });
}

/// What a task on a linked machine (`id@machine`) is told of its browser here: typed (`told_here` writes the words
/// there), sent over the link out to it.
fn told(zerod: &Zerod, session: &str, mut said: Value) {
    let Some((task, short)) = crate::federation::split(session) else { return };
    let Some((_, key)) = crate::federation::online(zerod).into_iter().find(|(s, _)| s == short) else { return };
    said["task"] = json!(task);
    let zerod = zerod.clone();
    tokio::spawn(async move { crate::federation::ask_peer(&zerod, &key, "peerBrowserTold", said, Duration::from_secs(30)).await });
}

/// A card for a call of `session`'s answered with no call waiting on it (desktop.rs `watch`): the task told, here or on
/// its machine.
pub(super) fn card_answered(zerod: &Zerod, session: &str, name: &str, choice: &str) {
    match crate::federation::split(session) {
        Some(_) => told(zerod, session, json!({"kind": "card", "name": name, "choice": choice})),
        None => zerod.daemon.tell_from_zero(session, &format!("The user answered the card for {name}: {choice}. Make the call again.")),
    }
}

/// What the linked machine `machine` tells of its browser to a task here that uses it (`told`): zerod writes every word
/// here, the page's title and addresses only quoted, those of a site the user blocks here left out.
fn told_here(zerod: &Zerod, machine: &str, args: &Value) -> Result<Value, String> {
    let theirs =
        |task: &str| !task.contains('@') && zerod.browsers.picked(task, None).is_some_and(|id| id.ends_with(&format!("@{machine}")));
    if args["kind"] == "back" {
        // A browser connected there: the tasks it was waiting for, and any here waiting for one anywhere.
        let listed = args["tasks"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|t| theirs(t)).map(String::from);
        let connected: Vec<&str> = args["connected"].as_array().into_iter().flatten().filter_map(Value::as_str).take(50).collect();
        let mut tasks: Vec<String> =
            listed.chain(zerod.browsers.take_waiting()).chain(zerod.browsers.take_waiting_elsewhere(machine, &connected)).collect();
        tasks.sort();
        tasks.dedup();
        tasks.iter().for_each(|task| zerod.daemon.tell_from_zero(task, BACK));
        return Ok(Value::Null);
    }
    let task = args["task"].as_str().filter(|t| theirs(t)).ok_or("Not a task here that uses a browser of that machine's")?;
    let blocked: Vec<String> = serde_json::from_value(zerod.browsers.settings()["blocked"].clone()).unwrap_or_default();
    let (tab, title, url) = (args["tab"].as_i64().unwrap_or(0), args["title"].as_str(), args["url"].as_str().unwrap_or(""));
    let urls = |field: &str| -> Vec<String> {
        args[field].as_array().into_iter().flatten().filter_map(Value::as_str).take(200).map(String::from).collect()
    };
    let words = match args["kind"].as_str() {
        Some("held") => crate::browser::held_words(tab, title, url, &blocked),
        Some("handedBack") => {
            let closed = args["closed"].as_bool().unwrap_or(false);
            crate::browser::handed_back_words(tab, title, url, &urls("visited"), &urls("opened"), closed, &blocked)
        }
        Some("card") => {
            use super::desktop::{DENY, FOR_TASK, ONCE};
            let choice = [FOR_TASK, ONCE, DENY].into_iter().find(|c| args["choice"] == *c).ok_or("Which answer?")?;
            let name = args["name"].as_str().and_then(crate::devices::plain_name).ok_or("Which browser?")?;
            let words = format!("The user answered the card for {name}: {choice}. Make the call again.");
            zerod.daemon.tell_from_zero(task, &words);
            return Ok(Value::Null);
        }
        _ => return Err("What is the task told?".into()),
    };
    zerod.daemon.notify_from(task, "zero", &words).map(|_| Value::Null)
}

/// An acting call in a Read only browser: the user's card, Allow once (the browser's id, for this call alone), Allow
/// for this task (its own tabs there, kept until the task ends or the user takes it back in Settings › Browsers), or
/// Deny (refused as Read only refuses). Never asked for a script or an upload (`browser::scripts`), which stay refused.
/// The card names the task by its label (as its other cards do), the browser, and the call's tools and sites in zerod's
/// own words; it goes to the user, never a worker's lead: only the user lifts Read only.
#[allow(clippy::too_many_arguments)]
async fn grant(
    zerod: &Zerod, session: &str, identity: crate::ask::AgentIdentity, label: &str, task: &Value, id: &str, name: &str, tool: &str,
    args: &Value,
) -> Result<Option<String>, String> {
    use super::desktop::{DENY, FOR_TASK, ONCE, approve_as};
    let title = format!("Let {label} act in {name}?");
    let body = format!(
        "{name} is Read only. The task asks to act there: {}. Allow for this task: in its own tabs in {name} until it ends, \
or until you take it back in Settings › Browsers. It can then click, type and navigate there as the accounts signed in, \
and read what the pages show. Scripts and uploads stay blocked, so their cookies and storage stay barred.",
        crate::browser::shown_call(tool, args)
    );
    let allow: super::desktop::Allow = {
        let (browsers, session, id, label) = (zerod.browsers.clone(), session.to_string(), id.to_string(), label.to_string());
        std::sync::Arc::new(move || browsers.grant(&session, &id, &label))
    };
    // The card is this call's (its browser, tool and site): an Allow once answered late goes to the same call made
    // again, never to another.
    let purpose = format!("browser {id} {}", crate::browser::shown_call(tool, args));
    let options = [FOR_TASK, ONCE, DENY];
    match approve_as(zerod, session, identity, &purpose, &format!("acting in {name}"), &title, &body, None, &options, Some(allow)).await? {
        FOR_TASK => {
            zerod.browsers.grant(session, id, label);
            Ok(None)
        }
        ONCE => Ok(Some(id.to_string())),
        _ => {
            zerod.browsers.refused(Some(session), task, tool, "lookOnly", args);
            Err(format!("The user declined this on its card. {}", crate::browser::look_only_words(name)))
        }
    }
}

/// A grant ends with its task: those of tasks archived or gone dropped. A linked machine's task's (`id@machine`) holds
/// while that machine is linked above Never. ponytail: not when that task ends there; until this zerod restarts, or the
/// user takes it back in Settings › Browsers.
fn ended_grants(zerod: &Zerod) {
    let daemon = &zerod.daemon;
    let linked: Vec<String> = zerod
        .integrations
        .devices
        .list()
        .into_iter()
        .filter(|d| d.kind == crate::devices::Kind::Mac && d.level != crate::devices::Level::Never)
        .map(|d| crate::federation::short(&d.key))
        .collect();
    zerod.browsers.keep_grants(|session| match crate::federation::split(session) {
        Some((_, machine)) => linked.iter().any(|m| m == machine),
        None => daemon.session(session).is_ok() && !daemon.is_archived(session),
    });
}

/// Zero Browser started if it isn't, its socket served as one more connection: its pid.
pub(super) fn start_zero_browser(zerod: &Zerod) -> Result<i32, String> {
    let zero_browser = zerod.browsers.zero_browser().ok_or("Zero Browser isn't in this Zero")?;
    #[cfg(windows)]
    return zero_browser.ensure();
    #[cfg(unix)]
    let serving = zerod.clone();
    #[cfg(unix)]
    zero_browser.ensure(move |stream| {
        let _ = stream.set_nonblocking(true);
        if let Ok(stream) = tokio::net::UnixStream::from_std(stream) {
            super::connection::serve_one(serving, stream);
        }
    })
}

/// Chrome's native host installed for this zerod, and where Zero for Chrome is to load from.
fn setup() -> Result<Value, String> {
    let zerod_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let manifest = crate::browser::install(&zerod_exe)?;
    let extension =
        zerod_exe.parent().and_then(|macos| macos.parent()).map(|contents| contents.join("Resources/chrome")).unwrap_or_default();
    Ok(json!({"manifest": manifest, "extension": extension, "id": crate::browser::EXTENSION}))
}

/// In auto mode, a site new to the task gets a second opinion before the task may open it: a one-shot run of the task's
/// own CLI. A refusal stands unless the user approved the site through an ask (`zero approve`, whose id the agent passes
/// as `approval`). ponytail: only browser_navigate is reviewed; a click that leaves for another site isn't.
async fn review(zerod: &Zerod, conversation: &crate::model::Conversation, tool: &str, args: &Value) -> Result<(), String> {
    if tool != "browser_navigate" || conversation.permissions != crate::model::Permissions::Auto {
        return Ok(());
    }
    let Some(site) = args["url"].as_str().and_then(crate::browser::site) else { return Ok(()) };
    if zerod.browsers.allowed(&conversation.id, &site) {
        return Ok(());
    }
    if let Some(approval) = args["approval"].as_str() {
        let approved = zerod.inbox.asks().iter().any(|ask| {
            ask.id.eq_ignore_ascii_case(approval)
                && ask.kind == crate::ask::AskKind::Approve
                && ask.state == crate::ask::AskState::Answered
                && format!("{} {}", ask.title, ask.body).to_lowercase().contains(&site)
        });
        if !approved {
            return Err(format!(
                "Ask {approval} isn't the user's approval of {site}: it must be an approve they said yes to, naming {site}"
            ));
        }
        zerod.browsers.allow(&conversation.id, &site);
        return Ok(());
    }
    // A dev zerod never starts an agent's CLI on its own: it would run under the dev home, or reach the user's account.
    if cfg!(feature = "dev") {
        return Ok(());
    }
    let (asker, asked) = super::asked(&zerod.daemon, conversation);
    let prompt = crate::browser::review_prompt(asker, &asked, args["url"].as_str().unwrap_or_default());
    let verdict = match super::ask_reviewer(&zerod.daemon, conversation, &prompt).await {
        Ok((Some(0), printed)) => crate::browser::verdict(&printed),
        Ok(_) => Err("it didn't finish".into()),
        Err(why) => Err(why),
    };
    match verdict {
        Ok(_) => {
            zerod.browsers.allow(&conversation.id, &site);
            Ok(())
        }
        Err(why) => Err(format!(
            "Zero's reviewer didn't allow {site}: {}. If the task needs it, ask the user with zero approve \"Open {site} in Chrome\" and pass the ask's id as approval",
            why.trim_end_matches('.')
        )),
    }
}

/// What the user asked a task first, and what they asked last (a long task's current work is in the latter), for a
/// reviewer: the user's own words, never an agent's or Zero's.
pub(crate) fn users_words(daemon: &crate::daemon::Daemon, conversation: &crate::model::Conversation) -> String {
    let full = daemon.session(&conversation.id).map(|s| s.snapshot()).unwrap_or_else(|_| conversation.clone());
    let yours: Vec<String> = full
        .items
        .iter()
        .filter_map(|item| match &item.kind {
            crate::model::ItemKind::User { text, .. } if crate::model::from(text).is_none() => {
                Some(text.chars().take(600).collect::<String>())
            }
            _ => None,
        })
        .collect();
    match (yours.first(), yours.last()) {
        (Some(first), Some(last)) if first != last => format!("{first}\" and most recently: \"{last}"),
        (Some(first), _) => first.clone(),
        _ => String::new(),
    }
}

/// A browser's own ops, for the browser `id` attached on the connection (connection.rs): the open tasks a tab can be
/// given to, a tab of the user's given to one, and Stop on one it drives. zerod writes every word a task is told: the
/// page's title and address are only quoted, on one line each.
/// `remote`: the browser links from elsewhere (the relay), so its links go to the console, not this machine's page.
pub(super) async fn own_op(zerod: &Zerod, id: &str, op: &str, asked: &Value, remote: bool) -> Result<Value, String> {
    let base = crate::browser::page_base(remote, crate::browser::local_port());
    match op {
        "browserTasks" => {
            let open = zerod.board().into_iter().filter(|row| row.online || json!(row.state) != json!("offline"));
            let row = |row: crate::board::Row| {
                let link = crate::browser::task_link(base.as_deref(), &row.session);
                json!({"session": row.session, "name": row.task, "link": link})
            };
            Ok(json!(open.map(row).collect::<Vec<_>>()))
        }
        // The popup's links into Zero's page: Settings › Browsers, where the user sets this browser up.
        "browserLinks" => Ok(json!({"settings": base.map(|base| format!("{base}/settings/browsers"))})),
        // The popup's Read only: this browser's own switch on, never off (that's the user's, in Zero) and never another's.
        "browserLookOnlyOn" => zerod.browsers.save_settings(&json!({"lookOnly": {id: true}})).map(|_| Value::Null),
        "browserGiveTab" => {
            let session = zerod.daemon.resolve(asked["session"].as_str().ok_or("Which task?")?)?;
            let tab = asked["tab"].as_i64().ok_or("Which tab?")?;
            let url = asked["url"].as_str().filter(|u| u.starts_with("https://") || u.starts_with("http://")).ok_or("A web page's tab")?;
            let url: String = url.chars().filter(|c| !c.is_whitespace() && !c.is_control()).take(2000).collect();
            let title = asked["title"].as_str().and_then(crate::devices::plain_name).unwrap_or_else(|| "Untitled".into());
            let text = if zerod.browsers.is_look_only(id) {
                format!(
                    "The user gave you a Chrome tab to read: tab {tab}, \"{title}\" ({url}). This browser is Read only: read it with browser_read, browser_text, browser_find or a screenshot, never act in it; browser_tab_close gives it back."
                )
            } else {
                format!(
                    "The user gave you a Chrome tab to use: tab {tab}, \"{title}\" ({url}). Use it with the browser_ tools; browser_tab_close gives it back."
                )
            };
            zerod.daemon.notify_from(&session, "zero", &text)?;
            zerod.browsers.drive(id, &session);
            Ok(Value::Null)
        }
        "browserStop" => {
            let session = asked["session"].as_str().ok_or("Which task?")?;
            if !zerod.browsers.drives(id, session) {
                return Err("This browser doesn't drive that task".into());
            }
            zerod.browsers.stop(session);
            // A linked machine's task: stopped there, as Stop in Zero stops it.
            if let Some((_, machine)) = crate::federation::split(session) {
                let stop = json!({"op": "interrupt", "session": session});
                return crate::federation::forward(zerod, machine, stop, crate::devices::Level::Work).await.map(|_| Value::Null);
            }
            zerod.daemon.interrupt(session).await.map(|_| Value::Null)
        }
        // How many tabs each task has open in this browser (its groups' and those given it), on attach and as they
        // open and close: a task drives it, for the strip, while it has one.
        "browserOpenTabs" => {
            let tabs = asked["tabs"]
                .as_object()
                .filter(|t| t.len() <= 500)
                .ok_or("tabs: each task's session and how many of its tabs are open")?;
            let counts = tabs.iter().map(|(session, n)| Some((session.clone(), n.as_u64()?))).collect::<Option<_>>();
            zerod.browsers.open_tabs(id, counts.ok_or("tabs: each count a whole number")?);
            Ok(Value::Null)
        }
        // The user took over a tab of the task's, or handed it back: told in zerod's words, the page only quoted.
        "browserHeld" | "browserHandBack" => {
            let session = asked["session"].as_str().ok_or("Which task?")?;
            if !zerod.browsers.drives(id, session) {
                return Err("This browser doesn't drive that task".into());
            }
            let tab = asked["tab"].as_i64().ok_or("Which tab?")?;
            let blocked: Vec<String> = serde_json::from_value(zerod.browsers.settings()["blocked"].clone()).unwrap_or_default();
            let (title, url) = (asked["title"].as_str(), asked["url"].as_str().unwrap_or(""));
            let urls = |field: &str| -> Vec<String> {
                asked[field].as_array().into_iter().flatten().filter_map(Value::as_str).take(200).map(String::from).collect()
            };
            // The strip shows the title, never one of a page the user blocks.
            let shown = title.filter(|_| crate::browser::told_url(url, &blocked).is_some()).and_then(crate::devices::plain_name);
            zerod.browsers.held(session, tab, (op == "browserHeld").then(|| shown.unwrap_or_else(|| "Untitled".into())));
            let closed = asked["closed"].as_bool().unwrap_or(false);
            // A linked machine's task: told there in that zerod's words, of what this one's blocked sites leave.
            if crate::federation::split(session).is_some() {
                let shown = |url: &str| crate::browser::told_url(url, &blocked).is_some();
                let kept = |field: &str| urls(field).into_iter().filter(|u| shown(u)).collect::<Vec<_>>();
                let kind = if op == "browserHeld" { "held" } else { "handedBack" };
                let (title, url) = if shown(url) { (title, url) } else { (None, "") };
                let said = json!({"kind": kind, "tab": tab, "title": title, "url": url, "visited": kept("visited"), "opened": kept("opened"),
                    "closed": closed});
                told(zerod, session, said);
                return Ok(Value::Null);
            }
            let text = match op {
                "browserHeld" => crate::browser::held_words(tab, title, url, &blocked),
                _ => crate::browser::handed_back_words(tab, title, url, &urls("visited"), &urls("opened"), closed, &blocked),
            };
            zerod.daemon.notify_from(session, "zero", &text).map(|_| Value::Null)
        }
        other => unknown(other),
    }
}
