//! Integrations over the socket: who each is connected as, connecting Linear and Slack, and agents' calls through
//! those connections (`zero slack`, `zero linear`): reads as they are, writes only once the user lets agents make
//! them, each approved by the user first.

use serde_json::{Value, json};

use super::{Request, Settings, Zerod, unknown};
use crate::ask::{Ask, AskKind, AskState};

pub(super) async fn handle(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let integrations = &zerod.integrations;
    let state = || state_of(integrations);
    match request.op.as_str() {
        "integrations" => {
            // The repositories gh can see, asked for again in the background now and then: never waited on here.
            if integrations.github_account().await.is_some() {
                let integrations = integrations.clone();
                tokio::spawn(async move { integrations.refresh_github_repos(crate::now().max(0) as u64).await });
            }
            Ok(state())
        }
        "linearTeams" => {
            integrations.refresh_linear_teams().await?;
            Ok(state())
        }
        "connectLinear" => integrations.connect_linear().await.map(|url| json!({"url": url})),
        "disconnectLinear" => integrations.disconnect_linear().map(|_| state()),
        "connectSlack" => {
            integrations.connect_slack(request.token.as_deref().ok_or("Slack's user token (xoxp-…)")?).await?;
            Ok(state())
        }
        "disconnectSlack" => integrations.disconnect_slack(request.team.as_deref().ok_or("Which Slack workspace?")?).map(|_| state()),
        "refreshSlack" => {
            integrations.refresh_slack().await?;
            Ok(state())
        }
        "slack" => slack(zerod, &request).await,
        "linear" => linear(zerod, &request).await,
        other => unknown(other),
    }
}

/// `zero slack <method> [key=value…]`: a Web API method, its parameters, the workspace, and an approval for a write.
async fn slack(zerod: &Zerod, request: &Request) -> Result<Value, String> {
    let args = request.args.clone().unwrap_or_default();
    let method = args["method"].as_str().filter(|m| !m.is_empty()).ok_or("Which Slack method? Such as conversations.history")?;
    let params: Vec<(String, String)> = args["params"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), value.as_str().map_or_else(|| value.to_string(), String::from)))
        .collect();
    let workspace = args["workspace"].as_str().filter(|w| !w.is_empty());
    if !crate::integrations::slack_reads(method) {
        let shown: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let call = format!("{method}{}\n{}", workspace.map(|w| format!(" (in {w})")).unwrap_or_default(), shown.join("\n"));
        let allowed = zerod.integrations.writes().slack_posts;
        let why = format!("{method} isn't one of the Slack methods agents may call to read");
        permit(
            zerod,
            request,
            &args,
            Write {
                allowed,
                setting: "Settings › Slack › Let agents post",
                title: "Post to Slack?".into(),
                said: None,
                preview: None,
                linear: None,
                touches: vec![],
                from: None,
                why,
                call,
            },
        )?;
    }
    zerod.integrations.slack_for_agent(workspace, method, &params).await
}

/// `zero linear '<graphql>' [--variables JSON]`: a query, or with the user's leave, a mutation.
async fn linear(zerod: &Zerod, request: &Request) -> Result<Value, String> {
    let args = request.args.clone().unwrap_or_default();
    let query = args["query"].as_str().map(str::trim).filter(|q| !q.is_empty()).ok_or("Which GraphQL query?")?;
    let variables = Some(&args["variables"]).filter(|v| !v.is_null());
    if crate::integrations::changes_linear(query) {
        let call = match variables {
            Some(variables) => format!("{query}\n\nvariables: {variables}"),
            None => query.to_string(),
        };
        let allowed = zerod.integrations.writes().linear_changes;
        let why = "It's a mutation".to_string();
        // A change said in words when Zero can name its issue and all it gives (one read); else the call as it is.
        let said = if allowed && args["approval"].is_null() { said(zerod, query, &args["variables"]).await } else { None };
        let setting = "Settings › Linear › Let agents make changes";
        let write = match said {
            Some(said) => Write {
                allowed,
                setting,
                title: said.title,
                said: Some(said.body),
                preview: said.preview,
                linear: Some(said.linear),
                touches: said.touches,
                from: said.from,
                why,
                call,
            },
            None => Write {
                allowed,
                setting,
                title: "Change Linear?".into(),
                said: None,
                preview: None,
                linear: None,
                touches: vec![],
                from: None,
                why,
                call,
            },
        };
        if let Some(approval) = args["approval"].as_str() {
            still_shown(zerod, approval).await?;
        }
        permit(zerod, request, &args, write)?;
        // Spent: kept only for an approval not yet made (asked early, it's checked again when it is).
        if let Some(approval) = args["approval"].as_str() {
            SHOWN.lock().unwrap().remove(approval);
        }
    }
    zerod.integrations.linear_for_agent(query, variables).await
}

