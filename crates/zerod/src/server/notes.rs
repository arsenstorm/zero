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
    let task = request.session.as_deref().and_then(|id| daemon.get(id));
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
        && let Some(task) = daemon.get(id)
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
