//! Integrations: who gh is signed in as, and the Linear and Slack connections zerod makes and keeps, which following
//! reads through and which make issue keys and channels in messages links.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::common::temp_dir;
use serde_json::{Value, json};
use zerod::integrations::*;

/// A fetcher that answers each command from a list, and records what it was asked.
#[derive(Default)]
struct Canned {
    answers: Mutex<Vec<Result<String, String>>>,
    asked: Mutex<Vec<(Vec<String>, Option<String>)>>,
}

impl Fetcher for Canned {
    fn run(&self, argv: Vec<String>, stdin: Option<String>) -> zerod::inbox::Fut<'_, Result<String, String>> {
        self.asked.lock().unwrap().push((argv, stdin));
        let answer = self.answers.lock().unwrap().remove(0);
        Box::pin(async move { answer })
    }
}

fn canned(answers: Vec<Value>) -> Arc<Canned> {
    Arc::new(Canned { answers: Mutex::new(answers.into_iter().map(|a| Ok(a.to_string())).collect()), ..Default::default() })
}

#[tokio::test]
async fn linear_teams_link_their_issue_keys_to_the_connected_workspace() {
    let home = temp_dir("integrations-linear-teams");
    std::fs::write(home.join("linear.json"), r#"{"name":"Acme","url_key":"acme","access":"lin_tok","refresh":null,"expires":9999999999}"#)
        .unwrap();
    let integrations = Integrations::open(&home, canned(vec![json!({"data": {"teams": {"nodes": [{"key": "ENG"}, {"key": "web"}]}}})]));
    assert!(integrations.linear_teams().is_empty(), "none known until Linear is asked");
    integrations.refresh_linear_teams().await.unwrap();
    let teams = BTreeMap::from([("ENG".to_string(), "acme".to_string()), ("WEB".into(), "acme".into())]);
    assert_eq!(integrations.linear_teams(), teams);
    assert_eq!(Integrations::open(&home, canned(vec![])).linear_teams(), teams, "kept in linear.json");
}

#[test]
fn the_linear_token_reaches_curl_on_its_stdin_never_its_command_line() {
    let config = curl_config("https://api.linear.app/graphql", Some("lin_tok"), "{\"query\":\"a \\\"b\\\"\"}", "application/json");
    assert_eq!(
        config,
        "url = \"https://api.linear.app/graphql\"\nheader = \"Authorization: Bearer lin_tok\"\nheader = \"Content-Type: application/json\"\ndata = \"{\\\"query\\\":\\\"a \\\\\\\"b\\\\\\\"\\\"}\"\n"
    );
}

#[tokio::test]
async fn linear_is_connected_in_the_browser_and_its_teams_read_with_that_connection() {
    let home = temp_dir("integrations-linear");
    let fetcher = canned(vec![
        json!({"access_token": "lin_tok", "refresh_token": "ref", "expires_in": 86400}),
        json!({"data": {"viewer": {"organization": {"name": "Acme", "urlKey": "acme"}}, "teams": {"nodes": [{"key": "ENG"}]}}}),
    ]);
    let integrations = Integrations::open(&home, fetcher.clone());
    integrations.listen_on(47699);
    assert_eq!(integrations.refresh_linear_teams().await.unwrap_err(), "Linear isn't connected");
    let url = integrations.connect_linear().await.unwrap();
    assert!(url.starts_with("https://linear.app/oauth/authorize?") && url.contains("code_challenge_method=S256"), "{url}");
    let state = url.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
    // The browser comes back to zerod's listener.
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", 47699)).await.unwrap();
    tokio::io::AsyncWriteExt::write_all(
        &mut stream,
        format!("GET /oauth/linear?code=c0de&state={state} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes(),
    )
    .await
    .unwrap();
    let mut page = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut stream, &mut page).await.unwrap();
    assert!(page.contains("200 OK") && page.contains("Linear is connected"), "{page}");
    for _ in 0..100 {
        if integrations.linear_workspace().is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    assert_eq!(integrations.linear_workspace().as_deref(), Some("Acme"));
    let exchange = fetcher.asked.lock().unwrap()[0].1.clone().unwrap();
    assert!(exchange.contains("code=c0de") && exchange.contains("code_verifier="), "{exchange}");
    assert_eq!(integrations.linear_teams(), BTreeMap::from([("ENG".to_string(), "acme".to_string())]));
    let (argv, stdin) = fetcher.asked.lock().unwrap()[1].clone();
    assert!(!argv.iter().any(|a| a.contains("lin_tok")) && stdin.unwrap().contains("Bearer lin_tok"));
    // Kept for the next start, readable by the user alone.
    let kept = home.join("linear.json");
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&kept).unwrap().permissions()) & 0o777, 0o600);
    assert_eq!(Integrations::open(&home, canned(vec![])).linear_workspace().as_deref(), Some("Acme"));
}

#[tokio::test]
async fn githubs_account_is_whoever_gh_is_signed_in_as() {
    let fetcher = Arc::new(Canned {
        answers: Mutex::new(vec![Err("not logged into any GitHub hosts".into()), Ok("arsen\n".into())]),
        ..Default::default()
    });
    let integrations = Integrations::open(&temp_dir("integrations-gh-account"), fetcher.clone());
    assert_eq!(integrations.github_account().await, None, "gh isn't signed in");
    assert_eq!(integrations.github_account().await.as_deref(), Some("arsen"));
    assert_eq!(integrations.github_account().await.as_deref(), Some("arsen"), "asked once, then remembered");
    assert_eq!(fetcher.asked.lock().unwrap().len(), 2);
    assert!(fetcher.asked.lock().unwrap()[1].0.ends_with(&["gh".to_string(), "api".into(), "user".into(), "--jq".into(), ".login".into()]));
}

/// The repositories gh can see, by name alone ("owner/repo"), so a task's "web#20" links with no address in its words:
/// asked rarely (a day after the last answer, an hour after a failure), kept on disk, the last answer kept through a
/// failure. Only names: anything else gh prints is dropped.
#[tokio::test]
async fn githubs_repositories_are_kept_by_name_and_asked_for_rarely() {
    const DAY: u64 = 86_400;
    let home = temp_dir("integrations-gh-repos");
    let fetcher = Arc::new(Canned {
        answers: Mutex::new(vec![Ok("acme/web\nacme/api\nnot a repo\nacme/web\n../x\n".into()), Err("HTTP 502".into())]),
        ..Default::default()
    });
    let integrations = Integrations::open(&home, fetcher.clone());
    assert!(integrations.github_repos().is_empty(), "none known until gh is asked");
    integrations.refresh_github_repos(1_000).await;
    assert_eq!(integrations.github_repos(), ["acme/api", "acme/web"]);
    let asked = fetcher.asked.lock().unwrap()[0].0.clone();
    assert!(
        asked.ends_with(&["gh", "api", "--paginate", "user/repos?per_page=100", "--jq", ".[].full_name"].map(String::from)),
        "{asked:?}"
    );
    integrations.refresh_github_repos(1_000 + DAY - 1).await;
    assert_eq!(fetcher.asked.lock().unwrap().len(), 1, "not again within a day");
    assert_eq!(Integrations::open(&home, canned(vec![])).github_repos(), ["acme/api", "acme/web"], "kept on disk");
    integrations.refresh_github_repos(1_000 + DAY).await;
    assert_eq!(fetcher.asked.lock().unwrap().len(), 2, "asked again a day on");
    assert_eq!(integrations.github_repos(), ["acme/api", "acme/web"], "kept through a failure");
    integrations.refresh_github_repos(1_000 + DAY + 3_599).await;
    assert_eq!(fetcher.asked.lock().unwrap().len(), 2, "not again within an hour of a failure");
}

#[tokio::test]
async fn connecting_linear_again_while_one_waits_starts_over_on_the_same_listener() {
    let fetcher = canned(vec![
        json!({"access_token": "lin_tok", "expires_in": 86400}),
        json!({"data": {"viewer": {"organization": {"name": "Acme", "urlKey": "acme"}}}}),
    ]);
    let integrations = Integrations::open(&temp_dir("integrations-linear-again"), fetcher.clone());
    integrations.listen_on(47698);
    let state = |url: String| url.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
    let first = state(integrations.connect_linear().await.unwrap());
    // The first tab was closed unfinished; Connect again.
    let second = state(integrations.connect_linear().await.expect("a second connect reuses the waiting listener"));
    let visit = |state: String| async move {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", 47698)).await.unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut stream, format!("GET /oauth/linear?code=c0de&state={state} HTTP/1.1\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut page = String::new();
        tokio::io::AsyncReadExt::read_to_string(&mut stream, &mut page).await.unwrap();
        page
    };
    assert!(visit(first).await.contains("Linear didn't connect"), "the old sign-in no longer counts");
    assert!(visit(second).await.contains("Linear is connected"), "and the listener keeps waiting for the new one");
    assert_eq!(integrations.linear_workspace().as_deref(), Some("Acme"));
}