/// A Linear change in words: its approval's title and body, what it writes (a comment's Markdown), and what will come
/// back of it as the task's own.
struct Said {
    title: String,
    body: String,
    preview: Option<String>,
    /// What a card draws of it (Ask::linear): the issue, and the comment, move and fields it changes.
    linear: Value,
    touches: Vec<crate::following::own::Touch>,
    /// A move's issue and the state the approval showed it in: made only while it's still there.
    from: Option<(String, String)>,
}

/// A Linear change in words, its issue and every id it gives named by Linear (one read): an issue's update and a comment
/// on it, either or both, a comment's edit, or a link. None for anything Zero can't say whole, or Linear doesn't name.
async fn said(zerod: &Zerod, query: &str, variables: &Value) -> Option<Said> {
    use crate::integrations::LinearChange;
    let changes = crate::integrations::linear_changes(query, variables)?;
    match changes.as_slice() {
        [LinearChange::CommentEdit { comment, body }] => return edited(zerod, comment, body).await,
        [LinearChange::Link { issue, url, title }] => return linked(zerod, issue, url, title.as_deref()).await,
        _ => {}
    }
    let update = changes.iter().find_map(|c| match c {
        LinearChange::Update { issue, input } => Some((issue, input)),
        _ => None,
    });
    let comment = changes.iter().find_map(|c| match c {
        LinearChange::Comment { issue, parent, body } => Some((issue.as_ref(), parent.as_ref(), body)),
        _ => None,
    });
    if changes.len() != usize::from(update.is_some()) + usize::from(comment.is_some()) {
        return None;
    }
    changed(zerod, update, comment).await
}

/// The issue's fields an update may change and still be said in words.
const SAID_FIELDS: [&str; 11] = [
    "stateId",
    "title",
    "description",
    "assigneeId",
    "labelIds",
    "addedLabelIds",
    "removedLabelIds",
    "priority",
    "projectId",
    "dueDate",
    "estimate",
];

/// Linear's priorities by number, as it names them.
const PRIORITIES: [&str; 5] = ["No priority", "Urgent", "High", "Medium", "Low"];

/// What an issue is read as, to say a change of it.
const ISSUE: &str = "identifier title url description priority dueDate estimate state { name type color } assignee { name } \
                     project { name } labels { nodes { name } }";

