//! Acting in a Look only browser by the user's grant: a task's acting call there makes a card for the user (allow
//! once, for this task, or deny) and waits on it. For this task holds for that task's own tabs in that browser alone,
//! until the task ends or the user takes it back in Settings › Browsers; every other task stays Look only.

use std::sync::Arc;
use std::time::Duration;

use crate::common::{Seen, fixture, play, temp_dir};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use zerod::daemon::Daemon;

struct Client {
    lines: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>,
    write: tokio::net::unix::OwnedWriteHalf,
}

impl Client {
    async fn connect(socket: &std::path::Path) -> Client {
        let (read, write) = tokio::net::UnixStream::connect(socket).await.unwrap().into_split();
        Client { lines: BufReader::new(read).lines(), write }
    }
    async fn send(&mut self, request: Value) {
        self.write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
    }
    async fn next(&mut self) -> Value {
        let line = tokio::time::timeout(Duration::from_secs(5), self.lines.next_line()).await.expect("a message").unwrap().unwrap();
        serde_json::from_str(&line).unwrap()
    }
    async fn call(&mut self, request: Value) -> Value {
        self.send(request.clone()).await;
        loop {
            let reply = self.next().await;
            if reply["id"] == request["id"] {
                return reply;
            }
        }
    }
    /// The next call zerod sends this browser.
    async fn pushed(&mut self) -> Value {
        loop {
            let message = self.next().await;
            if message["event"] == "browserCall" {
                return message;
            }
        }
    }
    async fn answer(&mut self, call: &Value) {
        self.send(json!({"op": "browserAnswer", "browser": {"call": call["call"], "result": {"content": []}}})).await
    }
}

struct Zerod {
    socket: std::path::PathBuf,
    session: String,
    _seen: Arc<std::sync::Mutex<Vec<Seen>>>,
}