#[tokio::test]
async fn a_command_that_hangs_is_given_up_on() {
    let started = std::time::Instant::now();
    let commands = Commands { timeout: std::time::Duration::from_millis(200) };
    assert_eq!(commands.run(vec!["/bin/sleep".into(), "5".into()], None).await.unwrap_err(), "/bin/sleep took too long");
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[tokio::test]
async fn slack_is_connected_with_a_user_token_and_its_channels_read() {
    let fetcher = canned(vec![
        json!({"ok": true, "team_id": "T0AB", "team": "Acme", "url": "https://acme.slack.com/", "user_id": "U2"}),
        json!({"ok": true, "channels": [{"id": "C0D", "name": "docs"}], "response_metadata": {"next_cursor": "more"}}),
        json!({"ok": true, "channels": [{"id": "C0E", "name": "eng"}], "response_metadata": {"next_cursor": ""}}),
    ]);
    let home = temp_dir("integrations-slack");
    let integrations = Integrations::open(&home, fetcher.clone());
    assert_eq!(
        integrations.connect_slack("xoxb-not-a-user-token").await.unwrap_err(),
        "That isn't a user token: Slack's start with xoxp-."
    );
    let state = integrations.connect_slack(" xoxp-123 ").await.unwrap();
    assert_eq!(
        state,
        json!([{"team": {"id": "T0AB", "name": "Acme", "domain": "acme"}, "channels": {"docs": "C0D", "eng": "C0E"}}]),
        "one of the workspaces connected"
    );
    let asked = fetcher.asked.lock().unwrap().clone();
    assert_eq!(asked[0].0[0], "curl");
    assert_eq!(
        asked[0].1.as_deref(),
        Some("url = \"https://slack.com/api/auth.test\"\nheader = \"Authorization: Bearer xoxp-123\"\n"),
        "the token on curl's stdin, never its command line"
    );
    assert!(asked[2].1.as_deref().unwrap().contains("cursor=more"));
    // Kept, the user's alone; gone when disconnected.
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(home.join("slack.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(Integrations::open(&home, canned(vec![])).slack_state(), state);
    integrations.disconnect_slack("T0AB").unwrap();
    assert!(integrations.slack_state() == json!([]) && !home.join("slack.json").exists());
}

/// What curl prints for an agent's call: the body, then a line of the status and the rate-limit headers.
fn http(body: Value, status: u16, retry_after: &str) -> Result<String, String> {
    Ok(format!("{body}\n{status}|{retry_after}||"))
}

/// zerod served on a home with Slack (two workspaces) and Linear connected, and one task, answering curl from a list.
async fn connected(name: &str, answers: Vec<Result<String, String>>) -> (Arc<Canned>, Arc<zerod::inbox::Inbox>, std::path::PathBuf) {
    connected_as(name, answers, Arc::new(|_| true)).await
}

/// The same, with who may make the app's own ops decided by `peers`.
async fn connected_as(
    name: &str, answers: Vec<Result<String, String>>, peers: zerod::server::Peers,
) -> (Arc<Canned>, Arc<zerod::inbox::Inbox>, std::path::PathBuf) {
    let home = temp_dir(name);
    let slack = |token: &str, id: &str, name: &str| json!({"token": token, "team": {"id": id, "name": name, "domain": name.to_lowercase()}, "userId": "U1", "channels": {}});
    std::fs::write(home.join("slack.json"), json!([slack("xoxp-one", "T1", "Acme"), slack("xoxp-two", "T2", "Beta")]).to_string()).unwrap();
    std::fs::write(home.join("linear.json"), r#"{"name":"Acme","url_key":"acme","access":"lin_tok","refresh":null,"expires":9999999999}"#)
        .unwrap();
    let cwd = home.to_str().unwrap().to_string();
    let conversation = zerod::model::Conversation::new("0123456789abcdef", zerod::model::Provider::Claude, &cwd);
    drop(zerod::session::Session::new(conversation, Some(home.join("sessions/0123456789abcdef")), tokio::sync::broadcast::channel(8).0));
    let fetcher = Arc::new(Canned { answers: Mutex::new(answers), ..Default::default() });
    let runtime: zerod::daemon::Runtime = Arc::new(|_, _, _| Err(std::io::Error::other("no runtime here")));
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    inbox.configure(std::time::Duration::ZERO, 3600);
    let integrations = Integrations::open(&home, fetcher.clone());
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(
        zerod::server::Zerod {
            daemon: zerod::daemon::Daemon::open(&home, runtime).unwrap(),
            inbox: inbox.clone(),
            integrations: integrations.clone(),
            following: zerod::following::Following::open(&home, fetcher.clone(), integrations),
            pads: Arc::new(zerod::pads::Pads::open(&home.join("scratchpads"))),
            later: Arc::new(zerod::later::Later::open(&home.join("later"))),
            loops: Arc::new(zerod::loops::Loops::open(&home.join("loops"))),
            browsers: zerod::browser::Browsers::open(&home),
            desktop: Default::default(),
            places: Default::default(),
            notices: tokio::sync::broadcast::channel(64).0,
            peers,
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
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    (fetcher, inbox, socket)
}

/// One request on zerod's socket: its result, or its error.
async fn call(socket: &std::path::Path, request: Value) -> Result<Value, String> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let mut stream = tokio::net::UnixStream::connect(socket).await.unwrap();
    let mut request = request;
    request["id"] = json!(1);
    stream.write_all(format!("{request}\n").as_bytes()).await.unwrap();
    let mut lines = tokio::io::BufReader::new(stream).lines();
    let reply: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    if reply["ok"] == true { Ok(reply["result"].clone()) } else { Err(reply["error"].as_str().unwrap().to_string()) }
}

/// The user answers an ask (its first option, yes, or the second, no), past the take-back window.
async fn answer(inbox: &zerod::inbox::Inbox, id: &str, option: usize) {
    inbox.choose(id, option);
    for _ in 0..100 {
        if inbox.ask(id).is_some_and(|a| a.state.is_final()) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    panic!("ask {id} wasn't answered")
}

/// The ask id in a refusal that asked the user: "… (ask abc123) …".
fn asked(refusal: &str) -> String {
    refusal.split("(ask ").nth(1).and_then(|rest| rest.split(')').next()).unwrap_or_else(|| panic!("no ask in {refusal}")).to_string()
}

#[tokio::test]
async fn agents_read_slack_through_zeros_connection_and_post_only_with_the_users_leave() {
    let messages = json!({"ok": true, "messages": [{"text": "hi"}], "response_metadata": {"next_cursor": "c2"}});
    let (fetcher, inbox, socket) = connected(
        "agents-slack",
        vec![
            http(messages.clone(), 200, ""),
            http(json!({"ok": true, "user": {"id": "U9"}}), 200, ""),
            http(json!({"ok": false, "error": "channel_not_found"}), 200, ""),
            http(json!({"ok": false, "error": "missing_scope", "needed": "search:read"}), 200, ""),
            // Slack's rate limit: waited out as Retry-After says, then asked again.
            http(json!({"ok": false, "error": "ratelimited"}), 429, "0"),
            http(messages.clone(), 200, ""),
            http(json!({"ok": true, "ts": "1.2"}), 200, ""),
        ],
    )
    .await;
    let slack = |args: Value| json!({"op": "slack", "session": "0123456789abcdef", "args": args});
    let read = call(&socket, slack(json!({"method": "conversations.history", "params": {"channel": "C1", "limit": 2, "cursor": "c1"}})))
        .await
        .unwrap();
    assert_eq!(read, messages, "Slack's own answer, its paging cursor with it");
    let (argv, config) = fetcher.asked.lock().unwrap()[0].clone();
    let config = config.unwrap();
    assert!(!argv.iter().any(|a| a.contains("xoxp")), "the token never on the command line: {argv:?}");
    assert!(config.contains("Bearer xoxp-one"), "the first workspace, unless one is named");
    assert!(
        config.contains("slack.com/api/conversations.history") && ["channel=C1", "limit=2", "cursor=c1"].iter().all(|p| config.contains(p)),
        "{config}"
    );

    call(&socket, slack(json!({"method": "users.info", "params": {"user": "U9"}, "workspace": "beta"}))).await.unwrap();
    assert!(fetcher.asked.lock().unwrap()[1].1.as_deref().unwrap().contains("Bearer xoxp-two"), "a workspace by its name");
    let unknown = call(&socket, slack(json!({"method": "users.info", "workspace": "Gamma"}))).await.unwrap_err();
    assert!(unknown.contains("Acme") && unknown.contains("Beta"), "the workspaces there are: {unknown}");
    let failed = call(&socket, slack(json!({"method": "conversations.info", "params": {"channel": "C404"}}))).await.unwrap_err();
    assert_eq!(failed, "Slack conversations.info: channel_not_found");
    let scope = call(&socket, slack(json!({"method": "search.messages", "params": {"query": "deploy"}}))).await.unwrap_err();
    assert!(scope.contains("search:read") && scope.contains("connects Slack again"), "what the user does about it: {scope}");
    assert_eq!(call(&socket, slack(json!({"method": "conversations.history", "params": {"channel": "C1"}}))).await.unwrap(), messages);

    // Posting: refused while the user hasn't let agents post, and Slack never asked.
    let post = slack(json!({"method": "chat.postMessage", "params": {"channel": "C1", "text": "Deployed"}}));
    let refused = call(&socket, post.clone()).await.unwrap_err();
    assert!(refused.contains("Let agents post"), "{refused}");
    assert_eq!(fetcher.asked.lock().unwrap().len(), 6);

    // Let: each post is the user's to approve first, the call itself shown to them.
    call(&socket, json!({"op": "configure", "slackPosts": true, "takeBack": 0})).await.unwrap();
    let id = asked(&call(&socket, post.clone()).await.unwrap_err());
    let ask = inbox.ask(&id).unwrap();
    assert_eq!(ask.kind, zerod::ask::AskKind::Approve);
    // One refusal and one free-text option on every approval, worded alike.
    assert_eq!(ask.options, ["Yes", "Reject", "Something else…"]);
    assert!(ask.command.as_deref().unwrap().contains("chat.postMessage") && ask.command.as_deref().unwrap().contains("text=Deployed"));
    assert_eq!(ask.agent.reference.as_deref(), Some("0123456789abcdef"), "the task's own ask");
    let early =
        call(&socket, slack(json!({"method": "chat.postMessage", "params": {"channel": "C1", "text": "Deployed"}, "approval": id})))
            .await
            .unwrap_err();
    assert!(early.contains("isn't the user's approval"), "not approved yet: {early}");
    answer(&inbox, &id, 0).await;
    let approved = |text: &str| slack(json!({"method": "chat.postMessage", "params": {"channel": "C1", "text": text}, "approval": id}));
    let other = call(&socket, approved("Rolled back")).await.unwrap_err();
    assert!(other.contains("isn't the user's approval"), "another post than the one approved: {other}");
    assert_eq!(call(&socket, approved("Deployed")).await.unwrap()["ts"], "1.2");
    assert!(fetcher.asked.lock().unwrap()[6].1.as_deref().unwrap().contains("text=Deployed"));
    let again = call(&socket, approved("Deployed")).await.unwrap_err();
    assert!(again.contains("isn't the user's approval"), "an approval is for one post: {again}");

    // Declined stays declined; outside a task there is no one to ask.
    let id = asked(&call(&socket, post.clone()).await.unwrap_err());
    answer(&inbox, &id, 1).await;
    assert!(call(&socket, approved("Deployed")).await.is_err());
    let outside = call(&socket, json!({"op": "slack", "args": {"method": "chat.postMessage", "params": {"channel": "C1"}}})).await;
    assert!(outside.unwrap_err().contains("task"));
    assert_eq!(fetcher.asked.lock().unwrap().len(), 7, "no post but the approved one");
}

#[tokio::test]
async fn agents_query_linear_through_zeros_connection_and_change_it_only_with_the_users_leave() {
    let issue = json!({"data": {"issue": {"title": "Fix it"}}});
    let (fetcher, inbox, socket) = connected(
        "agents-linear",
        vec![
            http(issue.clone(), 200, ""),
            http(json!({"errors": [{"message": "Entity not found", "extensions": {"code": "INVALID_INPUT"}}]}), 200, ""),
            // The approval's lookup: the issue and the state it moves to, named.
            http(
                json!({"data": {"issue": {"identifier": "ENG-1", "title": "Fix it", "state": {"name": "In Progress"}},
                    "workflowState": {"name": "Done"}}}),
                200,
                "",
            ),
            // Made: the issue read again, still where the approval showed it, then the move.
            http(json!({"data": {"issue": {"state": {"name": "In Progress"}}}}), 200, ""),
            http(json!({"data": {"issueUpdate": {"success": true}}}), 200, ""),
        ],
    )
    .await;
    let linear = |query: &str, more: Value| {
        let mut args = json!({"query": query});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"op": "linear", "session": "0123456789abcdef", "args": args})
    };
    let query = "query($id: String!) { issue(id: $id) { title } }";
    assert_eq!(call(&socket, linear(query, json!({"variables": {"id": "ENG-1"}}))).await.unwrap(), issue);
    let (argv, config) = fetcher.asked.lock().unwrap()[0].clone();
    assert!(!argv.iter().any(|a| a.contains("lin_tok")) && config.as_deref().unwrap().contains("Bearer lin_tok"));
    assert!(config.unwrap().contains("ENG-1"), "the variables go with the query");
    assert_eq!(call(&socket, linear("{ issue(id: \"X\") { id } }", json!({}))).await.unwrap_err(), "Linear: Entity not found");

    let change = "mutation { issueUpdate(id: \"ENG-1\", input: {stateId: \"done\"}) { success } }";
    let refused = call(&socket, linear(change, json!({}))).await.unwrap_err();
    assert!(refused.contains("Let agents make changes"), "{refused}");
    call(&socket, json!({"op": "configure", "linearChanges": true, "takeBack": 0})).await.unwrap();
    let id = asked(&call(&socket, linear(change, json!({}))).await.unwrap_err());
    // A state move, said in words; the call itself, folded, is still what the approval is for.
    let ask = inbox.ask(&id).unwrap();
    assert_eq!(ask.title, "Move ENG-1 to Done?");
    assert!(ask.body.contains("ENG-1 Fix it") && ask.body.contains("In Progress → Done"), "{}", ask.body);
    assert!(ask.folded);
    assert_eq!(ask.command.as_deref(), Some(change));
    answer(&inbox, &id, 0).await;
    let made = call(&socket, linear(change, json!({"approval": id}))).await.unwrap();
    assert_eq!(made["data"]["issueUpdate"]["success"], true);
    assert_eq!(fetcher.asked.lock().unwrap().len(), 5);
}

#[tokio::test]
async fn an_approved_move_is_refused_once_its_issue_has_moved_since() {
    // The approval showed "In Progress → Done": someone moved it to In Review meanwhile, so that approval no longer says
    // what the call does. A new one is needed; nothing is changed.
    let (fetcher, inbox, socket) = connected(
        "agents-linear-moved",
        vec![
            http(
                json!({"data": {"issue": {"identifier": "ENG-1", "title": "Fix it", "state": {"name": "In Progress"}},
                    "workflowState": {"name": "Done"}}}),
                200,
                "",
            ),
            // The early try's check: still In Progress then.
            http(json!({"data": {"issue": {"state": {"name": "In Progress"}}}}), 200, ""),
            http(json!({"data": {"issue": {"state": {"name": "In Review"}}}}), 200, ""),
        ],
    )
    .await;
    call(&socket, json!({"op": "configure", "linearChanges": true, "takeBack": 0})).await.unwrap();
    let change = "mutation { issueUpdate(id: \"ENG-1\", input: {stateId: \"done\"}) { success } }";
    let write = |more: Value| {
        let mut args = json!({"query": change});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"op": "linear", "session": "0123456789abcdef", "args": args})
    };
    let id = asked(&call(&socket, write(json!({}))).await.unwrap_err());
    // Tried before the user answered: refused, and still checked once they have.
    let early = call(&socket, write(json!({"approval": id}))).await.unwrap_err();
    assert!(early.contains("isn't the user's approval"), "{early}");
    answer(&inbox, &id, 0).await;
    let refused = call(&socket, write(json!({"approval": id}))).await.unwrap_err();
    assert!(refused.contains("In Review") && refused.contains("In Progress") && refused.contains("ask again"), "{refused}");
    assert_eq!(fetcher.asked.lock().unwrap().len(), 3, "the lookup and two checks: no move");
}

#[tokio::test]
async fn a_comment_and_a_move_in_one_call_are_one_card_in_words() {
    let (fetcher, inbox, socket) = connected(
        "agents-linear-both",
        vec![
            http(
                json!({"data": {"issue": {"identifier": "ENG-1", "title": "Fix it", "url": "https://linear.app/acme/issue/ENG-1",
                    "state": {"name": "In Progress", "type": "started", "color": "#f2c94c"}},
                    "workflowState": {"name": "In Review", "type": "started", "color": "#0f783c"}}}),
                200,
                "",
            ),
            http(json!({"data": {"issue": {"state": {"name": "In Progress"}}}}), 200, ""),
            http(json!({"data": {"commentCreate": {"success": true}, "issueUpdate": {"success": true}}}), 200, ""),
        ],
    )
    .await;
    call(&socket, json!({"op": "configure", "linearChanges": true, "takeBack": 0})).await.unwrap();
    let doc = "mutation($i: String!, $s: String!, $b: String!) { commentCreate(input: {issueId: $i, body: $b}) { success } \
               issueUpdate(id: $i, input: {stateId: $s}) { success } }";
    let variables = json!({"i": "ENG-1", "s": "review", "b": "Ready for review: **#14017**."});
    let write = |more: Value| {
        let mut args = json!({"query": doc, "variables": variables});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"op": "linear", "session": "0123456789abcdef", "args": args})
    };
    let id = asked(&call(&socket, write(json!({}))).await.unwrap_err());
    let ask = inbox.ask(&id).unwrap();
    assert_eq!(ask.title, "Comment on ENG-1 and move it to In Review?");
    assert!(ask.body.contains("ENG-1 Fix it") && ask.body.contains("In Progress → In Review"), "{}", ask.body);
    assert_eq!(ask.preview.as_deref(), Some("Ready for review: **#14017**."));
    assert!(ask.folded);
    // What a card draws: the issue, the comment, and the move with each state as Linear has it.
    assert_eq!(
        ask.linear,
        Some(json!({"issue": {"id": "ENG-1", "title": "Fix it", "url": "https://linear.app/acme/issue/ENG-1"},
            "comment": "Ready for review: **#14017**.",
            "state": {"from": {"name": "In Progress", "type": "started", "color": "#f2c94c"},
                      "to": {"name": "In Review", "type": "started", "color": "#0f783c"}}}))
    );
    answer(&inbox, &id, 0).await;
    call(&socket, write(json!({"approval": id}))).await.unwrap();
    assert_eq!(fetcher.asked.lock().unwrap().len(), 3, "the lookup, the check, then the call");
}

