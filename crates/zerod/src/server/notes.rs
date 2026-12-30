//! Notes over the socket: scratchpads, later's things to come back to, and loops.

use serde_json::{Value, json};

use super::{Request, Zerod, unknown};

pub(super) fn handle(zerod: &Zerod, request: Request) -> Result<Value, String> {
    match request.op.as_str() {
        "pad" => pad(zerod, &request),
        // A trashed pad deleted for good: the user's alone (APP_ONLY), so an agent's tools go no further than the trash.
        "padPurge" => {
            let args = request.args.clone().unwrap_or(json!({}));
            zerod.pads.purge(args["pad"].as_str().ok_or("Which scratchpad?")?)?;
            let _ = zerod.notices.send("pads");
            Ok(json!({"purged": true}))
        }
        "later" => later(zerod, &request),
        // Loops: named instructions, by name; listed for a workspace, or all.
        "loops" => {
            let here = request.workspace.as_ref().and_then(Value::as_str);
            let all = zerod.loops.list().into_iter().map(|l| placed(zerod, l));
            Ok(json!(all.filter(|l| here.is_none_or(|w| l.workspace == w)).collect::<Vec<_>>()))
        }
        "loop" => zerod.loops.read(request.name.as_deref().ok_or("Which loop?")?).map(|l| json!(placed(zerod, l))),
        "saveLoop" => {
            let saved = zerod.loops.save_as(
                request.name.as_deref().ok_or("A loop needs a name")?,
                request.description.as_deref().unwrap_or(""),
                request.body.as_deref().unwrap_or(""),
                request.workspace.as_ref().and_then(Value::as_str),
                request.new,
            )?;
            crate::shared::loop_written(zerod, &saved.name);
            let _ = zerod.notices.send("loops");
            Ok(json!(placed(zerod, saved)))
        }
        "deleteLoop" => {
            let name = request.name.as_deref().ok_or("Which loop?")?;
            zerod.loops.delete(name)?;
            crate::shared::loop_written(zerod, name);
            let _ = zerod.notices.send("loops");
            Ok(Value::Null)
        }
        other => unknown(other),
    }
}