/// An issue's update and a comment on it (or a reply), either or both, in words.
async fn changed(
    zerod: &Zerod, update: Option<(&String, &serde_json::Map<String, Value>)>, comment: Option<(Option<&String>, Option<&String>, &String)>,
) -> Option<Said> {
    use crate::following::own;
    let given = update.map(|u| u.0).or(comment.and_then(|c| c.0));
    if let (Some((a, _)), Some((Some(b), ..))) = (update, comment)
        && a != b
    {
        return None;
    }
    let parent = comment.and_then(|c| c.1);
    let empty = serde_json::Map::new();
    let input = update.map_or(&empty, |u| u.1);
    if input.keys().any(|k| !SAID_FIELDS.contains(&k.as_str())) {
        return None;
    }
    let ids = |key: &str| -> Option<Vec<String>> {
        input.get(key).map_or(Some(vec![]), |v| v.as_array()?.iter().map(|id| id.as_str().map(String::from)).collect())
    };
    let (set, added, removed) = (ids("labelIds")?, ids("addedLabelIds")?, ids("removedLabelIds")?);
    // One read: the issue as it is (or the replied-to comment's), and each id the change gives, named.
    let (mut params, mut reads, mut asked) = (vec![], vec![], json!({}));
    let mut read = |name: &str, kind: &str, part: String, value: Value| {
        params.push(format!("${name}: {kind}"));
        reads.push(part);
        asked[name] = value;
    };
    if let Some(issue) = given {
        read("i", "String!", format!("issue(id: $i) {{ {ISSUE} }}"), json!(issue));
    }
    if let Some(parent) = parent {
        read("p", "String!", format!("parent: comment(id: $p) {{ body issue {{ {ISSUE} }} }}"), json!(parent));
    }
    let id_of = |key: &str| input.get(key).and_then(Value::as_str);
    if let Some(state) = id_of("stateId") {
        read("s", "String!", "workflowState(id: $s) { name type color }".into(), json!(state));
    }
    if let Some(user) = id_of("assigneeId") {
        read("a", "String!", "user(id: $a) { name }".into(), json!(user));
    }
    if let Some(project) = id_of("projectId") {
        read("r", "String!", "project(id: $r) { name }".into(), json!(project));
    }
    let labels: Vec<&String> = set.iter().chain(&added).chain(&removed).collect();
    if !labels.is_empty() {
        read("l", "[ID!]", "issueLabels(filter: {id: {in: $l}}) { nodes { id name } }".into(), json!(labels));
    }
    let query = format!("query({}) {{ {} }}", params.join(", "), reads.join(" "));
    let answer = zerod.integrations.linear_for_agent(&query, Some(&asked)).await.ok()?;
    let data = &answer["data"];
    let named = if given.is_some() { &data["issue"] } else { &data["parent"]["issue"] };
    let id = named["identifier"].as_str()?;
    if parent.is_some() && data["parent"]["issue"]["identifier"].as_str() != Some(id) {
        return None;
    }

    // Each field it changes, from and to, as Linear names them (null: none).
    let mut fields: Vec<(&str, Value, Value)> = vec![];
    let shown = |v: &Value| match v {
        Value::String(s) if s.is_empty() => Value::Null,
        Value::Null | Value::String(_) => v.clone(),
        other => json!(other.to_string()),
    };
    let to_name = |key: &str, named: &Value| -> Option<Value> {
        match input.get(key)? {
            Value::Null => Some(Value::Null),
            _ => named["name"].as_str().map(|n| json!(n)),
        }
    };
    for (key, name) in [("title", "Title"), ("description", "Description")] {
        if let Some(to) = input.get(key) {
            fields.push((name, shown(&named[key]), shown(to)));
        }
    }
    if input.contains_key("assigneeId") {
        fields.push(("Assignee", named["assignee"]["name"].clone(), to_name("assigneeId", &data["user"])?));
    }
    if !labels.is_empty() || input.contains_key("labelIds") {
        let name = |id: &String| -> Option<String> {
            let nodes = data["issueLabels"]["nodes"].as_array()?;
            nodes.iter().find(|n| n["id"] == id.as_str())?["name"].as_str().map(String::from)
        };
        let before: Vec<String> =
            named["labels"]["nodes"].as_array().into_iter().flatten().filter_map(|n| n["name"].as_str().map(String::from)).collect();
        let after: Vec<String> = if input.contains_key("labelIds") {
            set.iter().map(name).collect::<Option<_>>()?
        } else {
            let (added, removed): (Vec<String>, Vec<String>) =
                (added.iter().map(name).collect::<Option<_>>()?, removed.iter().map(name).collect::<Option<_>>()?);
            let kept = before.iter().filter(|l| !removed.contains(l)).cloned();
            kept.chain(added.into_iter().filter(|l| !before.contains(l))).collect()
        };
        let mut after = after;
        after.sort_by_key(|l| before.iter().position(|b| b == l).unwrap_or(usize::MAX));
        let list = |l: &[String]| if l.is_empty() { Value::Null } else { json!(l.join(", ")) };
        fields.push(("Labels", list(&before), list(&after)));
    }
    if let Some(to) = input.get("priority") {
        let word = |v: &Value| v.as_f64().filter(|p| p.fract() == 0.0 && (0.0..=4.0).contains(p)).map(|p| json!(PRIORITIES[p as usize]));
        fields.push(("Priority", word(&named["priority"]).unwrap_or(Value::Null), word(to)?));
    }
    if input.contains_key("projectId") {
        fields.push(("Project", named["project"]["name"].clone(), to_name("projectId", &data["project"])?));
    }
    for (key, name) in [("dueDate", "Due date"), ("estimate", "Estimate")] {
        if let Some(to) = input.get(key) {
            fields.push((name, shown(&named[key]), shown(to)));
        }
    }
    let state = match id_of("stateId") {
        Some(_) => Some((&named["state"], &data["workflowState"], data["workflowState"]["name"].as_str()?)),
        None if input.contains_key("stateId") => return None,
        None => None,
    };
    let changes = fields.len() + usize::from(state.is_some());

    let mut linear = card(named);
    let mut touches = vec![];
    let title = named["title"].as_str()?;
    let mut body = format!("{id} {title}");
    if let Some((from, to, name)) = state {
        let shape = |s: &Value| json!({"name": s["name"], "type": s["type"], "color": s["color"]});
        linear["state"] = json!({"from": shape(from), "to": shape(to)});
        body += &format!(": {} → {name}", from["name"].as_str()?);
        touches.push(own::linear_state(id, name));
    }
    body += ".";
    for (name, from, to) in &fields {
        let words = |v: &Value| v.as_str().unwrap_or("none").to_string();
        let long = |v: &Value| v.as_str().is_some_and(|s| s.contains('\n') || s.chars().count() > 120);
        body +=
            &if long(from) || long(to) { format!(" {name}: new text.") } else { format!(" {name}: {} → {}.", words(from), words(to)) };
        // As the issue's follow names the field, and what its event ends with (labels and text say no "→").
        let (kind, to) = match *name {
            "Title" => ("title", Some(words(to))),
            "Description" => ("description", None),
            "Assignee" => ("assignee", Some(words(to))),
            "Labels" => ("labels", None),
            "Priority" => ("priority", Some(words(to))),
            "Project" => ("project", Some(words(to))),
            "Due date" => ("due", Some(words(to))),
            _ => ("estimate", Some(words(to))),
        };
        touches.push(own::linear_field(id, kind, to.as_deref()));
    }
    if let Some(parent) = parent.and(data["parent"]["body"].as_str()) {
        fields.insert(0, ("Reply to", Value::Null, json!(parent)));
        body += &format!(" A reply to: “{}”.", parent.chars().take(200).collect::<String>());
    }
    let mut does = vec![];
    if let Some((_, parent, text)) = comment {
        does.push(if parent.is_some() { "posts this reply" } else { "posts this comment" });
        linear["comment"] = json!(text);
        touches.push(own::linear_comment(id, text));
    }
    match changes {
        0 => {}
        1 => does.push("makes this change"),
        _ => does.push("makes these changes"),
    }
    body += &format!(" The task {} through Zero's connection once you approve it.", does.join(" and "));
    if !fields.is_empty() {
        linear["fields"] = fields.iter().map(|(name, from, to)| json!({"name": name, "from": from, "to": to})).collect();
    }
    let to = state.map(|s| s.2);
    let change = match (fields.iter().any(|f| f.0 != "Reply to"), to) {
        (false, Some(to)) => format!("move it to {to}"),
        (true, Some(to)) => format!("change it and move it to {to}"),
        (true, None) => "change it".into(),
        (false, None) => String::new(),
    };
    let title = match comment {
        Some((_, parent, _)) => {
            let verb = if parent.is_some() { "Reply on" } else { "Comment on" };
            if change.is_empty() { format!("{verb} {id}?") } else { format!("{verb} {id} and {change}?") }
        }
        None if change.is_empty() => return None,
        None => match to {
            Some(to) if change.starts_with("move") => format!("Move {id} to {to}?"),
            _ => format!("Change {id}{}?", change.strip_prefix("change it").unwrap_or_default()),
        },
    };
    Some(Said {
        title,
        body,
        preview: comment.map(|c| c.2.clone()).or_else(|| input.get("description").and_then(Value::as_str).map(String::from)),
        linear,
        touches,
        from: state.and_then(|(from, ..)| Some((id.to_string(), from["name"].as_str()?.to_string()))),
    })
}