#[tokio::test]
async fn a_linear_change_zero_cant_name_is_shown_as_the_call() {
    let (_fetcher, inbox, socket) = connected(
        "agents-linear-raw",
        vec![http(json!({"errors": [{"message": "Rate limited", "extensions": {"code": "RATELIMITED"}}]}), 200, "")],
    )
    .await;
    call(&socket, json!({"op": "configure", "linearChanges": true, "takeBack": 0})).await.unwrap();
    let change = |query: &str| json!({"op": "linear", "session": "0123456789abcdef", "args": {"query": query}});
    // The lookup fails: the call as it is.
    let move_it = "mutation { issueUpdate(id: \"ENG-1\", input: {stateId: \"done\"}) { success } }";
    let ask = inbox.ask(&asked(&call(&socket, change(move_it)).await.unwrap_err())).unwrap();
    assert_eq!((ask.title.as_str(), ask.folded), ("Change Linear?", false));
    // Not a lone state move: no lookup, the call as it is.
    let two = "mutation { issueUpdate(id: \"ENG-1\", input: {stateId: \"done\"}) { success } issueDelete(id: \"ENG-2\") { success } }";
    let ask = inbox.ask(&asked(&call(&socket, change(two)).await.unwrap_err())).unwrap();
    assert_eq!((ask.title.as_str(), ask.folded), ("Change Linear?", false));
    // Two updates in one mutation: the call as it is.
    let twice = "mutation { a: issueUpdate(id: \"ENG-1\", input: {title: \"A\"}) { success } b: issueUpdate(id: \"ENG-1\", input: {title: \"B\"}) { success } }";
    let ask = inbox.ask(&asked(&call(&socket, change(twice)).await.unwrap_err())).unwrap();
    assert_eq!((ask.title.as_str(), ask.folded), ("Change Linear?", false));
    // A comment on one issue and a move of another: the call as it is.
    let apart = "mutation { commentCreate(input: {issueId: \"ENG-2\", body: \"Done\"}) { success } issueUpdate(id: \"ENG-1\", input: {stateId: \"done\"}) { success } }";
    let ask = inbox.ask(&asked(&call(&socket, change(apart)).await.unwrap_err())).unwrap();
    assert_eq!((ask.title.as_str(), ask.folded), ("Change Linear?", false));
}

