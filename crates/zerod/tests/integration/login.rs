//! `zero login`: a one-time link that pairs a browser with this machine at Work, five minutes, as serve prints, and
//! its hosted console form, with a short code against phishing. Whoever runs `zero` here gets one, a task's agent too
//! (the user, 2026-12-23); a device's connection pairs a browser with pairBrowser instead. On a machine with something
//! to take (in an account, or with sign-ins), a browser that pairs with a task's link waits for the user's Allow
//! (add-machine PLAN.md 4.3); the user's own terminal never asks.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::common::temp_dir;
use crate::tunnel::{Relay, call, zerod_in};

const ASK: &str = "A browser asks to pair with this machine";

async fn up(socket: &std::path::Path) {
    while tokio::net::UnixStream::connect(socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
}

fn a_pair_link(given: &Value) {
    let link = given["link"].as_str().unwrap_or_else(|| panic!("{given}"));
    let invite = zerod::tunnel::Invite::parse(link).unwrap();
    assert_eq!(given["code"], json!(invite.code), "{given}");
    // The console's form for the hosted relay's links (remote.rs checks it); this one's relay isn't, so none.
    assert_eq!(given["console"], json!(zerod::tunnel::console_link(link)), "{given}");
    assert!(given["until"].as_i64().is_some_and(|until| until > zerod::now()), "{given}");
    // A short code against phishing: `zero login` prints it, and the console's Add screen shows it from the fragment.
    let check = given["check"].as_str().unwrap_or_else(|| panic!("{given}"));
    let plain = |c: char| "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c);
    assert!(check.len() == 7 && check.chars().enumerate().all(|(i, c)| if i == 3 { c == '-' } else { plain(c) }), "{check}");
    assert!(link.ends_with(&format!("&check={check}")), "{link}");
}

/// A zerod with a tunnel and no relay, serving zerod.sock and the agents' socket, and a task started on it whose
/// agent is the only peer on the agents' socket.
async fn serving(name: &str) -> (zerod::server::Zerod, std::path::PathBuf, std::path::PathBuf, String) {
    serving_with(name, None).await
}

/// `serving`, its curl answered by `curl` (the account server, for `loginCode`'s register).
async fn serving_with(name: &str, curl: Option<Arc<Curl>>) -> (zerod::server::Zerod, std::path::PathBuf, std::path::PathBuf, String) {
    let home = temp_dir(name);
    let mut zerod = zerod_in(&home);
    if let Some(curl) = curl {
        zerod.integrations = zerod::integrations::Integrations::open(&home, curl);
    }
    // The standalone's: no process on its socket is the app.
    zerod.peers = Arc::new(|_| false);
    zerod.inbox.configure(Duration::ZERO, 3600);
    let key = zerod::images::base64(&zerod::noise::Key::random().bytes());
    // No relay (as pairExtension leaves the tunnel): a link would reach nothing.
    zerod.integrations.adopt_tunnel(zerod::tunnel::Keys { key, token: "t".into(), mac: "m".into(), relay: String::new() }, vec![]).unwrap();
    let (socket, agents) = (home.join("zerod.sock"), home.join("agents.sock"));
    tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
    tokio::spawn(zerod::server::serve_agents(zerod.clone(), agents.clone()));
    up(&socket).await;
    up(&agents).await;
    let task = zerod.daemon.start(zerod::model::Provider::Claude, "agent", Default::default()).unwrap();
    let inside = task.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    (zerod, socket, agents, task)
}

#[tokio::test]
async fn zero_login_gives_a_pair_link_on_either_socket() {
    let (zerod, socket, agents, _) = serving("login").await;
    let refused = call(&socket, json!({"op": "login"})).await;
    assert_eq!(refused, Err("Zero isn't on a relay: start zerod with --relay to pair a browser elsewhere".into()));
    // A relay on this machine, so nothing is reached beyond it.
    zerod.integrations.set_relay("ws://127.0.0.1:9").unwrap();
    let first = call(&socket, json!({"op": "login"})).await.expect("a link on zerod.sock");
    a_pair_link(&first);
    let again = call(&agents, json!({"op": "login"})).await.expect("a link for a task's agent");
    a_pair_link(&again);
    assert_ne!(first["check"], again["check"], "each link its own code");
    // `loginCode` on a relay the console can't reach: refused, so `zero login` gives the link.
    zerod.integrations.set_relay("wss://relay.example.com").unwrap();
    let elsewhere = call(&socket, json!({"op": "loginCode"})).await;
    assert_eq!(elsewhere, Err("This machine's relay isn't Zero's own, so https://console.withzero.dev can't reach it".into()));
}

/// A browser through the relay pairing with `link`'s code, in the background: whether it is answered once paired.
fn pairing(relay: &Arc<Relay>, link: &Value) -> tokio::task::JoinHandle<bool> {
    let invite = zerod::tunnel::Invite::parse(link["link"].as_str().unwrap()).unwrap();
    let hello = json!({"name": "Firefox on Linux", "kind": "browser", "code": invite.code});
    let relay = relay.clone();
    tokio::spawn(async move {
        let Some(mut browser) = crate::tunnel::phone(&relay, &invite.mac, invite.key, &zerod::noise::Key::random(), hello).await else {
            return false;
        };
        browser.call(json!({"op": "list"})).await.is_ok()
    })
}

/// The pair ask open in the inbox, once it is.
async fn asked(zerod: &zerod::server::Zerod) -> zerod::ask::Ask {
    for _ in 0..500 {
        let open = zerod.inbox.open_asks().into_iter().find(|a| a.title == ASK && a.state == zerod::ask::AskState::Waiting);
        if let Some(ask) = open {
            return ask;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    panic!("no pair ask")
}

fn browsers(zerod: &zerod::server::Zerod) -> usize {
    zerod.integrations.devices.list().iter().filter(|d| d.kind == zerod::devices::Kind::Browser).count()
}

#[tokio::test]
async fn a_tasks_link_on_a_machine_in_an_account_pairs_only_after_the_users_allow() {
    let relay = Arc::new(crate::tunnel::relay().await);
    let (zerod, socket, agents, task) = serving("login-allow").await;
    zerod::tunnel::start_remote(&zerod, &relay.url).unwrap();
    while zerod::tunnel::op(&zerod, "tunnel", json!({})).await.unwrap()["status"] != "connected" {
        tokio::time::sleep(Duration::from_millis(20)).await
    }

    // A fresh machine (no account, no sign-ins): nothing on it to take, so a task's link pairs with no ask.
    let fresh = call(&agents, json!({"op": "login"})).await.unwrap();
    assert_eq!(fresh["allow"], json!(null), "{fresh}");
    assert!(pairing(&relay, &fresh).await.unwrap(), "a task's link on a fresh machine");
    assert!(zerod.inbox.open_asks().iter().all(|a| a.title != ASK));
    assert_eq!(browsers(&zerod), 1);

    // In an account (its Secret Key's pair kept): a task's link waits for the user's Allow, which names the browser
    // and the task.
    std::fs::write(zerod.daemon.home().join("account.json"), r#"{"admit":"a","endorsement":"e","email":"u@example.com"}"#).unwrap();
    let theirs = call(&agents, json!({"op": "login"})).await.unwrap();
    assert_eq!(theirs["allow"], json!(true), "{theirs}");
    let paired = pairing(&relay, &theirs);
    let ask = asked(&zerod).await;
    assert!(ask.body.contains("Firefox on Linux") && ask.body.contains(&task), "{}", ask.body);
    assert_eq!(ask.options, ["Allow", "Refuse"]);
    assert_eq!(browsers(&zerod), 1, "saved before the Allow");
    // Answered a while after: the browser's first call, sent as it paired, is answered once it is allowed.
    tokio::time::sleep(Duration::from_millis(500)).await;
    zerod.inbox.choose(&ask.id, 0);
    assert!(paired.await.unwrap(), "paired after the Allow");
    assert_eq!(browsers(&zerod), 2);

    // A refused Allow pairs nothing.
    let refused = call(&agents, json!({"op": "login"})).await.unwrap();
    let paired = pairing(&relay, &refused);
    zerod.inbox.choose(&asked(&zerod).await.id, 1);
    assert!(!paired.await.unwrap(), "paired after a Refuse");
    assert_eq!(browsers(&zerod), 2);

    // The user's own terminal (a peer inside no task) never asks.
    zerod.daemon.set_inside(Arc::new(|_, _| false));
    let own = call(&socket, json!({"op": "login"})).await.unwrap();
    assert_eq!(own["allow"], json!(null), "{own}");
    assert!(pairing(&relay, &own).await.unwrap(), "the user's own link");
    assert!(zerod.inbox.open_asks().iter().all(|a| a.title != ASK || a.state.is_final()));
    assert_eq!(browsers(&zerod), 3);
}

/// A sign-in alone is something to take: a task's link waits for the user's Allow on a machine in no account too.
#[tokio::test]
async fn a_tasks_link_on_a_machine_with_a_sign_in_waits_for_the_users_allow() {
    let (zerod, _, agents, _) = serving("login-signin").await;
    zerod.integrations.set_relay("ws://127.0.0.1:9").unwrap();
    assert_eq!(call(&agents, json!({"op": "login"})).await.unwrap()["allow"], json!(null));
    let key = json!({"cli": "claude", "kind": "apiKey", "label": "Console key"});
    zerod.daemon.signins.save(serde_json::from_value(key).unwrap()).unwrap();
    assert_eq!(call(&agents, json!({"op": "login"})).await.unwrap()["allow"], json!(true));
}

/// The account server as curl prints its answers (body, then the status on a line), each in turn; what curl was given.
#[derive(Default)]
struct Curl {
    answers: std::sync::Mutex<Vec<String>>,
    asked: std::sync::Mutex<Vec<String>>,
}

impl zerod::integrations::Fetcher for Curl {
    fn run(&self, _: Vec<String>, stdin: Option<String>) -> zerod::inbox::Fut<'_, Result<String, String>> {
        self.asked.lock().unwrap().push(stdin.unwrap_or_default());
        let answer = self.answers.lock().unwrap().remove(0);
        Box::pin(async move { Ok(answer) })
    }
}

/// The JSON body a curl config posts.
fn posted(config: &str) -> Value {
    let data = config.lines().find_map(|l| l.strip_prefix("data = \"")).unwrap().trim_end_matches('"');
    serde_json::from_str(&data.replace("\\\"", "\"").replace("\\\\", "\\")).unwrap()
}

const CODE_ALPHABET: &str = "23456789ABCDEFGHJKLMNPQRSTVWXYZ";

/// The register's signature, as the account server checks it (apps/account/test/vector.test.ts pins the same): the
/// key from seed 01..20, SHA-256 of the code "ABCD2345", then the machine's row.
#[test]
fn a_link_register_is_signed_as_the_account_server_checks_it() {
    let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 1);
    let key = ed25519_dalek::SigningKey::from_bytes(&seed);
    let row = zerod::tunnel::LinkRow {
        relay: "wss://relay.withzero.dev",
        mac: "0123456789abcdef0123456789abcdef",
        noise: "//79/Pv6+fj39vX08/Lx8O/u7ezr6uno5+bl5OPi4eA=",
        name: "Studio",
        kind: "mac",
    };
    let body = zerod::tunnel::link_signed(&key, "https://console.withzero.dev", "ABCD2345", &row, 1_765_900_000_000);
    assert_eq!(
        body,
        json!({"code": "a00d76646eba91b057841554d5c8334f498dc592ed744bce404f21fe271cd36e", "relay": "wss://relay.withzero.dev",
               "mac": "0123456789abcdef0123456789abcdef", "noise": "//79/Pv6+fj39vX08/Lx8O/u7ezr6uno5+bl5OPi4eA=",
               "signing": "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=", "name": "Studio", "kind": "mac", "at": 1_765_900_000_000i64,
               "signature": "0wRTIX3wCvx4XRAfOdwCr8cfHQGYjjS5Q/waJXMGUjnzY7mzsTRtvGUn9Z2nTw0ZfhG81xV7ZB+vG/S5yW2uDw=="})
    );
}

/// `zero login`'s code, as `gh auth login` gives one: the machine registers its hash with the account server, the
/// page redeems the code for the machine's row and pairs with the code itself; `loginWait` says when a browser paired
/// and, once its page left (it reloads when Add is done) and what came settled, what the machine has.
#[tokio::test]
async fn a_login_code_is_registered_and_a_browser_pairs_with_it() {
    let relay = Arc::new(crate::tunnel::relay().await);
    let curl = Arc::new(Curl::default());
    let ok = "{\"status\":true}\n200".to_string();
    *curl.answers.lock().unwrap() = vec![ok, "{\"message\":\"Too many tries. Wait a minute.\"}\n429".into()];
    let (zerod, socket, agents, task) = serving_with("login-code", Some(curl.clone())).await;
    zerod::tunnel::start_remote(&zerod, &relay.url).unwrap();
    while zerod::tunnel::op(&zerod, "tunnel", json!({})).await.unwrap()["status"] != "connected" {
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    let keys = zerod.integrations.tunnel.keys().unwrap();

    let given = call(&agents, json!({"op": "loginCode"})).await.expect("a code for a task's agent");
    let code = given["code"].as_str().unwrap().to_string();
    assert!(code.len() == 8 && code.chars().all(|c| CODE_ALPHABET.contains(c)), "{given}");
    assert_eq!(given["url"], "https://console.withzero.dev/link");
    assert_eq!(given["allow"], json!(null), "a fresh machine: nothing to take");
    // The register: the code's hash with the machine's row, signed by its key; never the code.
    let config = curl.asked.lock().unwrap()[0].clone();
    assert!(config.contains("url = \"https://console.withzero.dev/api/auth/zero/link/register\"\n"), "{config}");
    assert!(!config.contains(&code));
    let body = posted(&config);
    let hash: String = zerod::integrations::sha256(code.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!((body["code"].as_str(), body["mac"].as_str(), body["relay"].as_str()), (Some(&*hash), Some(&*keys.mac), Some(&*relay.url)));
    let key = zerod::account::signing(&zerod).unwrap();
    let row = zerod::tunnel::LinkRow {
        relay: body["relay"].as_str().unwrap(),
        mac: body["mac"].as_str().unwrap(),
        noise: body["noise"].as_str().unwrap(),
        name: body["name"].as_str().unwrap(),
        kind: body["kind"].as_str().unwrap(),
    };
    assert_eq!(body, zerod::tunnel::link_signed(&key, zerod::lease::ORIGIN, &code, &row, body["at"].as_i64().unwrap()));

    // The account server refusing (its limit): no code, and why.
    let busy = call(&socket, json!({"op": "loginCode"})).await;
    assert!(busy.as_ref().is_err_and(|e| e.contains("Too many tries")), "{busy:?}");

    // The page pairs with the code; the wait says so once the page has left and what came settled: a Mac linked and
    // a sign-in, while its page was open.
    let waited = {
        let socket = socket.clone();
        let code = code.clone();
        tokio::spawn(async move { call(&socket, json!({"op": "loginWait", "args": {"code": code}})).await })
    };
    let hello = json!({"name": "Firefox on Linux", "kind": "browser", "code": code});
    let key_of: [u8; 32] = zerod::images::unbase64(body["noise"].as_str().unwrap()).unwrap().try_into().unwrap();
    let mut browser =
        crate::tunnel::phone(&relay, &keys.mac, key_of, &zerod::noise::Key::random(), hello).await.expect("paired by the code");
    browser.call(json!({"op": "list"})).await.expect("a browser of this machine's");
    let studio = json!({"key": "c3R1ZGlv", "name": "Studio", "kind": "mac", "level": "work"});
    zerod.integrations.save_device(serde_json::from_value(studio).unwrap()).unwrap();
    let signin = json!({"cli": "claude", "kind": "apiKey", "label": "Console key"});
    zerod.daemon.signins.save(serde_json::from_value(signin).unwrap()).unwrap();
    assert!(!waited.is_finished(), "the page is still open");
    drop(browser);
    let said = waited.await.unwrap().expect("the wait's answer");
    assert_eq!(said["paired"], "Firefox on Linux", "{said}");
    assert_eq!(said["linked"], json!(["Studio"]), "{said}");
    assert_eq!(said["signins"], json!(["Claude Code: Console key"]), "{said}");
    assert_eq!(said["account"], json!(null), "{said}");
    // Spent: neither the code nor its wait again.
    assert!(call(&socket, json!({"op": "loginWait", "args": {"code": code}})).await.is_err());

    *curl.answers.lock().unwrap() = vec!["{\"status\":true}\n200".into(); 3];

    // In an account, a task's code waits for the user's Allow (4.3); refused, the wait says so.
    std::fs::write(zerod.daemon.home().join("account.json"), r#"{"admit":"a","endorsement":"e","email":"u@example.com"}"#).unwrap();
    let theirs = call(&agents, json!({"op": "loginCode"})).await.unwrap();
    assert_eq!(theirs["allow"], json!(true), "{theirs}");
    let code = theirs["code"].as_str().unwrap().to_string();
    let waited = {
        let socket = socket.clone();
        let code = code.clone();
        tokio::spawn(async move { call(&socket, json!({"op": "loginWait", "args": {"code": code}})).await })
    };
    let hello = json!({"name": "Firefox on Linux", "kind": "browser", "code": code});
    let paired = tokio::spawn({
        let (relay, mac) = (relay.clone(), keys.mac.clone());
        async move {
            let Some(mut browser) = crate::tunnel::phone(&relay, &mac, key_of, &zerod::noise::Key::random(), hello).await else {
                return false;
            };
            browser.call(json!({"op": "list"})).await.is_ok()
        }
    });
    let ask = asked(&zerod).await;
    assert!(ask.body.contains(&task), "{}", ask.body);
    zerod.inbox.choose(&ask.id, 1);
    assert!(!paired.await.unwrap(), "paired after a Refuse");
    let refused = waited.await.unwrap();
    assert!(refused.as_ref().is_err_and(|e| e.contains("refused")), "{refused:?}");

    // A handshake that takes the code but pairs nothing (its hello another kind): the wait is told at once.
    let theirs = call(&agents, json!({"op": "loginCode"})).await.unwrap();
    let code = theirs["code"].as_str().unwrap().to_string();
    let waited = {
        let socket = socket.clone();
        let code = code.clone();
        tokio::spawn(async move { call(&socket, json!({"op": "loginWait", "args": {"code": code}})).await })
    };
    let hello = json!({"name": "A phone", "kind": "phone", "code": code});
    let _ = crate::tunnel::phone(&relay, &keys.mac, key_of, &zerod::noise::Key::random(), hello).await;
    let refused = tokio::time::timeout(Duration::from_secs(5), waited).await.expect("told at once").unwrap();
    assert!(refused.as_ref().is_err_and(|e| e.contains("refused")), "{refused:?}");

    // The user's own code: no ask.
    zerod.daemon.set_inside(Arc::new(|_, _| false));
    let own = call(&socket, json!({"op": "loginCode"})).await.unwrap();
    assert_eq!(own["allow"], json!(null), "{own}");

    // The page's Cancel removes the browser it paired: the wait says so, never "paired".
    let code = own["code"].as_str().unwrap().to_string();
    let waited = {
        let socket = socket.clone();
        let code = code.clone();
        tokio::spawn(async move { call(&socket, json!({"op": "loginWait", "args": {"code": code}})).await })
    };
    let hello = json!({"name": "Safari on Mac", "kind": "browser", "code": code});
    let mut browser = crate::tunnel::phone(&relay, &keys.mac, key_of, &zerod::noise::Key::random(), hello).await.expect("paired");
    browser.call(json!({"op": "list"})).await.unwrap();
    let safari = zerod.integrations.devices.list().into_iter().find(|d| d.name == "Safari on Mac").unwrap();
    zerod.integrations.remove_device(&safari.key).unwrap();
    drop(browser);
    let said = waited.await.unwrap();
    assert!(said.as_ref().is_err_and(|e| e.contains("isn't paired")), "{said:?}");
}

/// A browser at Work on each of `machines`, by each one's `zero login` link: its links to each, through the relay.
#[cfg(feature = "standalone")]
async fn on_each(relay: &Arc<Relay>, machines: &[&zerod::server::Zerod]) -> Vec<crate::tunnel::Phone> {
    let browser = zerod::noise::Key::random();
    let mut links = vec![];
    for zerod in machines {
        crate::standalone::isolated::on_relay(zerod, relay).await;
        let given = zerod::tunnel::login(zerod, None).unwrap();
        let invite = zerod::tunnel::Invite::parse(given["link"].as_str().unwrap()).unwrap();
        let hello = json!({"name": "Firefox on Linux", "kind": "browser", "code": invite.code});
        let mut link = crate::tunnel::phone(relay, &invite.mac, invite.key, &browser, hello).await.expect("paired by its login link");
        link.call(json!({"op": "list"})).await.expect("a browser of this machine's");
        links.push(link);
    }
    links
}

/// The Mac link waiting on the user that `link`'s machine lists, once it does.
#[cfg(feature = "standalone")]
async fn waiting(link: &mut crate::tunnel::Phone) -> Value {
    for _ in 0..400 {
        let tunnel = link.call(json!({"op": "tunnel"})).await.unwrap();
        if let Some(pairing) = tunnel["pairings"].as_array().and_then(|p| p.first()) {
            return pairing.clone();
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    panic!("no pairing waiting")
}

#[cfg(feature = "standalone")]
fn macs(zerod: &zerod::server::Zerod) -> usize {
    zerod.integrations.devices.list().iter().filter(|d| d.kind == zerod::devices::Kind::Mac).count()
}

/// The console's Add (add-machine PLAN.md 3.1 step 4.2), with neither machine's own page: one browser at Work on two
/// standalones makes a Mac code on A, enters it on B, reads the same check code on both, and says Pair on both. Each
/// keeps the other at Work.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn one_browser_on_two_standalones_links_them_with_neither_page() {
    let relay = Arc::new(crate::tunnel::relay().await);
    let commands = || Arc::new(zerod::integrations::Commands::default());
    let (_, a) = crate::standalone::served_with("login-link-a", commands()).await;
    let (_, b) = crate::standalone::served_with("login-link-b", commands()).await;
    let [mut on_a, mut on_b] = <[_; 2]>::try_from(on_each(&relay, &[&a, &b]).await).ok().unwrap();

    let made = on_a.call(json!({"op": "pairCode", "args": {"kind": "mac"}})).await.expect("a Mac code on A");
    let entered = on_b.call(json!({"op": "pairWith", "args": {"link": made["link"]}})).await.expect("entered on B");
    let pending = waiting(&mut on_a).await;
    assert_eq!(pending["check"], entered["check"], "one check code: {pending} {entered}");
    assert_eq!((macs(&a), macs(&b)), (0, 0), "nothing linked before both say Pair");
    let yes_on_a =
        tokio::spawn(async move { on_a.call(json!({"op": "pairConfirm", "args": {"pairing": pending["id"], "ok": true}})).await });
    on_b.call(json!({"op": "pairConfirm", "args": {"pairing": entered["pairing"], "ok": true}})).await.expect("Pair on B");
    yes_on_a.await.unwrap().expect("Pair on A");
    let level =
        |z: &zerod::server::Zerod| z.integrations.devices.list().into_iter().find(|d| d.kind == zerod::devices::Kind::Mac).map(|d| d.level);
    assert_eq!((level(&a), level(&b)), (Some(zerod::devices::Level::Work), Some(zerod::devices::Level::Work)));
}

/// Check codes that don't agree, with Pair on one side: nothing links. A third standalone C sits between A and B
/// (C entered A's link, B entered C's), so the browser reads one code on A and another on B, and says Pair on A
/// only, as a console that compared them wouldn't. zerod never compares the codes itself: the console does.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn different_check_codes_with_pair_on_one_side_link_nothing() {
    let relay = Arc::new(crate::tunnel::relay().await);
    let commands = || Arc::new(zerod::integrations::Commands::default());
    let (_, a) = crate::standalone::served_with("login-unlinked-a", commands()).await;
    let (_, b) = crate::standalone::served_with("login-unlinked-b", commands()).await;
    let (_, c) = crate::standalone::served_with("login-unlinked-c", commands()).await;
    let [mut on_a, mut on_b, mut on_c] = <[_; 3]>::try_from(on_each(&relay, &[&a, &b, &c]).await).ok().unwrap();

    let from_a = on_a.call(json!({"op": "pairCode", "args": {"kind": "mac"}})).await.unwrap();
    on_c.call(json!({"op": "pairWith", "args": {"link": from_a["link"]}})).await.expect("C entered A's link");
    let from_c = on_c.call(json!({"op": "pairCode", "args": {"kind": "mac"}})).await.unwrap();
    let on_b_seen = on_b.call(json!({"op": "pairWith", "args": {"link": from_c["link"]}})).await.expect("B entered C's link");
    let on_a_seen = waiting(&mut on_a).await;
    assert_ne!(on_a_seen["check"], on_b_seen["check"], "the codes the browser reads on A and on B");
    let yes_on_a = tokio::spawn(async move {
        let _ = on_a.call(json!({"op": "pairConfirm", "args": {"pairing": on_a_seen["id"], "ok": true}})).await;
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!((macs(&a), macs(&b), macs(&c)), (0, 0, 0), "linked with a Pair on one side only");
    yes_on_a.abort();
}