/// A comment's edit in words: its issue, and its words before and after.
async fn edited(zerod: &Zerod, comment: &str, body: &str) -> Option<Said> {
    let query = "query($c: String!) { comment(id: $c) { body issue { identifier title url } } }";
    let read = zerod.integrations.linear_for_agent(query, Some(&json!({"c": comment}))).await.ok()?;
    let was = &read["data"]["comment"];
    let id = was["issue"]["identifier"].as_str()?;
    let mut linear = card(&was["issue"]);
    linear["fields"] = json!([{"name": "Comment", "from": was["body"], "to": body}]);
    Some(Said {
        title: format!("Edit a comment on {id}?"),
        body: format!(
            "{id} {}. The task replaces a comment's words with these through Zero's connection once you approve it.",
            was["issue"]["title"].as_str()?
        ),
        preview: Some(body.to_string()),
        linear,
        touches: vec![crate::following::own::linear_comment(id, body)],
        from: None,
    })
}

/// A link put on an issue, in words: the issue and the address (and its title, when given).
async fn linked(zerod: &Zerod, issue: &str, url: &str, title: Option<&str>) -> Option<Said> {
    let read = zerod
        .integrations
        .linear_for_agent("query($i: String!) { issue(id: $i) { identifier title url } }", Some(&json!({"i": issue})))
        .await
        .ok()?;
    let named = &read["data"]["issue"];
    let id = named["identifier"].as_str()?;
    let host = url.split_once("://")?.1.split(['/', '?', '#']).next().filter(|h| !h.is_empty())?;
    let mut linear = card(named);
    let mut fields = vec![json!({"name": "Link", "from": null, "to": url})];
    let mut body = format!("{id} {}. The task links {url}", named["title"].as_str()?);
    if let Some(title) = title {
        fields.push(json!({"name": "Link title", "from": null, "to": title}));
        body += &format!(" as “{title}”");
    }
    linear["fields"] = json!(fields);
    Some(Said {
        title: format!("Link {host} to {id}?"),
        body: body + " to it through Zero's connection once you approve it.",
        preview: None,
        linear,
        touches: vec![],
        from: None,
    })
}

