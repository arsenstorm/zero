//! Browsers over the socket: a task's browser calls, each browser's state and settings, and setting them up.

use serde_json::{Value, json};

use super::{Request, Zerod, unknown};

pub(super) async fn handle(zerod: &Zerod, request: Request) -> Result<Value, String> {
    match request.op.as_str() {
        "browserCall" => call(zerod, &request).await,
        "browsers" => {
            ended_grants(zerod);
            Ok(zerod.browsers.strip(request.session.as_deref()))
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
            zerod.browsers.control(&session, request.action.as_deref().ok_or("stop, hold or release?")?).map(|_| Value::Null)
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
            zerod.browsers.pick_for(Some(&session), want).map(|_| Value::Null)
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
    let conversation = session.and_then(|s| daemon.get(s));
    // A task's group is its own; its window is its team's (its lead's, through every level).
    let mut lead = conversation.clone();
    while let Some(parent) = lead.as_ref().and_then(|c| c.parent.clone()).and_then(|p| daemon.get(&p)) {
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
    // browser_tabs' and browser_tab_new's browser: picked as browser_select picks it, before anything is asked of the
    // browser it names (its Look only card, below).
    if crate::browser::names_tabs(tool)
        && let Some(want) = args.as_object_mut().and_then(|a| a.remove("browser"))
    {
        let want = want.as_str().ok_or("browser: its id or name from browser_list")?;
        zerod.browsers.call(session, task.clone(), "browser_select", json!({"browser": want})).await?;
    }
    if let Some(conversation) = &conversation
        && let Err(why) = review(zerod, conversation, tool, &args).await
    {
        zerod.browsers.refused(session, &task, tool, "reviewer", &args);
        return Err(why);
    }
    ended_grants(zerod);
    let mut task = task;
    if let (Some(conversation), Some(session)) = (&conversation, session)
        && let Some((id, name)) = zerod.browsers.needs_grant(session, &task, tool, &args)
    {
        task["once"] = json!(grant(zerod, conversation, &task, &id, &name, tool, &args).await?);
    }
    zerod.browsers.call(session, task, tool, args).await
}

/// An acting call in a Look only browser: the user's card, Allow once (the browser's id, for this call alone), Allow
/// for this task (its own tabs there, kept until the task ends or the user takes it back in Settings › Browsers), or
/// Deny (refused as Look only refuses). Never asked for a script or an upload (`browser::scripts`), which stay refused.
/// The card names the task by its label (as its other cards do), the browser, and the call's tools and sites in zerod's
/// own words; it goes to the user, never a worker's lead: only the user lifts Look only.
async fn grant(
    zerod: &Zerod, conversation: &crate::model::Conversation, task: &Value, id: &str, name: &str, tool: &str, args: &Value,
) -> Result<Option<String>, String> {
    use super::desktop::{DENY, FOR_TASK, ONCE, approve};
    let label = crate::bridge::label(conversation);
    let title = format!("Let {label} act in {name}?");
    let body = format!(
        "{name} is Look only. The task asks to act there: {}. Allow for this task: in its own tabs in {name} until it ends, \
or until you take it back in Settings › Browsers. It can then click, type and navigate there as the accounts signed in, \
and read what the pages show. Scripts and uploads stay blocked, so their cookies and storage stay barred.",
        crate::browser::shown_call(tool, args)
    );
    let allow: super::desktop::Allow = {
        let (browsers, session, id, label) = (zerod.browsers.clone(), conversation.id.clone(), id.to_string(), label.clone());
        std::sync::Arc::new(move || browsers.grant(&session, &id, &label))
    };
    // The card is this call's (its browser, tool and site): an Allow once answered late goes to the same call made
    // again, never to another.
    let purpose = format!("browser {id} {}", crate::browser::shown_call(tool, args));
    match approve(zerod, conversation, &purpose, &format!("acting in {name}"), &title, &body, None, &[FOR_TASK, ONCE, DENY], Some(allow))
        .await?
    {
        FOR_TASK => {
            zerod.browsers.grant(&conversation.id, id, &label);
            Ok(None)
        }
        ONCE => Ok(Some(id.to_string())),
        _ => {
            zerod.browsers.refused(Some(&conversation.id), task, tool, "lookOnly", args);
            Err(format!("The user declined this on its card. {}", crate::browser::look_only_words(name)))
        }
    }
}

/// A grant ends with its task: those of tasks archived or gone dropped.
fn ended_grants(zerod: &Zerod) {
    let daemon = &zerod.daemon;
    zerod.browsers.keep_grants(|session| daemon.get(session).is_some() && !daemon.is_archived(session));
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
        // The popup's Look only: this browser's own switch on, never off (that's the user's, in Zero) and never another's.
        "browserLookOnlyOn" => zerod.browsers.save_settings(&json!({"lookOnly": {id: true}})).map(|_| Value::Null),
        "browserGiveTab" => {
            let session = zerod.daemon.resolve(asked["session"].as_str().ok_or("Which task?")?)?;
            let tab = asked["tab"].as_i64().ok_or("Which tab?")?;
            let url = asked["url"].as_str().filter(|u| u.starts_with("https://") || u.starts_with("http://")).ok_or("A web page's tab")?;
            let url: String = url.chars().filter(|c| !c.is_whitespace() && !c.is_control()).take(2000).collect();
            let title = asked["title"].as_str().and_then(crate::devices::plain_name).unwrap_or_else(|| "Untitled".into());
            let text = if zerod.browsers.is_look_only(id) {
                format!(
                    "The user gave you a Chrome tab to read: tab {tab}, \"{title}\" ({url}). This browser is Look only: read it with browser_read, browser_text, browser_find or a screenshot, never act in it; browser_tab_close gives it back."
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
            let text = match op {
                "browserHeld" => crate::browser::held_words(tab, title, url, &blocked),
                _ => {
                    let closed = asked["closed"].as_bool().unwrap_or(false);
                    crate::browser::handed_back_words(tab, title, url, &urls("visited"), &urls("opened"), closed, &blocked)
                }
            };
            zerod.daemon.notify_from(session, "zero", &text).map(|_| Value::Null)
        }
        other => unknown(other),
    }
}