/// `zero loop save` and `zero loop remove`: a loop to add, change or remove, for the user to approve, and what the card
/// shows of it (the new text, a diff of the old and the new, or the text that goes). Refused before any card where
/// saving it would be: a name that isn't one, a body that leads back to itself, a loop that isn't there to remove,
/// a change that changes no line.
pub(super) fn loop_ask(
    zerod: &Zerod, args: &Value, conversation: &crate::model::Conversation, agent: crate::ask::AgentIdentity, ttl: i64,
) -> Result<(crate::ask::Ask, Value), String> {
    use crate::loops::{line_diff, printed, unprinted};
    let name = args["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("Which loop? name")?;
    let old = zerod.loops.read(name).ok().map(|l| printed(&l.description, &l.body));
    let (title, yes, shown, change) = if args["tool"] == "loop_remove" {
        let old = old.ok_or_else(|| format!("No loop named {name}"))?;
        (format!("Remove the loop {name}?"), "Remove it", old.clone(), json!({"name": name, "old": old, "remove": true}))
    } else {
        let text = args["text"].as_str().ok_or("Save what? text")?;
        let (description, body) = match args["description"].as_str() {
            Some(description) => (description.trim().to_string(), text.to_string()),
            None => unprinted(text)?,
        };
        // A file ends in a newline the body never had (`zero loop x > f` prints one): kept as each save would grow it.
        let body = body.trim_end_matches(['\n', '\r']).to_string();
        zerod.loops.check(name, &body)?;
        let new = printed(&description, &body);
        let mut change = json!({"name": name, "description": description, "body": body, "old": old});
        match &old {
            Some(old) => {
                let diff = line_diff(old, &new);
                if !diff.lines().any(|l| l.starts_with(['+', '-'])) {
                    return Err(format!("@{name} is already that: nothing to change"));
                }
                (format!("Change the loop {name}?"), "Change it", diff, change)
            }
            None => {
                // A new one is the asking task's workspace's; a change keeps the one it's in.
                change["workspace"] = json!(zerod.daemon.workspace_of(conversation));
                (format!("Add the loop {name}?"), "Add it", new, change)
            }
        }
    };
    let mut ask = crate::ask::Ask::new(crate::ask::AskKind::Approve, &title, agent, ttl);
    // What's approved, as every card shows it (the page and the Mac alike): the text, or the diff, whole.
    ask.command = Some(shown);
    ask.options = [yes, "Reject", "Something else…"].map(String::from).to_vec();
    Ok((ask, change))
}

/// What the user's Yes on a loop's card does: the save or removal, if the loop is still as the card showed it.
pub(super) fn on_loop_cards(zerod: &Zerod) {
    let looper = zerod.clone();
    zerod.inbox.on_loop(std::sync::Arc::new(move |ask| {
        let zerod = looper.clone();
        Box::pin(async move { approved_loop(&zerod, &ask.loop_change.ok_or("No loop in it")?) })
    }));
}

fn approved_loop(zerod: &Zerod, change: &Value) -> Result<String, String> {
    let name = change["name"].as_str().ok_or("No loop in it")?;
    let now = zerod.loops.read(name).ok().map(|l| crate::loops::printed(&l.description, &l.body));
    if now.as_deref() != change["old"].as_str() {
        return Err(format!("Not done: @{name} changed since you asked. Read it again (zero loop {name}) and ask again."));
    }
    let said = if change["remove"] == true {
        zerod.loops.delete(name)?;
        format!("Removed @{name}.")
    } else {
        let text = |key: &str| change[key].as_str().unwrap_or("");
        let workspace = change["workspace"].as_str();
        zerod.loops.save_as(name, text("description"), text("body"), workspace, now.is_none()).map_err(|e| format!("Not saved: {e}"))?;
        format!("Saved @{name}.")
    };
    crate::shared::loop_written(zerod, name);
    let _ = zerod.notices.send("loops");
    Ok(said)
}

/// A loop in the workspace it was put in, or Zero's if that's gone.
fn placed(zerod: &Zerod, mut found: crate::loops::Loop) -> crate::loops::Loop {
    found.workspace = zerod.daemon.workspaces.of(Some(&found.workspace));
    found
}

/// A scratchpad tool called, subscribers told of a change. An agent's pads are made and listed in its task's workspace
/// unless it names another, and its list says which workspaces there are.
fn pad(zerod: &Zerod, request: &Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    let tool = request.tool.as_deref().ok_or("Which scratchpad tool?")?;
    let mut args = request.args.clone().unwrap_or(json!({}));
    let task = request.session.as_deref().and_then(|id| daemon.summary(id));
    if matches!(tool, "create" | "list")
        && args["workspace"].is_null()
        && let (Some(task), Some(fields)) = (&task, args.as_object_mut())
    {
        fields.insert("workspace".into(), json!(daemon.workspace_of(task)));
    }
    // Named as an agent knows it, or refused: a workspace that isn't would read as Zero's.
    if matches!(tool, "create" | "list" | "move" | "place")
        && let Some(named) = args["workspace"].as_str()
    {
        args["workspace"] = json!(daemon.workspaces.find(named)?);
    }
    let mut result = crate::pads::call(&zerod.pads, tool, &args, &|w| daemon.workspaces.of(Some(w)));
    if tool == "list"
        && task.is_some()
        && let Ok(listed) = &mut result
    {
        listed["workspaces"] = daemon.workspaces.list().iter().map(|w| json!({"id": w.id, "name": w.name})).collect();
    }
    // Reads say no change: the trash read once did, and every open page read again, round and round.
    if result.is_ok() && !matches!(tool, "list" | "read" | "find" | "trash") {
        let touched = result.as_ref().ok().and_then(|r| r["id"].as_str().map(str::to_string));
        if let Some(id) = touched.or_else(|| args["pad"].as_str().map(|p| crate::pads::parse_link(p).0)) {
            crate::shared::pad_written(zerod, &id);
        }
        if tool == "folder"
            && let Ok(done) = &result
        {
            match (done["made"].as_str(), done["removed"].as_str()) {
                (Some(made), _) => crate::shared::pad_folder_written(zerod, made, false),
                (_, Some(removed)) => crate::shared::pad_folder_written(zerod, removed, true),
                _ => {}
            }
        }
        let _ = zerod.notices.send("pads");
    }
    result
}

/// Later: things to come back to. Saved from a task, it knows which, and the task's name and workspace then.
fn later(zerod: &Zerod, request: &Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    let tool = request.tool.as_deref().ok_or("Which later tool?")?;
    let mut args = request.args.clone().unwrap_or(json!({}));
    if let (Some(id), Some(fields)) = (request.session.as_deref(), args.as_object_mut())
        && let Some(task) = daemon.summary(id)
    {
        if tool == "save" {
            fields.insert("from".into(), json!(id));
            fields.insert("task".into(), json!(crate::bridge::label(&task)));
            fields.insert("workspace".into(), json!(daemon.workspace_of(&task)));
        } else if tool == "edit" {
            fields.insert("by".into(), json!(id));
        }
    }
    // A task saved whole, its item deleted: back on the board, rather than kept off it with nothing to bring it back.
    let saved =
        (tool == "delete").then(|| args["item"].as_str().and_then(|i| zerod.later.view(i, None).ok()).and_then(|i| i.resume)).flatten();
    let result = crate::later::call(&zerod.later, tool, &args);
    if result.is_ok()
        && let Some(session) = saved
    {
        let daemon = daemon.clone();
        tokio::spawn(async move { daemon.bring_back(&session).await });
    }
    if result.is_ok() && !matches!(tool, "list" | "view") {
        let touched = result.as_ref().ok().and_then(|r| r["id"].as_str().map(str::to_string));
        if let Some(id) = touched.or_else(|| args["item"].as_str().map(crate::later::parse)) {
            crate::shared::later_written(zerod, &id);
        }
        let _ = zerod.notices.send("later");
    }
    result
}