/// A card's issue (Ask::linear): its identifier, title and address, as Linear names them.
fn card(issue: &Value) -> Value {
    json!({"issue": {"id": issue["identifier"], "title": issue["title"], "url": issue["url"]}})
}

/// Approved moves, by approval: the issue and the state it was in when the user approved moving it.
static SHOWN: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, (String, String)>>> =
    std::sync::LazyLock::new(Default::default);

/// An approved move made only while its issue is where the approval showed it: moved since, it needs a new approval.
/// Before the approval is spent, so a refused move leaves nothing taken as the task's own.
async fn still_shown(zerod: &Zerod, approval: &str) -> Result<(), String> {
    let Some((issue, from)) = SHOWN.lock().unwrap().get(approval).cloned() else { return Ok(()) };
    let read =
        zerod.integrations.linear_for_agent("query($i: String!) { issue(id: $i) { state { name } } }", Some(&json!({"i": issue}))).await?;
    let now = read["data"]["issue"]["state"]["name"].as_str().unwrap_or("somewhere else");
    if now != from {
        return Err(format!(
            "The issue is now {now}, not {from} as approval {approval} showed the user, so that approval doesn't cover this move: ask again"
        ));
    }
    Ok(())
}

/// Approvals waiting with what their write will bring back as the task's own: given to the follows as it's made.
static OWN_WRITES: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Vec<crate::following::own::Touch>>>> =
    std::sync::LazyLock::new(Default::default);