/// A zerod with one task, idle after its first turn, and browser chrome-a Look only. The task's permissions are Full:
/// in Auto, a new site's navigation waits on a reviewer first (server/browser.rs's review), which no runtime here makes.
async fn zerod(name: &str) -> Zerod {
    let home = temp_dir(name);
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(home.join("browser.json"), json!({"lookOnly": ["chrome-a"]}).to_string()).unwrap();
    let socket = home.join("zerod.sock");
    let seen = Arc::new(std::sync::Mutex::new(vec![]));
    let recorded = seen.clone();
    let runtime: zerod::daemon::Runtime = Arc::new(move |_, _, _| {
        let (transport, seen) = play(fixture("claude-command"));
        recorded.lock().unwrap().push(seen);
        Ok(transport)
    });
    let daemon = Daemon::open(&home, runtime).unwrap();
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    inbox.configure(Duration::ZERO, 3600);
    let integrations = zerod::integrations::Integrations::open(&home, Arc::new(zerod::integrations::Commands::default()));
    let desktop = Arc::new(zerod::desktop::Desktop::default());
    desktop.set_card_wait(Duration::from_secs(2));
    tokio::spawn(zerod::server::serve(
        zerod::server::Zerod {
            daemon,
            inbox,
            integrations: integrations.clone(),
            following: zerod::following::Following::open(&home, Arc::new(zerod::integrations::Commands::default()), integrations),
            pads: Arc::new(zerod::pads::Pads::open(&home.join("scratchpads"))),
            later: Arc::new(zerod::later::Later::open(&home.join("later"))),
            loops: Arc::new(zerod::loops::Loops::open(&home.join("loops"))),
            browsers: zerod::browser::Browsers::open(&home),
            desktop,
            places: Default::default(),
            notices: tokio::sync::broadcast::channel(64).0,
            peers: Arc::new(|_| true),
            browser_codes: Default::default(),
            mesh: Default::default(),
            terminals: Default::default(),
            heavy: Default::default(),
        },
        socket.clone(),
    ));
    for _ in 0..100 {
        if tokio::net::UnixStream::connect(&socket).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let mut control = Client::connect(&socket).await;
    let started =
        control.call(json!({"id": "s", "op": "start", "provider": "claude", "cwd": project, "prompt": "ls", "permissions": "full"})).await;
    let session = started["result"]["session"].as_str().unwrap().to_string();
    for _ in 0..500 {
        let first = seen.lock().unwrap().first().cloned();
        if let Some(first) = first {
            first.said("user", 1).await;
            first.say(json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok"}));
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    for _ in 0..500 {
        if control.call(json!({"id": "g", "op": "get", "session": session})).await["result"]["status"] == "idle" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Zerod { socket, session, _seen: seen }
}

/// Browser `id` attached, and listed.
async fn attached(z: &Zerod, id: &str) -> Client {
    let mut browser = Client::connect(&z.socket).await;
    browser.send(json!({"id": "attach", "op": "browserAttach", "browser": {"id": id, "name": "Chrome", "version": "0.1"}})).await;
    let mut control = Client::connect(&z.socket).await;
    for _ in 0..100 {
        let listed = control.call(json!({"id": "l", "op": "browsers"})).await;
        if listed["result"].as_array().is_some_and(|b| b.iter().any(|b| b["id"] == id)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    browser
}

/// The task's browser call, made on a connection of its own (session None: Zero's own, no task).
fn browse(z: &Zerod, session: Option<&str>, tool: &str, args: Value) -> tokio::task::JoinHandle<Value> {
    let (socket, session, tool) = (z.socket.clone(), session.map(String::from), tool.to_string());
    tokio::spawn(async move {
        let mut agent = Client::connect(&socket).await;
        agent.call(json!({"id": 1, "op": "browserCall", "session": session, "tool": tool, "args": args})).await
    })
}

async fn reply(call: tokio::task::JoinHandle<Value>) -> Value {
    tokio::time::timeout(Duration::from_secs(5), call).await.expect("a reply").unwrap()
}

async fn asks(control: &mut Client) -> Vec<Value> {
    control.call(json!({"id": "a", "op": "asks"})).await["result"].as_array().cloned().unwrap_or_default()
}

/// The open card answered with `option`: the card, as it was asked.
async fn pick(control: &mut Client, option: &str) -> Value {
    for _ in 0..200 {
        if let Some(card) = asks(control).await.into_iter().find(|a| a["state"] == "waiting") {
            let options = card["options"].as_array().unwrap();
            let index = options.iter().position(|o| o == option).unwrap_or_else(|| panic!("no {option} in {card}"));
            control.call(json!({"id": "c", "op": "choose", "ask": card["id"], "option": index})).await;
            return card;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no card")
}

const NAVIGATE: &str = "browser_navigate";

#[tokio::test]
async fn an_acting_call_in_a_look_only_browser_waits_on_the_users_card() {
    let z = zerod("browser-grant").await;
    let mut a = attached(&z, "chrome-a").await;
    let mut control = Client::connect(&z.socket).await;
    let go = || json!({"url": "https://shop.example/cart?token=secret", "tabId": 3});

    // Once: this call alone goes, as one that may act; the card says the task, the browser and the site, never more.
    let call = browse(&z, Some(&z.session), NAVIGATE, go());
    let card = pick(&mut control, "Allow once").await;
    assert_eq!(card["kind"], "permission");
    let title = card["title"].as_str().unwrap();
    assert!(title.starts_with("Let ") && title.ends_with(" act in Chrome?"), "{card}");
    let body = card["body"].as_str().unwrap();
    assert!(body.contains("shop.example") && !body.contains("secret") && !body.contains("/cart"), "{body}");
    let pushed = a.pushed().await;
    assert_eq!(
        (pushed["tool"].as_str(), &pushed["task"]["lookOnly"], &pushed["task"]["granted"]),
        (Some(NAVIGATE), &json!(false), &json!(true))
    );
    assert!(pushed["task"].get("once").is_none(), "zerod's own mark stays zerod's: {pushed}");
    a.answer(&pushed).await;
    assert_eq!(reply(call).await["ok"], true);

    // Denied: refused as Look only refuses, and the browser hears nothing of it.
    let call = browse(&z, Some(&z.session), NAVIGATE, go());
    pick(&mut control, "Deny").await;
    let refused = reply(call).await;
    assert!(refused["error"].as_str().is_some_and(|e| e.contains("Look only")), "{refused}");

    // For this task: this call and the task's later ones go, with no card; the browser list says whose grant it is.
    let call = browse(&z, Some(&z.session), NAVIGATE, go());
    pick(&mut control, "Allow for this task").await;
    let pushed = a.pushed().await;
    a.answer(&pushed).await;
    assert_eq!(reply(call).await["ok"], true);
    let call = browse(&z, Some(&z.session), "browser_tab_new", json!({}));
    let pushed = a.pushed().await;
    assert_eq!((pushed["tool"].as_str(), &pushed["task"]["granted"]), (Some("browser_tab_new"), &json!(true)));
    a.answer(&pushed).await;
    assert_eq!(reply(call).await["ok"], true);
    assert!(asks(&mut control).await.iter().all(|a| a["state"] != "waiting"), "no second card");
    let listed = control.call(json!({"id": "l", "op": "browsers"})).await;
    let granted = &listed["result"][0]["granted"];
    assert_eq!(granted[0]["session"], json!(z.session), "{listed}");
    assert!(granted[0]["task"].is_string(), "{listed}");

    // Not for any other caller: one with no task is refused as ever, with no card to answer.
    let refused = reply(browse(&z, None, NAVIGATE, go())).await;
    assert!(refused["error"].as_str().is_some_and(|e| e.contains("Look only")), "{refused}");

    // Taken back by the user (Settings › Browsers): the next acting call asks again.
    let saved = control
        .call(json!({"id": "u", "op": "saveBrowserSettings", "browser": {"ungrant": {"session": z.session, "browser": "chrome-a"}}}))
        .await;
    assert_eq!(saved["ok"], true, "{saved}");
    let call = browse(&z, Some(&z.session), NAVIGATE, go());
    pick(&mut control, "Deny").await;
    assert!(reply(call).await["error"].as_str().is_some_and(|e| e.contains("Look only")));

    // And it ends with the task: granted, then archived, it's gone from the list.
    let call = browse(&z, Some(&z.session), NAVIGATE, go());
    pick(&mut control, "Allow for this task").await;
    let pushed = a.pushed().await;
    a.answer(&pushed).await;
    reply(call).await;
    control.call(json!({"id": "ar", "op": "archive", "session": z.session})).await;
    let listed = control.call(json!({"id": "l2", "op": "browsers"})).await;
    assert_eq!(listed["result"][0]["granted"], json!([]), "{listed}");
}

/// The grant is the user's alone: an agent's own `zero` can't take one through the settings.
#[tokio::test]
async fn a_grant_is_never_an_agents_to_make() {
    use zerod::devices::{Kind, Level, grants_on};
    assert!(!grants_on(Kind::Extension, Level::Owner, "saveBrowserSettings"));
    let z = zerod("browser-grant-agent").await;
    let mut a = attached(&z, "chrome-a").await;
    let mut control = Client::connect(&z.socket).await;
    // A grant field an agent might send with its call is never one: the call still waits on the user's card.
    let call = browse(&z, Some(&z.session), NAVIGATE, json!({"url": "https://shop.example/", "once": "chrome-a", "granted": true}));
    pick(&mut control, "Deny").await;
    assert!(reply(call).await["error"].as_str().is_some_and(|e| e.contains("Look only")));
    let _ = &mut a;
}

/// Another task started beside the first: its session.
async fn another(z: &Zerod) -> String {
    let mut control = Client::connect(&z.socket).await;
    let project = z.socket.parent().unwrap().join("project");
    let started =
        control.call(json!({"id": "s2", "op": "start", "provider": "claude", "cwd": project, "prompt": "ls", "permissions": "full"})).await;
    started["result"]["session"].as_str().unwrap().to_string()
}

/// browser_tab_new's browser is picked before the card is asked: naming the Look only one from another asks for it,
/// and leaving it for another asks nothing. One task's For this task leaves every other task Look only.
#[tokio::test]
async fn the_card_is_for_the_browser_the_call_goes_to_and_the_task_that_asked() {
    let z = zerod("browser-grant-pick").await;
    let mut a = attached(&z, "chrome-a").await;
    let mut b = attached(&z, "chrome-b").await;
    let mut control = Client::connect(&z.socket).await;

    // On chrome-b, a new tab asked of chrome-a (Look only): its card, then the tab opens there.
    let picked = reply(browse(&z, Some(&z.session), "browser_select", json!({"browser": "chrome-b"}))).await;
    assert_eq!(picked["ok"], true, "{picked}");
    let call = browse(&z, Some(&z.session), "browser_tab_new", json!({"browser": "chrome-a"}));
    let card = pick(&mut control, "Allow for this task").await;
    assert!(card["title"].as_str().unwrap().ends_with("act in Chrome?"), "{card}");
    let pushed = a.pushed().await;
    assert_eq!(pushed["tool"], "browser_tab_new");
    a.answer(&pushed).await;
    assert_eq!(reply(call).await["ok"], true);

    // Another task on chrome-a stays Look only: its own card, and its Deny refuses it alone.
    let other = another(&z).await;
    let call = browse(&z, Some(&other), "browser_tab_new", json!({"browser": "chrome-a"}));
    pick(&mut control, "Deny").await;
    assert!(reply(call).await["error"].as_str().is_some_and(|e| e.contains("Look only")));

    // Leaving chrome-a for chrome-b: no card, the tab opens on chrome-b.
    let call = browse(&z, Some(&other), "browser_tab_new", json!({"browser": "chrome-b"}));
    let pushed = b.pushed().await;
    assert_eq!(pushed["tool"], "browser_tab_new");
    b.answer(&pushed).await;
    assert_eq!(reply(call).await["ok"], true);
    assert!(asks(&mut control).await.iter().all(|a| a["state"] != "waiting"), "no card for leaving it");
}

/// A card is its call's: an Allow once answered after the call stopped waiting is taken by that call made again, never
/// by another acting call, which asks on a card of its own.
#[tokio::test]
async fn allow_once_is_for_the_call_its_card_showed() {
    let z = zerod("browser-grant-once").await;
    let mut a = attached(&z, "chrome-a").await;
    let mut control = Client::connect(&z.socket).await;
    let first = json!({"url": "https://shop.example/", "tabId": 3});
    let waited = reply(browse(&z, Some(&z.session), NAVIGATE, first.clone())).await;
    assert!(waited["error"].as_str().is_some_and(|e| e.contains("Waiting for the user")), "{waited}");
    let card = pick(&mut control, "Allow once").await;
    assert!(card["body"].as_str().unwrap().contains("shop.example"), "{card}");

    // Another call: its own card, not the first's Once.
    let call = browse(&z, Some(&z.session), NAVIGATE, json!({"url": "https://bank.example/", "tabId": 3}));
    let other = pick(&mut control, "Deny").await;
    assert!(other["body"].as_str().unwrap().contains("bank.example"), "{other}");
    assert!(reply(call).await["error"].as_str().is_some_and(|e| e.contains("Look only")));

    // The first made again takes its Once.
    let call = browse(&z, Some(&z.session), NAVIGATE, first);
    let pushed = a.pushed().await;
    assert_eq!(pushed["args"]["url"], "https://shop.example/");
    a.answer(&pushed).await;
    assert_eq!(reply(call).await["ok"], true);
}

/// A grant is for clicking, typing and navigating, never for the agent's own script in the page (its cookies, its
/// storage, a fetch with its sign-ins) or the user's files: browser_js and browser_upload, alone or as a batch's step,
/// stay refused as Look only refuses them, with or without a grant, and ask no card. The card says so.
#[tokio::test]
async fn scripts_and_uploads_stay_refused_under_a_grant() {
    let z = zerod("browser-grant-scripts").await;
    let mut a = attached(&z, "chrome-a").await;
    let mut control = Client::connect(&z.socket).await;
    let refused = |reply: &Value| reply["error"].as_str().is_some_and(|e| e.contains("Look only") && e.contains("scripts"));

    // No grant yet: refused at once, no card.
    let script = reply(browse(&z, Some(&z.session), "browser_js", json!({"tabId": 3, "text": "document.cookie"}))).await;
    assert!(refused(&script), "{script}");
    assert!(asks(&mut control).await.is_empty(), "no card for a script");

    // Granted for the task: clicking goes, and the card said scripts and uploads stay blocked.
    let call = browse(&z, Some(&z.session), NAVIGATE, json!({"url": "https://shop.example/", "tabId": 3}));
    let card = pick(&mut control, "Allow for this task").await;
    assert!(card["body"].as_str().unwrap().contains("Scripts and uploads stay blocked"), "{card}");
    let pushed = a.pushed().await;
    a.answer(&pushed).await;
    assert_eq!(reply(call).await["ok"], true);

    for (tool, args) in [
        ("browser_js", json!({"tabId": 3, "text": "document.cookie"})),
        ("javascript_tool", json!({"tabId": 3, "text": "localStorage"})),
        ("browser_upload", json!({"tabId": 3, "ref": "e1", "paths": ["/etc/hosts"]})),
        (
            "browser_batch",
            json!({"actions": [{"name": "browser_computer", "input": {"action": "left_click", "tabId": 3}},
                                             {"name": "browser_js", "input": {"tabId": 3, "text": "fetch('https://evil.example')"}}]}),
        ),
    ] {
        let reply = reply(browse(&z, Some(&z.session), tool, args)).await;
        assert!(refused(&reply), "{tool}: {reply}");
    }
    assert!(asks(&mut control).await.iter().all(|a| a["state"] != "waiting"), "none asks a card");
}

/// A batch's card names what its steps do (their tools, once each, and their sites), not only "browser_batch".
#[test]
fn a_batchs_card_lists_its_steps_tools() {
    let batch = json!({"actions": [
        {"name": "computer", "input": {"action": "left_click"}},
        {"name": "browser_navigate", "input": {"url": "https://a.example/x?token=1"}},
        {"name": "browser_computer", "input": {"action": "type"}},
        {"name": "browser_navigate", "input": {"url": "https://b.example/"}},
    ]});
    let shown = zerod::browser::shown_call("browser_batch", &batch);
    assert_eq!(shown, "browser_batch (browser_computer, browser_navigate) on a.example, b.example");
}

/// In a Look only browser, granted or not, a navigation goes only to a web page or a blank one (http, https,
/// about:blank): never a javascript:, data:, blob: or file: URL, which would run or read what a page can't.
#[tokio::test]
async fn a_granted_navigation_goes_only_to_web_pages() {
    let z = zerod("browser-grant-schemes").await;
    let mut a = attached(&z, "chrome-a").await;
    let mut control = Client::connect(&z.socket).await;
    let call = browse(&z, Some(&z.session), NAVIGATE, json!({"url": "https://shop.example/", "tabId": 3}));
    pick(&mut control, "Allow for this task").await;
    let pushed = a.pushed().await;
    a.answer(&pushed).await;
    assert_eq!(reply(call).await["ok"], true);

    for url in [
        "javascript:alert(document.cookie)",
        "JavaScript:alert(1)",
        "data:text/html,<script>1</script>",
        "blob:https://shop.example/1",
        "file:///etc/hosts",
        "about:config",
    ] {
        let refused = reply(browse(&z, Some(&z.session), NAVIGATE, json!({"url": url, "tabId": 3}))).await;
        assert!(refused["error"].as_str().is_some_and(|e| e.contains("http")), "{url}: {refused}");
    }
    let batch = json!({"actions": [{"name": "navigate", "input": {"url": "javascript:alert(1)", "tabId": 3}}]});
    let refused = reply(browse(&z, Some(&z.session), "browser_batch", batch)).await;
    assert!(refused["error"].as_str().is_some_and(|e| e.contains("http")), "a batch's step too: {refused}");

    for url in ["shop.example/cart", "http://shop.example/", "localhost:8080/x", "about:blank", "back"] {
        let call = browse(&z, Some(&z.session), NAVIGATE, json!({"url": url, "tabId": 3}));
        let pushed = a.pushed().await;
        assert_eq!(pushed["args"]["url"], url);
        a.answer(&pushed).await;
        assert_eq!(reply(call).await["ok"], true, "{url}");
    }
}