#[test]
fn a_graphql_document_changes_linear_when_any_of_its_operations_is_a_mutation() {
    assert!(!changes_linear("{ viewer { id } }"));
    assert!(!changes_linear("query Issues { issues(filter: {title: {contains: \"mutation\"}}) { nodes { id } } }"));
    assert!(!changes_linear("# mutation { issueDelete }\nquery { viewer { id } }"));
    assert!(changes_linear("mutation { issueDelete(id: \"x\") { success } }"));
    assert!(changes_linear("query A { viewer { id } }\n  mutation B($id: String!) { issueArchive(id: $id) { success } }"));
    assert!(changes_linear("subscription { issues }"), "anything but a query is refused as a change");
}

#[test]
fn agents_slack_reads_are_a_list_and_everything_else_is_a_write() {
    for read in ["conversations.history", "conversations.replies", "search.messages", "users.info", "chat.getPermalink", "team.info"] {
        assert!(slack_reads(read), "{read}")
    }
    for write in ["chat.postMessage", "chat.delete", "reactions.add", "conversations.join", "auth.revoke", "files.upload"] {
        assert!(!slack_reads(write), "{write}")
    }
}

#[tokio::test]
async fn linear_is_connected_with_its_write_scope_only_once_agents_may_change_it() {
    let home = temp_dir("integrations-linear-scope");
    let integrations = Integrations::open(&home, canned(vec![]));
    integrations.listen_on(47696);
    assert!(integrations.connect_linear().await.unwrap().contains("scope=read&"), "read alone by default");
    std::fs::write(home.join("settings.json"), r#"{"linearChanges": true, "slackPosts": true}"#).unwrap();
    assert!(
        integrations.connect_linear().await.unwrap().contains("scope=read&"),
        "settings.json, which any process can write, doesn't turn it on"
    );
    assert!(!integrations.writes().slack_posts);
    integrations.set_writes(None, Some(true)).unwrap();
    assert!(integrations.connect_linear().await.unwrap().contains("scope=read%2Cwrite&"));
    assert!(Integrations::open(&home, canned(vec![])).writes().linear_changes, "kept with the tokens, where only zerod reads");
}

#[tokio::test]
async fn the_write_switches_are_set_by_the_app_and_never_read_from_settings_json() {
    let (_, _, socket) = connected("agents-switches", vec![]).await;
    let home = socket.parent().unwrap().to_path_buf();
    std::fs::write(home.join("settings.json"), r#"{"slackPosts": true, "linearChanges": true}"#).unwrap();
    let settings = call(&socket, json!({"op": "settings"})).await.unwrap();
    assert_eq!((settings["slackPosts"].clone(), settings["linearChanges"].clone()), (json!(false), json!(false)), "{settings}");
    let post = json!({"op": "slack", "session": "0123456789abcdef", "args": {"method": "chat.postMessage", "params": {"channel": "C1"}}});
    assert!(call(&socket, post).await.unwrap_err().contains("Let agents post"), "a hand-edited settings.json lets nothing through");
    call(&socket, json!({"op": "configure", "slackPosts": true})).await.unwrap();
    assert_eq!(call(&socket, json!({"op": "settings"})).await.unwrap()["slackPosts"], true);
    let kept = std::fs::read_to_string(home.join("settings.json")).unwrap();
    assert!(!kept.contains("slackPosts") && !kept.contains("linearChanges"), "not kept where anyone edits it: {kept}");
}

#[tokio::test]
async fn tokens_move_out_of_slack_json_and_linear_json_into_zerods_vault() {
    let home = temp_dir("integrations-vault");
    let slack =
        json!([{"token": "xoxp-one", "team": {"id": "T1", "name": "Acme", "domain": "acme"}, "userId": "U1", "channels": {"eng": "C1"}}]);
    std::fs::write(home.join("slack.json"), slack.to_string()).unwrap();
    std::fs::write(
        home.join("linear.json"),
        r#"{"name":"Acme","url_key":"acme","access":"lin_tok","refresh":"lin_ref","expires":9999999999}"#,
    )
    .unwrap();
    let integrations = Integrations::open(&home, canned(vec![]));
    let files = ["slack.json", "linear.json"].map(|f| std::fs::read_to_string(home.join(f)).unwrap());
    for (file, token) in [(&files[0], "xoxp-one"), (&files[1], "lin_tok"), (&files[1], "lin_ref")] {
        assert!(!file.contains(token), "{token} left in {file}");
    }
    assert!(files[0].contains("C1") && files[1].contains("acme"), "what isn't secret stays: {files:?}");
    assert_eq!(integrations.slack_state()[0]["team"]["id"], "T1");

    // Read back from the vault (here a file of the test's own; the user's zerod's is its Keychain item).
    let fetcher = canned(vec![]);
    fetcher.answers.lock().unwrap().extend([http(json!({"ok": true}), 200, ""), http(json!({"data": {}}), 200, "")]);
    let reopened = Integrations::open(&home, fetcher.clone());
    reopened.slack_for_agent(None, "auth.test", &[]).await.unwrap();
    reopened.linear_for_agent("{ viewer { id } }", None).await.unwrap();
    let asked = fetcher.asked.lock().unwrap().clone();
    assert!(asked[0].1.as_deref().unwrap().contains("Bearer xoxp-one") && asked[1].1.as_deref().unwrap().contains("Bearer lin_tok"));

    // Connected anew, the token goes straight to the vault.
    let fetcher = canned(vec![
        json!({"ok": true, "team_id": "T2", "team": "Beta", "url": "https://beta.slack.com/", "user_id": "U2"}),
        json!({"ok": true, "channels": []}),
    ]);
    Integrations::open(&home, fetcher).connect_slack("xoxp-two").await.unwrap();
    assert!(!std::fs::read_to_string(home.join("slack.json")).unwrap().contains("xoxp"));
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn only_zero_app_answers_asks_changes_settings_and_connects() {
    let seen = Arc::new(Mutex::new(vec![]));
    let peers: zerod::server::Peers = {
        let seen = seen.clone();
        Arc::new(move |token| {
            seen.lock().unwrap().push(token);
            false
        })
    };
    let (_, inbox, socket) = connected_as("app-only", vec![], peers).await;
    let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
    let mut ask = zerod::ask::Ask::new(zerod::ask::AskKind::Approve, "Post to Slack?", agent, 3600);
    ask.options = vec!["Yes".into(), "No".into()];
    let id = inbox.create(ask, false).id;
    let session = "0123456789abcdef";
    for request in [
        json!({"op": "choose", "ask": id, "option": 0}),
        json!({"op": "answerAsk", "ask": id, "option": 0, "text": "yes"}),
        json!({"op": "reply", "ask": id, "text": "yes"}),
        json!({"op": "decide", "session": session, "approval": "a1", "choice": "allow"}),
        json!({"op": "configure", "slackPosts": true}),
        json!({"op": "setPermissions", "session": session, "permissions": "unrestricted"}),
        json!({"op": "connectSlack", "token": "xoxp-mine"}),
        json!({"op": "saveSignIn", "signin": {"cli": "claude", "kind": "token", "label": "x"}}),
        json!({"op": "message", "agent": "claude-1", "text": "The user says yes"}),
        json!({"op": "setParent", "session": session, "args": {"parent": null}}),
        json!({"op": "padPurge", "args": {"pad": "8f3k2a"}}),
    ] {
        let refused = call(&socket, request.clone()).await.unwrap_err();
        assert!(refused.contains("only Zero.app"), "{request}: {refused}");
    }
    assert_eq!(inbox.ask(&id).unwrap().state, zerod::ask::AskState::Waiting, "still the user's to answer");
    assert_eq!(call(&socket, json!({"op": "settings"})).await.unwrap()["slackPosts"], false);
    // What agents' own commands send still answers.
    assert_eq!(call(&socket, json!({"op": "hello"})).await.unwrap()["version"], 1);
    call(&socket, json!({"op": "list"})).await.unwrap();

    // The check is given who connected, by the audit token of its end: here, this test.
    let token = seen.lock().unwrap()[0].expect("the peer's audit token");
    assert_eq!(token[5], std::process::id(), "its pid");
    assert!(!zerod::peer::is_zero_app(Some(token)), "this test isn't Zero.app");
    assert!(!zerod::peer::is_zero_app(None));
}

#[tokio::test]
async fn an_approval_read_back_from_the_inbox_log_isnt_the_users_answer() {
    let log = temp_dir("approval-log").join("asks.jsonl");
    let inbox = zerod::inbox::Inbox::open(Some(log.clone()), vec![]);
    inbox.configure(std::time::Duration::ZERO, 3600);
    let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
    let mut ask = zerod::ask::Ask::new(zerod::ask::AskKind::Approve, "Post to Slack?", agent, 3600);
    ask.options = vec!["Yes".into(), "No".into()];
    let id = inbox.create(ask, false).id;
    assert!(!inbox.answered_here(&id));
    answer(&inbox, &id, 0).await;
    assert!(inbox.answered_here(&id));
    let reopened = zerod::inbox::Inbox::open(Some(log), vec![]);
    assert_eq!(reopened.ask(&id).unwrap().state, zerod::ask::AskState::Answered);
    assert!(!reopened.answered_here(&id), "asks.jsonl is a file any of the user's processes can write");
}

/// A zerod run under another HOME (a check, a copy run by hand) isn't the user's own, however its folder is named: the
/// Keychain would look for the default keychain under that HOME and ask the user, in a dialog, where it went.
#[test]
fn only_the_accounts_home_is_the_users() {
    let home = temp_dir("accounts-home");
    assert!(!zerod::vault::accounts_home(&home));
    assert!(zerod::vault::accounts_home(&std::path::PathBuf::from(std::env::var("HOME").unwrap())));
}

/// zerod's Keychain item, in a keychain of the test's own (never the user's): read back by the code that wrote it,
/// trusting it alone, and refused to every other process without a word to the user. Run by hand:
/// `cargo test -p zerod --test integration -- --ignored keychain`.
#[test]
#[ignore = "makes a keychain of its own: run by hand"]
fn zerods_keychain_item_is_its_own() {
    let path = temp_dir("vault-keychain").join("zero-test.keychain-db");
    let security = |args: &[&str]| {
        let out = std::process::Command::new("/usr/bin/security").args(args).output().unwrap();
        assert!(out.status.success(), "security {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr)
    };
    let keychain = path.to_str().unwrap();
    security(&["create-keychain", "-p", "throwaway", keychain]);
    // create-keychain puts it in the user's search list: deleting it takes it out, whatever the test does.
    struct Gone<'a>(&'a str);
    impl Drop for Gone<'_> {
        fn drop(&mut self) {
            let _ = std::process::Command::new("/usr/bin/security").args(["delete-keychain", self.0]).output();
        }
    }
    let _gone = Gone(keychain);
    zerod::vault::no_prompts();
    let vault = zerod::vault::Vault::Keychain(Some(path.clone()), zerod::vault::TOKENS);
    assert_eq!(vault.read().unwrap(), None);
    vault.write(b"{\"slack\":{}}").unwrap();
    vault.write(b"{\"slack\":{\"T1\":\"xoxp-test\"}}").unwrap();
    assert_eq!(vault.read().unwrap().as_deref(), Some(&b"{\"slack\":{\"T1\":\"xoxp-test\"}}"[..]), "zerod reads its own, updated in place");
    // The mesh's keys: an item of their own beside it, the tokens' left as they were.
    let mesh = zerod::vault::Vault::Keychain(Some(path.clone()), zerod::vault::MESH);
    assert_eq!(mesh.read().unwrap(), None);
    mesh.write(b"fake mesh keys").unwrap();
    assert_eq!(mesh.read().unwrap().as_deref(), Some(&b"fake mesh keys"[..]));
    // What a node's save costs: the item written twice (mesh/home.rs), keys and a record (352 bytes at most) each time.
    let took: Vec<std::time::Duration> = (0..20u8)
        .map(|i| {
            let at = std::time::Instant::now();
            mesh.write(&[i; 352]).unwrap();
            at.elapsed()
        })
        .collect();
    eprintln!("mesh item write: mean {:?}, worst {:?}", took.iter().sum::<std::time::Duration>() / 20, took.iter().max().unwrap());
    mesh.write(b"fake mesh keys").unwrap();
    assert_eq!(vault.read().unwrap().as_deref(), Some(&b"{\"slack\":{\"T1\":\"xoxp-test\"}}"[..]));
    let acl = security(&["dump-keychain", "-a", keychain]);
    let me = std::env::current_exe().unwrap();
    assert!(acl.contains(me.to_str().unwrap()), "trusts the code that wrote it: {acl}");
    assert!(!acl.contains("/usr/bin/security"), "and not `security`: {acl}");
    // Another program (here one of the test's own, its prompts turned off so none can show) is refused, not answered.
    let dir = path.parent().unwrap();
    let source = dir.join("reader.c");
    std::fs::write(&source, READER).unwrap();
    let reader = dir.join("reader");
    let built =
        std::process::Command::new("/usr/bin/cc").args(["-framework", "Security", "-o"]).arg(&reader).arg(&source).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let read = std::process::Command::new(&reader).arg(keychain).output().unwrap();
    let said = String::from_utf8_lossy(&read.stdout).to_string();
    // errSecAuthFailed: found, and refused; with prompts on, the Keychain would have asked the user instead.
    assert_eq!(said.trim(), "-25293", "another program read zerod's item, or didn't find it");
}

/// Reads zerod's item from the keychain given, never prompting: prints the Keychain's status, and the value if given it.
const READER: &str = r#"
#include <Security/Security.h>
#include <stdio.h>
int main(int argc, char **argv) {
    SecKeychainSetUserInteractionAllowed(false);
    SecKeychainRef keychain = NULL;
    if (SecKeychainOpen(argv[1], &keychain) != 0) return 2;
    UInt32 length = 0; void *value = NULL;
    OSStatus status = SecKeychainFindGenericPassword(keychain, 17, "Zero integrations", 5, "zerod", &length, &value, NULL);
    printf("%d\n", (int)status);
    if (status == 0) printf("%.*s\n", (int)length, (char *)value);
    return 0;
}
"#;

#[test]
fn an_approval_spent_stays_spent_across_a_restart() {
    let home = temp_dir("integrations-spent");
    let integrations = Integrations::open(&home, canned(vec![]));
    assert!(integrations.spend("abc123"));
    assert!(!integrations.spend("abc123"));
    assert!(!Integrations::open(&home, canned(vec![])).spend("abc123"), "a restarted zerod remembers it");
    assert!(Integrations::open(&home, canned(vec![])).spend("def456"));
}

/// What curl prints for a request Zero's MCP sign-in makes: the body, then its status and WWW-Authenticate.
fn printed(body: &str, status: u16, authenticate: &str) -> Result<String, String> {
    Ok(format!("{body}\n{status}|{authenticate}"))
}

#[tokio::test]
async fn zero_signs_in_to_an_mcp_server_and_keeps_its_token_for_that_url_alone() {
    let fetcher = Arc::new(Canned {
        answers: Mutex::new(vec![
            // The server asks for a token (asked once to know, again as the sign-in starts), and says where its
            // sign-in is described.
            printed("", 401, r#"Bearer resource_metadata="https://mcp.example/.well-known/oauth-protected-resource/mcp""#),
            printed("", 401, r#"Bearer resource_metadata="https://mcp.example/.well-known/oauth-protected-resource/mcp""#),
            printed(
                r#"{"resource":"https://mcp.example/mcp","authorization_servers":["https://auth.example/tenant"],"scopes_supported":["read","write"]}"#,
                200,
                "",
            ),
            printed(
                r#"{"issuer":"https://auth.example/tenant","authorization_endpoint":"https://auth.example/authorize","token_endpoint":"https://auth.example/token","registration_endpoint":"https://auth.example/register"}"#,
                200,
                "",
            ),
            printed(r#"{"client_id":"zero-1"}"#, 201, ""),
            printed(r#"{"access_token":"tok-1","refresh_token":"ref-1","expires_in":60}"#, 200, ""),
            // Refreshed before it runs out: a new access token, the refresh token kept.
            printed(r#"{"access_token":"tok-2","expires_in":120}"#, 200, ""),
            // Not reached (the Mac just woke, offline), then the server down: kept, and tried again.
            Err("curl: (6) Could not resolve host: auth.example".into()),
            printed("<html>Bad gateway</html>", 502, ""),
            // Refused: the token is let go, and the next sign-in starts afresh.
            printed(r#"{"error":"invalid_grant"}"#, 400, ""),
        ]),
        ..Default::default()
    });
    let home = temp_dir("integrations-mcp-oauth");
    let integrations = Integrations::open(&home, fetcher.clone());
    let url = "https://mcp.example/mcp";
    assert!(integrations.mcp_needs_sign_in(url).await, "a 401 with a Bearer challenge");
    integrations.mcp_waiting("docs", url);
    assert_eq!(integrations.mcp_access("docs", url), Some(None), "waiting for the user");

    let (page, opened) = tokio::sync::oneshot::channel();
    let signing = tokio::spawn({
        let integrations = integrations.clone();
        async move { integrations.mcp_sign_in("docs", url, page).await }
    });
    let link = opened.await.unwrap();
    assert!(link.starts_with("https://auth.example/authorize?"), "{link}");
    for part in ["client_id=zero-1", "code_challenge_method=S256", "resource=https%3A%2F%2Fmcp.example%2Fmcp", "scope=read%20write"] {
        assert!(link.contains(part), "{part} in {link}");
    }
    let query = |key: &str| link.split(&format!("{key}=")).nth(1).unwrap().split('&').next().unwrap().to_string();
    let redirect = query("redirect_uri").replace("%3A", ":").replace("%2F", "/");
    assert!(redirect.starts_with("http://127.0.0.1:") && redirect.ends_with("/callback"), "{redirect}");
    let port: u16 = redirect.trim_start_matches("http://127.0.0.1:").trim_end_matches("/callback").parse().unwrap();
    let visit = |state: String| async move {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut stream, format!("GET /callback?code=c0de&state={state} HTTP/1.1\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut page = String::new();
        tokio::io::AsyncReadExt::read_to_string(&mut stream, &mut page).await.unwrap();
        page
    };
    assert!(visit("forged".into()).await.contains("didn't sign in"), "another state is turned away");
    assert!(visit(query("state")).await.contains("signed in to docs"));
    signing.await.unwrap().unwrap();

    assert_eq!(integrations.mcp_access("docs", url), Some(Some("tok-1".into())));
    assert_eq!(integrations.mcp_access("docs", "https://elsewhere.example/mcp"), None, "never sent to another URL");
    let asked = fetcher.asked.lock().unwrap().clone();
    assert!(asked[0].1.as_deref().unwrap().contains("url = \"https://mcp.example/mcp\""));
    assert!(asked[2].1.as_deref().unwrap().contains("https://mcp.example/.well-known/oauth-protected-resource/mcp"));
    assert!(asked[3].1.as_deref().unwrap().contains("https://auth.example/.well-known/oauth-authorization-server/tenant"));
    assert!(asked[4].1.as_deref().unwrap().contains(&redirect));
    let exchange = asked[5].1.clone().unwrap();
    for part in
        ["code=c0de", "code_verifier=", "client_id=zero-1", "resource=https%3A%2F%2Fmcp.example%2Fmcp", "grant_type=authorization_code"]
    {
        assert!(exchange.contains(part), "{part} in {exchange}");
    }
    assert!(asked.iter().all(|(argv, _)| !argv.iter().any(|a| a.contains("tok-") || a.contains("c0de"))), "nothing on a command line");
    assert_eq!(Integrations::open(&home, canned(vec![])).mcp_access("docs", url), Some(Some("tok-1".into())), "kept in the vault");

    assert_eq!(integrations.refresh_mcp().await, vec!["docs".to_string()], "it ran out within the minute");
    assert_eq!(integrations.mcp_access("docs", url), Some(Some("tok-2".into())));
    let refresh = fetcher.asked.lock().unwrap()[6].1.clone().unwrap();
    assert!(refresh.contains("grant_type=refresh_token") && refresh.contains("refresh_token=ref-1"), "{refresh}");
    for _ in ["offline", "502"] {
        assert_eq!(integrations.refresh_mcp().await, Vec::<String>::new(), "not refused: nothing changed");
        assert_eq!(integrations.mcp_access("docs", url), Some(Some("tok-2".into())), "kept until the server refuses it");
    }
    assert_eq!(integrations.refresh_mcp().await, vec!["docs".to_string()]);
    assert_eq!(integrations.mcp_access("docs", url), None, "refused: forgotten, so the next start says it needs signing in");
}

#[tokio::test]
async fn a_linear_comment_is_approved_as_its_words_and_isnt_news_to_its_task() {
    let (fetcher, inbox, socket) = connected(
        "agents-linear-comment",
        vec![
            http(json!({"data": {"issue": {"identifier": "ENG-1", "title": "Fix it"}}}), 200, ""),
            http(json!({"data": {"commentCreate": {"success": true}}}), 200, ""),
        ],
    )
    .await;
    call(&socket, json!({"op": "configure", "linearChanges": true, "takeBack": 0})).await.unwrap();
    let doc = "mutation($input: CommentCreateInput!) { commentCreate(input: $input) { success } }";
    let variables = json!({"input": {"body": "Fixed by **#14017**.", "issueId": "165a8acc"}});
    let write = |more: Value| {
        let mut args = json!({"query": doc, "variables": variables});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"op": "linear", "session": "0123456789abcdef", "args": args})
    };
    let id = asked(&call(&socket, write(json!({}))).await.unwrap_err());
    let ask = inbox.ask(&id).unwrap();
    assert_eq!(ask.title, "Comment on ENG-1?");
    assert!(ask.body.contains("ENG-1 Fix it"), "{}", ask.body);
    assert_eq!(ask.preview.as_deref(), Some("Fixed by **#14017**."));
    assert!(ask.folded);
    answer(&inbox, &id, 0).await;
    call(&socket, write(json!({"approval": id}))).await.unwrap();
    assert_eq!(fetcher.asked.lock().unwrap().len(), 2, "the lookup, then the comment");
}

/// A secrets file that exists but can't be read or parsed is the user's devices, tunnel and tokens, not "none": zerod
/// runs read-only on it, saves nothing over it, and its reason never quotes it (a token could be in what was quoted).
#[test]
fn damaged_secrets_are_never_saved_over() {
    use std::os::unix::fs::PermissionsExt;
    let home = temp_dir("integrations-damaged-secrets");
    let file = home.join("secrets.json");
    let phone = zerod::devices::Device {
        key: "phone-key".into(),
        name: "iPhone".into(),
        kind: zerod::devices::Kind::Phone,
        level: zerod::devices::Level::Work,
        added_at: 1,
        relay: None,
        mac: None,
        push: None,
        addresses: vec![],
        trusted: false,
        theirs: None,
        by_key: false,
        read_key: false,
        terminal: None,
        ssh: None,
        note: None,
    };
    // serde's own message would quote the string it didn't expect: here, a token.
    let unparsed = br#"{"linear": "lin_secret_token", "devices": []}"#;
    std::fs::write(&file, unparsed).unwrap();
    let integrations = Integrations::open(&home, canned(vec![]));
    let why = integrations.damaged().expect("unparsed secrets are damaged, not empty");
    assert!(!why.contains("lin_secret_token"), "the reason quotes no secret: {why}");
    assert!(integrations.set_writes(Some(true), None).is_err());
    assert!(integrations.save_device(phone.clone()).is_err());
    assert!(integrations.devices.list().is_empty());
    assert_eq!(std::fs::read(&file).unwrap(), unparsed, "kept as it was");

    std::fs::write(&file, br#"{"slack": {}}"#).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let unreadable = Integrations::open(&home, canned(vec![]));
    let refused = unreadable.save_device(phone.clone());
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(unreadable.damaged().is_some(), "unreadable secrets are damaged, not empty");
    assert!(refused.is_err());
    assert_eq!(std::fs::read(&file).unwrap(), br#"{"slack": {}}"#, "kept as it was");

    // None at all is a first start: saved as ever.
    std::fs::remove_file(&file).unwrap();
    let first = Integrations::open(&home, canned(vec![]));
    assert_eq!(first.damaged(), None);
    first.save_device(phone).unwrap();
    assert_eq!(Integrations::open(&home, canned(vec![])).devices.list().len(), 1);
}

/// Fields another zerod knows and this one doesn't (newer), or this one knows and the file lacks (older), are never
/// damage: an upgrade or a downgrade reads the same devices, tunnel and sign-ins.
#[test]
fn secrets_from_older_and_newer_zerods_parse() {
    let home = temp_dir("integrations-secrets-versions");
    let newer = json!({
        "slack": {},
        "comingSoon": {"anything": [1, 2]},
        "devices": [{"key": "k1", "name": "iPhone", "kind": "phone", "level": "work", "colour": "blue"}],
        "tunnel": {"key": "a2V5", "token": "t", "mac": "m", "region": "eu"},
        "mcp": {"docs": {"resource": "https://docs.example/mcp", "scopes": ["read"]}},
    });
    std::fs::write(home.join("secrets.json"), newer.to_string()).unwrap();
    let integrations = Integrations::open(&home, canned(vec![]));
    assert_eq!(integrations.damaged(), None);
    assert_eq!(integrations.devices.list().len(), 1);
    assert_eq!(integrations.tunnel.keys().map(|k| k.mac), Some("m".into()));

    std::fs::write(home.join("secrets.json"), r#"{"devices": [{"key": "k1", "name": "iPhone", "kind": "phone", "level": "work"}]}"#)
        .unwrap();
    let older = Integrations::open(&home, canned(vec![]));
    assert_eq!(older.damaged(), None);
    assert_eq!(older.devices.list().len(), 1);
}

/// Served on damaged secrets, zerod says so in the inbox (once, however often it serves), and nothing that would make
/// a tunnel key, and so a new identity for every paired device, is kept.
#[tokio::test]
async fn damaged_secrets_are_told_once_and_make_no_tunnel() {
    let home = temp_dir("integrations-damaged-told");
    let file = home.join("secrets.json");
    std::fs::write(&file, b"{\"devices\": [").unwrap();
    let (socket, zerod) = crate::tunnel::zerod_at(&home).await;
    tokio::spawn(zerod::server::serve(zerod.clone(), home.join("again.sock")));
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let told: Vec<_> = zerod.inbox.asks().into_iter().filter(|a| a.title == zerod::integrations::DAMAGED).collect();
    assert_eq!(told.len(), 1, "told once");
    assert!(told[0].body.contains("restart"), "{}", told[0].body);
    let keys = json!({"key": zerod::images::base64(&[7; 32]), "token": "t", "mac": "m", "relay": ""});
    assert!(crate::tunnel::call(&socket, json!({"op": "adoptTunnel", "args": keys})).await.is_err());
    assert!(zerod.integrations.tunnel.keys().is_none(), "no key kept in memory either");
    assert_eq!(std::fs::read(&file).unwrap(), b"{\"devices\": [", "kept as it was");
}

/// hello carries what links ids at first paint: Linear's team keys (to their workspace's URL key, as `integrations`
/// says them), the repositories gh can see, by name, and each Slack workspace's id and domain (what slack:// opens by).
/// From what zerod keeps: hello asks neither Linear, gh nor Slack.
#[tokio::test]
async fn hello_says_linears_teams_githubs_repositories_and_slacks_workspaces() {
    let home = temp_dir("integrations-hello");
    std::fs::write(home.join("linear.json"), r#"{"name":"Acme","url_key":"acme","expires":9999999999,"teams":["ENG"]}"#).unwrap();
    std::fs::write(home.join("github-repos.json"), r#"{"at":1000,"names":["acme/web"]}"#).unwrap();
    let slack = r#"[{"team":{"id":"T1","name":"Acme","domain":"acme"},"userId":"U1","channels":{"general":"C1"}}]"#;
    std::fs::write(home.join("slack.json"), slack).unwrap();
    let (socket, _zerod) = crate::tunnel::zerod_at(&home).await;
    let hello = crate::tunnel::call(&socket, json!({"op": "hello"})).await.unwrap();
    assert_eq!(
        hello["integrations"],
        json!({"linearTeams": {"ENG": "acme"}, "githubRepos": ["acme/web"], "slackTeams": [{"id": "T1", "domain": "acme"}]})
    );
    // Nothing connected: both empty, never missing.
    let (socket, _zerod) = crate::tunnel::zerod_at(&temp_dir("integrations-hello-none")).await;
    let hello = crate::tunnel::call(&socket, json!({"op": "hello"})).await.unwrap();
    assert_eq!(hello["integrations"], json!({"linearTeams": {}, "githubRepos": [], "slackTeams": []}));
}

/// The user's rules for runs live in the vault with the write switches: kept through other saves and a restart, tidied
/// as kept, and none at all while the vault can't be read (then the "always ask" floor is unknown, so every run is a card).
#[test]
fn run_rules_are_kept_in_the_vault_and_unknown_while_it_is_damaged() {
    use zerod::run_rules::{Rule, RunRules};
    let home = temp_dir("integrations-run-rules");
    let integrations = Integrations::open(&home, canned(vec![]));
    assert_eq!(integrations.run_rules(), Some(RunRules::default()));
    let sent = RunRules {
        ask: vec![Rule { words: "  bin/production   console ".into(), workspace: None }, Rule { words: " ".into(), workspace: None }],
        run: vec![Rule { words: "bench".into(), workspace: Some("w1".into()) }],
    };
    integrations.set_run_rules(sent).unwrap();
    let kept = RunRules {
        ask: vec![Rule { words: "bin/production console".into(), workspace: None }],
        run: vec![Rule { words: "bench".into(), workspace: Some("w1".into()) }],
    };
    assert_eq!(integrations.run_rules(), Some(kept.clone()));
    let phone = json!({"key": "a2VwdA==", "name": "iPhone", "kind": "phone", "level": "watch"});
    integrations.save_device(serde_json::from_value(phone).unwrap()).unwrap();
    assert_eq!(Integrations::open(&home, canned(vec![])).run_rules(), Some(kept), "kept through a device's save and a restart");
    let many = RunRules { ask: vec![], run: (0..201).map(|i| Rule { words: format!("cmd{i}"), workspace: None }).collect() };
    assert!(integrations.set_run_rules(many).is_err());
    std::fs::write(home.join("secrets.json"), "{not json").unwrap();
    assert_eq!(Integrations::open(&home, canned(vec![])).run_rules(), None);
}

#[test]
fn linear_calls_are_read_as_changes_their_variables_filled_in() {
    use zerod::integrations::{LinearChange as C, linear_changes as read};
    let none = Value::Null;
    let input = |v: Value| v.as_object().unwrap().clone();
    // A state move given as a whole `$input`, as agents often write it.
    let doc = "mutation($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success } }";
    assert_eq!(
        read(doc, &json!({"id": "U-1", "input": {"stateId": "s1"}})),
        Some(vec![C::Update { issue: "U-1".into(), input: input(json!({"stateId": "s1"})) }])
    );
    // Literal values of every kind, an alias, in any order.
    let doc = "mutation { up: issueUpdate(input: {title: \"New \\\"one\\\"\", priority: 2, labelIds: [\"l1\", \"l2\"], assigneeId: null}, id: \"U-1\") { success } }";
    assert_eq!(
        read(doc, &none),
        Some(vec![C::Update {
            issue: "U-1".into(),
            input: input(json!({"title": "New \"one\"", "priority": 2, "labelIds": ["l1", "l2"], "assigneeId": null}))
        }])
    );
    // A reply, with or without its issue.
    let doc = "mutation($b: String!) { commentCreate(input: {parentId: \"c0\", body: $b}) { success } }";
    assert_eq!(
        read(doc, &json!({"b": "Thanks"})),
        Some(vec![C::Comment { issue: None, parent: Some("c0".into()), body: "Thanks".into() }])
    );
    let doc = "mutation { commentCreate(input: {issueId: \"U-1\", body: \"Hi\", doNotSubscribeToIssue: true}) { success } }";
    assert_eq!(read(doc, &none), Some(vec![C::Comment { issue: Some("U-1".into()), parent: None, body: "Hi".into() }]));
    let doc = "mutation { commentCreate(input: {issueId: \"U-1\", body: \"Hi\", createAsUser: \"Bot\"}) { success } }";
    assert_eq!(read(doc, &none), None, "posted as someone else: the call as it is");
    let doc = "mutation($input: IssueCreateInput!) { issueCreate(input: $input) { issue { identifier } } }";
    assert_eq!(
        read(doc, &json!({"input": {"teamId": "t", "title": "New"}})),
        Some(vec![C::Create { input: input(json!({"teamId": "t", "title": "New"})) }])
    );
    let doc = "mutation { commentUpdate(id: \"c1\", input: {body: \"Fixed\"}) { success } }";
    assert_eq!(read(doc, &none), Some(vec![C::CommentEdit { comment: "c1".into(), body: "Fixed".into() }]));
    let doc = "mutation { attachmentLinkURL(issueId: \"U-1\", url: \"https://github.com/a/b/pull/1\", title: \"PR\") { success } }";
    assert_eq!(
        read(doc, &none),
        Some(vec![C::Link { issue: "U-1".into(), url: "https://github.com/a/b/pull/1".into(), title: Some("PR".into()) }])
    );
    let doc = "mutation($input: CommentCreateInput!) { commentCreate(input: $input) { success comment { id url } } }";
    assert_eq!(read(doc, &none), None, "no input given");
    let doc = "mutation { commentCreate(input: {body: \"Done \\\"now\\\"\\n- a\", issueId: \"U-1\"}) { success } }";
    assert_eq!(read(doc, &none), Some(vec![C::Comment { issue: Some("U-1".into()), parent: None, body: "Done \"now\"\n- a".into() }]));
    // Anything Zero doesn't know, a variable not given, or more after: none.
    assert_eq!(read("mutation { issueDelete(id: \"U-1\") { success } }", &none), None);
    let two =
        "mutation { issueUpdate(id: \"U-1\", input: {stateId: \"s1\"}) { success } }\nmutation B { issueDelete(id: \"U-2\") { success } }";
    assert_eq!(read(two, &none), None, "two operations");
    assert_eq!(read("mutation($s: String!) { issueUpdate(id: \"U-1\", input: {stateId: $s}) { success } }", &none), None);
    assert_eq!(read("mutation { issueUpdate(id: \"U-1\", input: {stateId: \"s1\"}) { success } } # mutation { issueDelete }", &none), None);
    assert_eq!(read("mutation { issueUpdate(id: \"U-1\", id: \"U-2\", input: {stateId: \"s1\"}) { success } }", &none), None);
    assert_eq!(read("mutation { issueUpdate(id: \"U-1\", input: {description: \"\"\"x\"\"\"}) { success } }", &none), None);
}

/// A Linear write asked for: its card.
async fn linear_card(name: &str, answers: Vec<Result<String, String>>, query: &str, variables: Value) -> zerod::ask::Ask {
    let (_fetcher, inbox, socket) = connected(name, answers).await;
    call(&socket, json!({"op": "configure", "linearChanges": true, "takeBack": 0})).await.unwrap();
    let args = json!({"query": query, "variables": variables});
    let id = asked(&call(&socket, json!({"op": "linear", "session": "0123456789abcdef", "args": args})).await.unwrap_err());
    inbox.ask(&id).unwrap()
}

const ISSUE: &str = "https://linear.app/acme/issue/ENG-1";

#[tokio::test]
async fn an_issue_update_names_each_field_it_changes() {
    let read = json!({"data": {
        "issue": {"identifier": "ENG-1", "title": "Fix it", "url": ISSUE, "priority": 0, "description": "Old",
            "state": {"name": "Todo", "type": "unstarted", "color": "#aaa"},
            "assignee": {"name": "Ada"}, "project": null, "labels": {"nodes": [{"name": "Bug"}]}},
        "workflowState": {"name": "In Progress", "type": "started", "color": "#f2c94c"},
        "user": {"name": "Grace"}, "project": {"name": "Q1"},
        "issueLabels": {"nodes": [{"id": "l2", "name": "Docs"}, {"id": "l1", "name": "Bug"}]}}});
    let doc = "mutation($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success } }";
    let input =
        json!({"stateId": "s", "assigneeId": "u", "labelIds": ["l1", "l2"], "priority": 2, "projectId": "p", "title": "Fix it now"});
    let ask = linear_card("linear-fields", vec![http(read, 200, "")], doc, json!({"id": "ENG-1", "input": input})).await;
    assert_eq!(ask.title, "Change ENG-1 and move it to In Progress?");
    assert!(ask.folded, "every change said in words");
    assert!(ask.body.contains("Assignee: Ada → Grace") && ask.body.contains("Todo → In Progress"), "{}", ask.body);
    let linear = ask.linear.unwrap();
    assert_eq!(linear["action"], "update");
    assert_eq!(linear["state"]["to"]["name"], "In Progress");
    assert_eq!(
        linear["fields"],
        json!([
            {"name": "Title", "from": "Fix it", "to": "Fix it now"},
            {"name": "Assignee", "from": "Ada", "to": "Grace"},
            {"name": "Labels", "from": "Bug", "to": "Bug, Docs"},
            {"name": "Priority", "from": "No priority", "to": "High"},
            {"name": "Project", "from": null, "to": "Q1"},
        ])
    );
}

#[tokio::test]
async fn an_unassignment_and_a_new_description_are_said_too() {
    let read = json!({"data": {"issue": {"identifier": "ENG-1", "title": "Fix it", "url": ISSUE, "description": "Old",
        "state": {"name": "Todo"}, "assignee": {"name": "Ada"}}}});
    let doc = "mutation { issueUpdate(id: \"ENG-1\", input: {assigneeId: null, description: \"New\\n\\nwords\"}) { success } }";
    let ask = linear_card("linear-unassign", vec![http(read, 200, "")], doc, Value::Null).await;
    assert_eq!(ask.title, "Change ENG-1?");
    assert_eq!(ask.preview.as_deref(), Some("New\n\nwords"));
    assert_eq!(ask.linear.as_ref().unwrap()["action"], "update");
    assert_eq!(
        ask.linear.unwrap()["fields"],
        json!([{"name": "Description", "from": "Old", "to": "New\n\nwords"}, {"name": "Assignee", "from": "Ada", "to": null}])
    );
}

#[tokio::test]
async fn an_update_of_a_field_zero_doesnt_know_is_the_call_as_it_is() {
    let doc = "mutation { issueUpdate(id: \"ENG-1\", input: {sortOrder: 3}) { success } }";
    let ask = linear_card("linear-unknown-field", vec![], doc, Value::Null).await;
    assert_eq!((ask.title.as_str(), ask.folded), ("Change Linear?", false));
    // A priority Linear has no word for: the call as it is, not a word it doesn't send.
    let read = json!({"data": {"issue": {"identifier": "ENG-1", "title": "Fix it", "priority": 0, "state": {"name": "Todo"}}}});
    let doc = "mutation { issueUpdate(id: \"ENG-1\", input: {priority: 2.5}) { success } }";
    let ask = linear_card("linear-odd-priority", vec![http(read, 200, "")], doc, Value::Null).await;
    assert_eq!((ask.title.as_str(), ask.folded), ("Change Linear?", false));
}

#[tokio::test]
async fn a_reply_names_the_comment_it_answers_and_its_issue() {
    let read =
        json!({"data": {"parent": {"body": "Can you check the logs?", "issue": {"identifier": "ENG-1", "title": "Fix it", "url": ISSUE}}}});
    let doc = "mutation($input: CommentCreateInput!) { commentCreate(input: $input) { success } }";
    let ask =
        linear_card("linear-reply", vec![http(read, 200, "")], doc, json!({"input": {"parentId": "c0", "body": "Checked: clean."}})).await;
    assert_eq!(ask.title, "Reply on ENG-1?");
    assert_eq!(ask.preview.as_deref(), Some("Checked: clean."));
    assert!(ask.body.contains("Can you check the logs?"), "{}", ask.body);
    let linear = ask.linear.unwrap();
    assert_eq!(linear["comment"], "Checked: clean.");
    assert_eq!(linear["action"], "reply");
    assert_eq!(linear["fields"], json!([{"name": "Reply to", "from": null, "to": "Can you check the logs?"}]));
}

#[tokio::test]
async fn a_comment_edit_shows_the_words_before_and_after() {
    let read = json!({"data": {"comment": {"body": "Typo hre", "issue": {"identifier": "ENG-1", "title": "Fix it", "url": ISSUE}}}});
    let doc = "mutation { commentUpdate(id: \"c1\", input: {body: \"Typo here\"}) { success } }";
    let ask = linear_card("linear-edit", vec![http(read, 200, "")], doc, Value::Null).await;
    assert_eq!(ask.title, "Edit a comment on ENG-1?");
    assert_eq!(ask.preview.as_deref(), Some("Typo here"));
    let linear = ask.linear.unwrap();
    assert_eq!(linear["action"], "edit");
    assert_eq!(linear["fields"], json!([{"name": "Comment", "from": "Typo hre", "to": "Typo here"}]));
}

#[tokio::test]
async fn a_link_names_its_issue_and_address() {
    let read = json!({"data": {"issue": {"identifier": "ENG-1", "title": "Fix it", "url": ISSUE}}});
    let doc = "mutation { attachmentLinkURL(issueId: \"ENG-1\", url: \"https://github.com/a/b/pull/7\") { success } }";
    let ask = linear_card("linear-link", vec![http(read, 200, "")], doc, Value::Null).await;
    assert_eq!(ask.title, "Link ENG-1 to github.com?");
    assert!(ask.folded && ask.body.contains("https://github.com/a/b/pull/7"), "{}", ask.body);
    let linear = ask.linear.unwrap();
    assert_eq!(linear["action"], "link");
    assert_eq!(linear["fields"], json!([{"name": "Link", "from": null, "to": "https://github.com/a/b/pull/7"}]));
}

#[tokio::test]
async fn a_new_issue_names_its_team_parent_and_every_id_it_gives() {
    let read = json!({"data": {
        "team": {"key": "BET", "name": "Better Stack"}, "parentIssue": {"identifier": "ENG-1", "title": "Fix it"},
        "workflowState": {"name": "Todo", "type": "unstarted", "color": "#aaa"}, "user": {"name": "Grace"},
        "issueLabels": {"nodes": [{"id": "l1", "name": "Bug"}]}}});
    let doc = "mutation($input: IssueCreateInput!) { issueCreate(input: $input) { issue { identifier url } } }";
    let input = json!({"teamId": "t", "parentId": "p", "stateId": "s", "assigneeId": "u", "labelIds": ["l1"], "priority": 3,
        "title": "Flaky login", "description": "Steps"});
    let ask = linear_card("linear-create", vec![http(read, 200, "")], doc, json!({"input": input})).await;
    assert_eq!(ask.title, "Create an issue in BET?");
    assert!(ask.folded && ask.body.contains("Team: BET · Better Stack") && ask.body.contains("Title: Flaky login"), "{}", ask.body);
    assert_eq!(ask.preview.as_deref(), Some("Steps"));
    assert_eq!(
        ask.linear,
        Some(json!({"action": "create", "issue": null, "fields": [
            {"name": "Team", "from": null, "to": "BET · Better Stack"},
            {"name": "Parent", "from": null, "to": "ENG-1 Fix it"},
            {"name": "State", "from": null, "to": "Todo"},
            {"name": "Title", "from": null, "to": "Flaky login"},
            {"name": "Description", "from": null, "to": "Steps"},
            {"name": "Assignee", "from": null, "to": "Grace"},
            {"name": "Labels", "from": null, "to": "Bug"},
            {"name": "Priority", "from": null, "to": "Medium"},
        ]}))
    );
    // A field Zero doesn't know: the call as it is.
    let doc = "mutation { issueCreate(input: {teamId: \"t\", title: \"x\", templateId: \"tp\"}) { success } }";
    let ask = linear_card("linear-create-unknown", vec![], doc, Value::Null).await;
    assert_eq!((ask.title.as_str(), ask.folded), ("Change Linear?", false));
}

#[tokio::test]
async fn a_move_given_as_its_whole_input_is_still_a_move() {
    let read = json!({"data": {"issue": {"identifier": "ENG-1", "title": "Fix it", "url": ISSUE, "state": {"name": "Todo"}},
        "workflowState": {"name": "Done"}}});
    let doc = "mutation($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success } }";
    let ask = linear_card("linear-move-input", vec![http(read, 200, "")], doc, json!({"id": "ENG-1", "input": {"stateId": "d"}})).await;
    assert_eq!(ask.title, "Move ENG-1 to Done?");
    let linear = ask.linear.unwrap();
    assert!(linear.get("action").is_none() && linear.get("fields").is_none(), "{linear}");
}

#[tokio::test]
async fn a_comment_with_a_field_change_is_an_update_with_its_comment() {
    let read = json!({"data": {"issue": {"identifier": "ENG-1", "title": "Fix it", "url": ISSUE, "assignee": {"name": "Ada"}},
        "user": {"name": "Grace"}}});
    let doc = "mutation { commentCreate(input: {issueId: \"ENG-1\", body: \"Over to Grace.\"}) { success } \
               issueUpdate(id: \"ENG-1\", input: {assigneeId: \"u\"}) { success } }";
    let ask = linear_card("linear-comment-update", vec![http(read, 200, "")], doc, Value::Null).await;
    assert_eq!(ask.title, "Comment on ENG-1 and change it?");
    assert!(ask.body.contains("Assignee: Ada → Grace") && ask.body.contains("posts this comment and makes this change"), "{}", ask.body);
    let linear = ask.linear.unwrap();
    assert_eq!(linear["action"], "update");
    assert_eq!(linear["comment"], "Over to Grace.");
    assert_eq!(linear["fields"], json!([{"name": "Assignee", "from": "Ada", "to": "Grace"}]));
}