/// A write an agent asked for: whether the user lets agents make them, where they say so, what the approval asks (and
/// the call in words, when Zero can say it all), why it's a write, and the call as the user approves it (an approval
/// is for this call alone).
struct Write {
    allowed: bool,
    setting: &'static str,
    title: String,
    said: Option<String>,
    preview: Option<String>,
    linear: Option<Value>,
    touches: Vec<crate::following::own::Touch>,
    from: Option<(String, String)>,
    why: String,
    call: String,
}

/// Lets a write through once the user approved this very call, for this task, and only once. Without an approval it
/// asks for one (the agent hears the answer as a message, then makes the call again with it).
fn permit(zerod: &Zerod, request: &Request, args: &Value, write: Write) -> Result<(), String> {
    let Write { allowed, setting, title, said, preview, linear, touches, from, why, call } = write;
    if !allowed {
        return Err(format!("{why}: agents read only, unless the user turns on {setting}. If the task needs it, ask the user."));
    }
    let session = request.session.as_deref().ok_or("Writes are for Zero's tasks, each approved by the user: run this in one")?;
    if let Some(approval) = args["approval"].as_str() {
        // Answered by the user while this zerod ran: an answer read back from asks.jsonl, a file any process of the
        // user's can write, isn't taken for one.
        let approved = zerod.inbox.answered_here(approval)
            && zerod.inbox.ask(approval).is_some_and(|ask| {
                ask.kind == AskKind::Approve
                    && ask.state == AskState::Answered
                    && ask.agent.reference.as_deref() == Some(session)
                    && ask.command.as_deref() == Some(call.as_str())
            });
        if !approved || !zerod.integrations.spend(approval) {
            return Err(format!(
                "Ask {approval} isn't the user's approval of this call: an approval is for the exact call it showed, once, and only once they said yes"
            ));
        }
        if let Some(touches) = OWN_WRITES.lock().unwrap().remove(approval) {
            zerod.following.wrote(session, touches)
        }
        return Ok(());
    }
    let conversation = zerod.daemon.get(session).ok_or_else(|| format!("No session {session}"))?;
    let agent = crate::bridge::identity(&conversation, &crate::bridge::hostname());
    let mut ask = Ask::new(AskKind::Approve, &title, agent, Settings::load(zerod.daemon.home()).ttl.unwrap_or(3600));
    ask.folded = said.is_some();
    ask.preview = preview;
    ask.linear = linear;
    ask.body = said.unwrap_or_else(|| "The task makes this call through Zero's connection once you approve it.".into());
    ask.command = Some(call);
    ask.options = ["Yes", "Reject", "Something else…"].map(String::from).to_vec();
    // The answer goes to the task as a message: nothing waits on it.
    ask.waits = Some(false);
    let id = zerod.inbox.create(ask, false).id;
    if !touches.is_empty() {
        OWN_WRITES.lock().unwrap().insert(id.clone(), touches);
    }
    if let Some(from) = from {
        SHOWN.lock().unwrap().insert(id.clone(), from);
    }
    Err(format!(
        "{why}, so it needs the user's approval: asked them (ask {id}). End your turn with [zero: asked {id}]; once they approve, make the same call again with approval {id}."
    ))
}

/// What the app shows of the integrations: who each is connected as, and Linear's team keys and GitHub's repositories
/// for linking ids.
fn state_of(integrations: &crate::integrations::Integrations) -> Value {
    json!({"linear": integrations.linear_workspace(), "linearTeams": integrations.linear_teams(), "github": integrations.github_known(),
        "githubRepos": integrations.github_repos(), "slack": integrations.slack_state()})
}

/// hello's `integrations`: what links ids at first paint (Linear's team keys to their workspace, GitHub's repositories
/// by name, Slack's workspaces by id and domain), from what zerod keeps, asking none of them.
pub(super) fn links(integrations: &crate::integrations::Integrations) -> Value {
    json!({"linearTeams": integrations.linear_teams(), "githubRepos": integrations.github_repos(), "slackTeams": integrations.slack_teams()})
}
