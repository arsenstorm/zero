//! A browser through the relay (build-dev/web/remote.md): the standalone's tunnel on a relay of its own, a browser paired
//! with a code made for one, Noise_XX from the browser's side, and what stays refused on that path. Run in both builds
//! (`make standalone-test` runs these too): in the standalone the tunnel starts only through `start_remote`.

use std::time::Duration;

use crate::common::temp_dir;
use crate::tunnel::{Phone, call, device, phone, relay, relay_conn, until, zerod_at};
use serde_json::{Value, json};
use zerod::images::base64;
use zerod::noise::{Handshake, Key};
use zerod::tunnel::Invite;

/// A zerod with its tunnel on `relay`, as `zerod serve --relay` starts it: its keys made here, its relay id its own.
async fn remote(name: &str, relay: &crate::tunnel::Relay) -> (std::path::PathBuf, zerod::server::Zerod, String, [u8; 32]) {
    let (socket, zerod) = zerod_at(&temp_dir(name)).await;
    zerod::tunnel::start_remote(&zerod, &relay.url).expect("a relay on this machine");
    let status = until(&socket, |s| s["status"] == "connected").await;
    let mac = status["mac"].as_str().unwrap().to_string();
    let key: [u8; 32] = zerod::images::unbase64(status["key"].as_str().unwrap()).unwrap().try_into().unwrap();
    (socket, zerod, mac, key)
}

pub(crate) async fn browser_code(socket: &std::path::Path) -> Invite {
    let offered = call(socket, json!({"op": "pairCode", "args": {"level": "work", "kind": "browser"}})).await.unwrap();
    Invite::parse(offered["link"].as_str().unwrap()).expect("a pair link")
}

pub(crate) fn hello(code: Option<&str>) -> Value {
    let mut hello = json!({"name": "Browser", "kind": "browser"});
    if let Some(code) = code {
        hello["code"] = json!(code);
    }
    hello
}

#[test]
fn the_standalone_reaches_only_a_relay_on_this_machine_or_its_own() {
    for relay in ["ws://127.0.0.1:8787", "ws://localhost:9000/", "ws://[::1]:8787", "wss://relay.withzero.dev"] {
        assert_eq!(zerod::tunnel::allowed_relay(relay), Ok(()), "{relay}");
    }
    for relay in [
        "wss://beta-relay.withzero.dev",
        "wss://zero-relay.example.workers.dev",
        "ws://relay.withzero.dev",
        "wss://relay.withzero.dev.example.com",
        "wss://relay.withzero.dev:8443",
        "ws://127.0.0.1@beta-relay.withzero.dev",
        "ws://192.168.1.2:8787",
        "ws://127.0.0.1:8787/elsewhere",
        "",
    ] {
        assert!(zerod::tunnel::allowed_relay(relay).is_err(), "{relay}");
    }
}

/// The standalone prints the hosted console's link beside its pair link: the same query as the page's fragment, for an
/// invite on the hosted relay only (the console's CSP reaches that relay alone).
#[test]
fn the_console_link_carries_the_pair_link_for_the_hosted_relay_only() {
    let invite = Invite { relay: "wss://relay.withzero.dev".into(), mac: "ab12".into(), key: [7; 32], code: "123456".into() };
    let link = invite.link();
    let query = link.strip_prefix("zero://pair?").unwrap();
    assert_eq!(zerod::tunnel::console_link(&link), Some(format!("https://console.withzero.dev/#{query}")));
    for relay in ["ws://127.0.0.1:8787", "wss://beta-relay.withzero.dev"] {
        let elsewhere = Invite { relay: relay.into(), ..invite.clone() };
        assert_eq!(zerod::tunnel::console_link(&elsewhere.link()), None, "{relay}");
    }
    assert_eq!(zerod::tunnel::console_link("https://console.withzero.dev/#relay=x"), None);
}

#[tokio::test]
async fn a_browser_pairs_through_the_relay_with_a_code_made_for_a_browser() {
    let relay = relay().await;
    let (socket, _zerod, mac, theirs) = remote("remote-pair", &relay).await;
    let invite = browser_code(&socket).await;
    assert_eq!((invite.mac.as_str(), invite.key), (mac.as_str(), theirs));
    let key = Key::random();
    let mut browser = phone(&relay, &mac, theirs, &key, hello(Some(&invite.code))).await.unwrap();
    browser.call(json!({"op": "list"})).await.expect("a paired browser lists tasks");
    // hello's relay and bridge are the standalone's alone: Zero itself answers as it did.
    let said = browser.call(json!({"op": "hello"})).await.unwrap();
    let flags = (said.get("relay").is_some(), said.get("bridge").is_some());
    assert_eq!(flags, (zerod::own::isolated(), zerod::own::isolated()), "{said}");
    let devices = call(&socket, json!({"op": "devices"})).await.unwrap();
    let saved = device(&devices, &key).expect("saved as one of zerod's devices");
    assert_eq!((saved["kind"].as_str(), saved["level"].as_str()), (Some("browser"), Some("work")));
    drop(browser);
    let mut again = phone(&relay, &mac, theirs, &key, hello(None)).await.unwrap();
    again.call(json!({"op": "list"})).await.expect("paired once, it comes back without a code");
    // Its used code offered again (a page that kept it, web: remote-link.ts): served by its key all the same.
    drop(again);
    let mut used = phone(&relay, &mac, theirs, &key, hello(Some(&invite.code))).await.unwrap();
    used.call(json!({"op": "list"})).await.expect("a paired key with its used code is served");
}

/// What a device is comes from the code it pairs with, never from what it says.
#[tokio::test]
async fn saying_browser_with_a_code_not_made_for_one_pairs_nothing() {
    let relay = relay().await;
    let (socket, _zerod, mac, theirs) = remote("remote-kind", &relay).await;
    let phone_code = Invite::parse(
        call(&socket, json!({"op": "pairCode", "args": {"level": "work", "kind": "phone"}})).await.unwrap()["link"].as_str().unwrap(),
    )
    .unwrap();
    let mut claimed = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&phone_code.code))).await.unwrap();
    assert_eq!(claimed.call(json!({"op": "list"})).await, Err("closed".into()));
    let browser = browser_code(&socket).await;
    let as_mac = json!({"name": "Mac", "code": browser.code, "mac": "m-elsewhere", "relay": relay.url});
    let mut posing = phone(&relay, &mac, theirs, &Key::random(), as_mac).await.unwrap();
    assert_eq!(posing.call(json!({"op": "list"})).await, Err("closed".into()), "a browser's code pairs no Mac");
    assert_eq!(call(&socket, json!({"op": "devices"})).await.unwrap(), json!([]));
}

#[tokio::test]
async fn an_unpaired_browser_and_a_paired_ones_other_key_are_not_served() {
    let relay = relay().await;
    let (socket, _zerod, mac, theirs) = remote("remote-stranger", &relay).await;
    let mut stranger = phone(&relay, &mac, theirs, &Key::random(), hello(None)).await.unwrap();
    assert_eq!(stranger.call(json!({"op": "list"})).await, Err("closed".into()), "no code, not paired: closed");
    let invite = browser_code(&socket).await;
    let mut paired = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&invite.code))).await.unwrap();
    paired.call(json!({"op": "list"})).await.unwrap();
    // The same browser's name and hello, another static key: it is someone else.
    let mut other = phone(&relay, &mac, theirs, &Key::random(), hello(None)).await.unwrap();
    assert_eq!(other.call(json!({"op": "list"})).await, Err("closed".into()));
}

/// A pairing's frames, recorded on the way and sent again on a new connection: zerod's new ephemeral key makes the
/// old third message fail, so nothing is served, saved, or spent.
#[tokio::test]
async fn a_replayed_handshake_is_closed_and_spends_nothing() {
    let relay = relay().await;
    let (socket, _zerod, mac, theirs) = remote("remote-replay", &relay).await;
    let invite = browser_code(&socket).await;
    let (send, mut frames) = relay_conn(&relay, &mac).await.unwrap();
    let mut handshake = Handshake::new(true, Key::random());
    let first = handshake.write(&[]).unwrap();
    send.send(first.clone()).unwrap();
    handshake.read(&tokio::time::timeout(Duration::from_secs(5), frames.recv()).await.unwrap().unwrap()).unwrap();
    let third = handshake.write(hello(Some(&invite.code)).to_string().as_bytes()).unwrap();
    send.send(third.clone()).unwrap();
    let mut original = Phone::new(send, frames, handshake.split().unwrap());
    original.call(json!({"op": "list"})).await.expect("the original pairs");

    let spare = browser_code(&socket).await;
    let (send, mut frames) = relay_conn(&relay, &mac).await.unwrap();
    send.send(first).unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(5), frames.recv()).await.unwrap().is_some(), "a second message, freshly made");
    send.send(third).unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(frame) = frames.recv().await {
            assert!(frame.is_empty() || frame.len() < 2, "nothing sealed comes back to a replay: {} bytes", frame.len());
        }
    })
    .await;
    assert!(closed.is_ok(), "the replay is closed");
    assert_eq!(call(&socket, json!({"op": "devices"})).await.unwrap().as_array().unwrap().len(), 1);
    let mut fresh = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&spare.code))).await.unwrap();
    fresh.call(json!({"op": "list"})).await.expect("the code on offer is still good");
}

/// Noise's messages are 65535 bytes at most: a longer frame, before the handshake or after, closes the link.
#[tokio::test]
async fn a_frame_over_noises_limit_closes_the_link() {
    let relay = relay().await;
    let (socket, _zerod, mac, theirs) = remote("remote-frame", &relay).await;
    let (send, mut frames) = relay_conn(&relay, &mac).await.unwrap();
    send.send(vec![7; 70_000]).unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(12), frames.recv()).await.unwrap().is_none(), "closed, unanswered");

    let invite = browser_code(&socket).await;
    let (send, mut frames) = relay_conn(&relay, &mac).await.unwrap();
    let mut handshake = Handshake::new(true, Key::random());
    send.send(handshake.write(&[]).unwrap()).unwrap();
    handshake.read(&tokio::time::timeout(Duration::from_secs(5), frames.recv()).await.unwrap().unwrap()).unwrap();
    assert_eq!(handshake.remote(), Some(theirs));
    send.send(handshake.write(hello(Some(&invite.code)).to_string().as_bytes()).unwrap()).unwrap();
    let mut transport = handshake.split().unwrap();
    let list = json!({"id": 1, "op": "list"}).to_string();
    let mut whole = vec![1u8];
    whole.extend(list.as_bytes());
    whole.extend(vec![b' '; 70_000]);
    send.send(transport.send.seal(&whole).unwrap()).unwrap();
    let mut browser = Phone::new(send, frames, transport);
    assert_eq!(browser.call(json!({"op": "list"})).await, Err("closed".into()), "one sealed frame over 65535 bytes");
    // In pieces, the same line is fine.
    let mut paired = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&browser_code(&socket).await.code))).await.unwrap();
    assert!(paired.call(json!({"op": "list", "pad": " ".repeat(70_000)})).await.is_ok());
}

/// Over the relay a browser is served exactly as it is on the loopback bridge (the user, 2026-12-04: the hosted
/// console is no different from the page on the machine): what is typed too, sealed in Noise end to end.
#[tokio::test]
async fn a_browser_over_the_relay_is_served_as_the_page_on_the_machine_is() {
    let relay = relay().await;
    let (socket, zerod, mac, theirs) = remote("remote-refused", &relay).await;
    let invite = browser_code(&socket).await;
    let mut browser = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&invite.code))).await.unwrap();
    assert!(browser.call(json!({"op": "list"})).await.is_ok());
    assert!(browser.call(json!({"op": "workspaces"})).await.is_ok());
    // A task's files too (devices::FILES): read in isolated builds only, refused to every device in Zero itself.
    // Not restart: made, it would restart the test (standalone::a_device_restarts_the_standalone_only_as_it_was_started).
    let ops = [
        "configure",
        "saveWorkspace",
        "devices",
        "saveDevice",
        "asDevice",
        "agentAsk",
        "create",
        "gitKey",
        "accountActivity",
        "readUsage",
        "gitTokenStatus",
        "removeDevice",
    ];
    for op in ops.into_iter().chain(zerod::devices::FILES) {
        let answer = browser.call(json!({"op": op})).await;
        let own = (zerod::devices::OWN_OPS.contains(&op) || zerod::devices::FILES.contains(&op)) && zerod::own::isolated();
        let refused = answer.as_ref().is_err_and(|e| e.contains("isn't open to this device"));
        assert_eq!(refused, !own, "{op}: {answer:?}");
    }
    // The app's own ops stay the app's, for a browser on any path.
    for op in ["adoptTunnel", "setRelay"] {
        let answer = browser.call(json!({"op": op})).await;
        assert!(answer.as_ref().is_err_and(|e| e.contains("isn't open to this device")), "{op}: {answer:?}");
    }
    // Linking a Mac, Claude's /login and its code: a browser's through the relay too in an isolated build (not made
    // here: a /login would start the user's own Claude). Zero itself gives a browser none of them.
    use zerod::devices::{Kind, Level, grants_on};
    for op in ["pairCode", "pairWith", "pairConfirm", "claudeSignIn", "saveSignIn", "connectSlack"] {
        assert_eq!(grants_on(Kind::Browser, Level::Work, op), zerod::own::isolated(), "{op}");
        assert!(!grants_on(Kind::Browser, Level::Watch, op), "{op} at Watch");
        assert!(!grants_on(Kind::Phone, Level::Work, op), "{op} for a phone");
    }
    let made = browser.call(json!({"op": "pairCode", "args": {"kind": "browser"}})).await;
    let said = if zerod::own::isolated() { "a code for a Mac only" } else { "isn't open to this device" };
    assert!(made.as_ref().is_err_and(|e| e.contains(said)), "answered by the op itself, not by where the page is: {made:?}");
    let login = zerod
        .daemon
        .signins
        .save(zerod::signins::SignIn {
            id: String::new(),
            cli: zerod::model::Provider::Claude,
            kind: zerod::signins::Kind::ClaudeHome,
            label: "Pending".into(),
            plan: None,
            variable: None,
            pending: true,
            at_limit: None,
        })
        .unwrap();
    let code = browser.call(json!({"op": "signInCode", "signin": {"id": login.id, "code": "good-code"}})).await;
    if zerod::own::isolated() {
        assert!(!code.as_ref().is_err_and(|e| e.contains("only in Zero's page") || e.contains("isn't open")), "{code:?}");
    } else {
        assert!(code.as_ref().is_err_and(|e| e.contains("isn't open to this device")), "{code:?}");
    }
    // A key typed in the remote page: kept, as one typed in the page on the machine is, and never said back.
    let key = json!({"op": "saveSignIn", "signin": {"cli": "claude", "kind": "apiKey", "label": "Typed", "value": "sk-ant-remote-marker"}});
    let answer = browser.call(key).await;
    let signins = call(&socket, json!({"op": "signIns"})).await.unwrap();
    if zerod::own::isolated() {
        assert!(answer.as_ref().is_ok_and(|saved| !saved.to_string().contains("sk-ant-remote-marker")), "{answer:?}");
        assert!(signins.to_string().contains("Typed") && !signins.to_string().contains("sk-ant-remote-marker"), "{signins}");
    } else {
        assert!(answer.as_ref().is_err_and(|e| e.contains("isn't open to this device")), "{answer:?}");
        assert!(!signins.to_string().contains("Typed"), "nothing saved: {signins}");
    }
}

/// A browser's ops that the bridge answers itself (an image, a file's parts, its push token) are answered here too, not sent to an
/// app the standalone hasn't; the app's own (its sidebar, its models) are not a browser's.
#[tokio::test]
async fn a_browser_over_the_relay_gets_the_bridges_device_ops_only() {
    let relay = relay().await;
    let (socket, _zerod, mac, theirs) = remote("remote-ops", &relay).await;
    let invite = browser_code(&socket).await;
    let mut browser = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&invite.code))).await.unwrap();
    let upload = browser.call(json!({"op": "upload", "name": "a.png", "data": base64(b"\x89PNG\r\n\x1a\n")})).await;
    assert!(upload.is_ok(), "{upload:?}");
    for op in ["sidebar", "models", "looked"] {
        let answer = browser.call(json!({"op": op})).await;
        assert!(answer.as_ref().is_err_and(|e| !e.contains("Zero isn't open")), "{op} isn't the app's to answer here: {answer:?}");
    }
}

/// A paired browser is the user: over the relay too it sets a task's permissions (standalone::a_browser_sets_a_tasks_…
/// has the bridge, and an agent's `zero` refused).
#[tokio::test]
async fn a_browser_over_the_relay_sets_a_tasks_permissions() {
    let relay = relay().await;
    let (socket, zerod, mac, theirs) = remote("remote-permissions", &relay).await;
    let invite = browser_code(&socket).await;
    let mut browser = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&invite.code))).await.unwrap();
    let started = browser.call(json!({"op": "start", "provider": "claude", "prompt": "hello", "workspace": "zero"})).await.unwrap();
    let session = started["session"].as_str().expect("a session").to_string();
    let set = browser.call(json!({"op": "setPermissions", "session": session, "permissions": "unrestricted"})).await;
    assert!(set.is_ok(), "{set:?}");
    // Its first turn still runs here (nothing ends it): kept for the next turn, as the picker shows it.
    let taken = zerod.daemon.get(&session).is_some_and(|c| c.permissions == zerod::model::Permissions::Unrestricted)
        || zerod.daemon.next(&session).and_then(|n| n.permissions) == Some(zerod::model::Permissions::Unrestricted);
    assert!(taken, "the browser's pick is the task's");
}

#[cfg(feature = "standalone")]
#[tokio::test]
async fn the_standalone_pairs_browsers_only() {
    let relay = relay().await;
    let (socket, _zerod, mac, theirs) = remote("remote-only", &relay).await;
    let code = |kind: &'static str| {
        let socket = socket.clone();
        async move {
            let offered = call(&socket, json!({"op": "pairCode", "args": {"level": "work", "kind": kind}})).await.unwrap();
            Invite::parse(offered["link"].as_str().unwrap()).unwrap().code
        }
    };
    let mut as_phone = phone(&relay, &mac, theirs, &Key::random(), json!({"name": "Phone", "code": code("phone").await})).await.unwrap();
    assert_eq!(as_phone.call(json!({"op": "list"})).await, Err("closed".into()));
    let mut either = phone(&relay, &mac, theirs, &Key::random(), json!({"name": "Phone", "code": code("").await})).await.unwrap();
    assert_eq!(either.call(json!({"op": "list"})).await, Err("closed".into()));
    assert_eq!(call(&socket, json!({"op": "devices"})).await.unwrap(), json!([]));
}

/// The built the standalone, `serve --relay` on a home of its own: its pair link printed, a browser paired through the
/// relay that starts a task, reads the reply and answers its ask; started again without the flag, no relay socket;
/// with it again, the same id and key (kept in its home). Zero's own relay stops it at once.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn the_standalone_serve_opens_its_relay_only_with_the_flag() {
    use tokio::io::AsyncBufReadExt;
    const SLOW: Duration = Duration::from_secs(120);
    let (home, relay) = (temp_dir("remote-run"), relay().await);
    // Its stderr read only when it's refused: a pipe no one reads fills and stops it.
    let start = |relay: Option<&str>, stderr: std::process::Stdio| {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_zerod"));
        command.args(["serve", "--port", "0", "--fake-agent", "--home"]).arg(home.join("zerod"));
        command.arg("--socket").arg(home.join("zerod.sock"));
        if let Some(relay) = relay {
            command.args(["--relay", relay]);
        }
        command.stdout(std::process::Stdio::piped()).stderr(stderr).kill_on_drop(true).spawn().unwrap()
    };
    // What it prints, read to the end (a closed pipe would stop it): its pair link, or what it said without one.
    let link = |child: &mut tokio::process::Child| {
        let mut out = tokio::io::BufReader::new(child.stdout.take().unwrap()).lines();
        let (lines, mut said) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok(Some(line)) = out.next_line().await {
                let _ = lines.send(line);
            }
        });
        async move {
            let mut lines = vec![];
            // Waited on for what it prints, however long it takes to start: on a machine that gives tests little (a
            // build at low priority) the built zerod takes many seconds, and a fixed few failed the test every time.
            while let Ok(Some(line)) = tokio::time::timeout(SLOW, said.recv()).await {
                if let Some(link) = line.split_whitespace().find(|word| word.starts_with("zero://pair?")) {
                    return Ok(Invite::parse(link).unwrap());
                }
                let started = line.contains("Home:");
                lines.push(line);
                if started {
                    break;
                }
            }
            Err(lines)
        }
    };

    let mut child = start(Some(&relay.url), std::process::Stdio::null());
    let invite = link(&mut child).await.expect("a pair link printed");
    let key = Key::random();
    let mut browser = None;
    for _ in 0..2400 {
        browser = phone(&relay, &invite.mac, invite.key, &key, hello(Some(&invite.code))).await;
        if browser.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await
    }
    let mut browser = browser.expect("the standalone is on the relay");
    // Its answers are waited for, not timed: a link that says nothing for five seconds reads as closed (Phone::quiet),
    // and starting a task takes longer than that at low priority.
    browser.quiet = SLOW;
    assert!(browser.call(json!({"op": "subscribe", "lazy": true})).await.is_ok());
    assert!(browser.call(json!({"op": "inbox"})).await.is_ok());
    let started = browser.call(json!({"op": "start", "provider": "claude", "prompt": "hello", "workspace": "zero"})).await.unwrap();
    let session = started["session"].as_str().expect("a session").to_string();
    let until = async |browser: &mut Phone, check: &dyn Fn(&Value) -> bool| {
        while let Some(line) = browser.line().await {
            if check(&line) {
                return line;
            }
        }
        panic!("closed before it came")
    };
    until(&mut browser, &|m| m.to_string().contains("Fake reply to: hello")).await;
    let listed = browser.call(json!({"op": "list"})).await.unwrap();
    assert!(listed.to_string().contains(&session), "{listed}");
    assert!(browser.call(json!({"op": "send", "session": session, "text": "ask me"})).await.is_ok());
    let ask = until(&mut browser, &|m| m["event"] == "ask" && m["ask"]["state"] == "waiting").await;
    assert!(browser.call(json!({"op": "choose", "ask": ask["ask"]["id"], "option": 0})).await.is_ok());
    until(&mut browser, &|m| m.to_string().contains("You chose Yes.")).await;
    drop(browser);
    child.kill().await.unwrap();

    let mut child = start(None, std::process::Stdio::null());
    let said = link(&mut child).await.expect_err("no pair link without --relay");
    assert!(said.iter().any(|l| l.contains("http://zero.localhost:")), "{said:?}");
    // Once it serves its socket (the tunnel would have started by then), and a moment more.
    for _ in 0..4800 {
        if tokio::net::UnixStream::connect(home.join("zerod.sock")).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let (_send, mut frames) = relay_conn(&relay, &invite.mac).await.unwrap();
    let nothing = tokio::time::timeout(SLOW, frames.recv()).await;
    assert!(matches!(nothing, Ok(None)), "the relay has no standalone for that id: {nothing:?}");
    child.kill().await.unwrap();

    let mut child = start(Some(&relay.url), std::process::Stdio::null());
    let again = link(&mut child).await.expect("a pair link printed");
    assert_eq!((again.mac.as_str(), again.key), (invite.mac.as_str(), invite.key), "its keys, kept in its home");
    child.kill().await.unwrap();

    let refused = start(Some("wss://beta-relay.withzero.dev"), std::process::Stdio::piped()).wait_with_output().await.unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("zerod reaches only"), "{refused:?}");
}

/// However its relay is changed (setRelay, adoptTunnel: the app's, never a device's), the standalone dials only a relay
/// `allowed_relay` allows.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn the_standalone_dials_no_relay_but_its_own_whatever_sets_it() {
    let relay = relay().await;
    let (socket, _zerod, _, _) = remote("remote-dial", &relay).await;
    call(&socket, json!({"op": "setRelay", "args": {"relay": "wss://beta-relay.withzero.dev"}})).await.unwrap();
    let status = until(&socket, |s| s["status"] != "connected").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let status = call(&socket, json!({"op": "tunnel"})).await.unwrap_or(status);
    assert_eq!(status["status"], "off", "{status}");
}

/// Over the relay a browser reads a task's changes and hears its files change, as on the loopback bridge
/// (standalone::isolated::a_browser_reads_a_tasks_changes_folder_and_files).
#[cfg(feature = "standalone")]
#[tokio::test]
async fn a_browser_over_the_relay_reads_and_watches_a_tasks_files() {
    let relay = relay().await;
    let (socket, _zerod, mac, theirs) = remote("remote-files", &relay).await;
    let repo = crate::standalone::isolated::task_repo("remote-files-repo");
    let invite = browser_code(&socket).await;
    let mut browser = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&invite.code))).await.unwrap();
    let started = browser.call(json!({"op": "start", "provider": "claude", "prompt": "hello", "workspace": "zero", "cwd": repo})).await;
    let session = started.unwrap()["session"].as_str().expect("a session").to_string();
    std::fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
    let changes = browser.call(json!({"op": "taskChanges", "session": session})).await.unwrap();
    assert_eq!(changes["files"][0]["path"], "a.txt", "{changes}");
    let file = browser.call(json!({"op": "file", "session": session, "path": "a.txt"})).await.unwrap();
    assert_eq!(file["text"], "one\ntwo\n");
    assert!(browser.call(json!({"op": "watchFiles", "session": session, "every": 250})).await.is_ok());
    std::fs::write(repo.join("x.txt"), "new\n").unwrap();
    let heard = loop {
        let line = browser.line().await.expect("the files event, over the relay");
        if line["event"] == "files" {
            break line;
        }
    };
    assert!(heard["paths"].as_array().unwrap().contains(&json!("x.txt")), "{heard}");
    let refused = browser.call(json!({"op": "file", "session": session, "path": "../../etc/hosts"})).await;
    assert_eq!(refused, Err("Not a file a device may read".into()));
}

/// An MCP server's value typed in a page (an env var's, a header's) goes only the loopback bridge's way. Over the
/// relay, the tunnel refuses MCP servers' saves and deletes whole (tunnel::MAC_ONLY), with or without a value: nothing
/// typed is kept, and a value kept before stays.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn a_browser_over_the_relay_saves_and_deletes_an_mcp_server_as_on_the_machine() {
    let relay = relay().await;
    let (socket, zerod, mac, theirs) = remote("remote-mcp", &relay).await;
    let invite = browser_code(&socket).await;
    let mut browser = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&invite.code))).await.unwrap();
    let kept =
        zerod::mcp_servers::Value { name: "TOKEN".into(), value: Some("kept-on-the-mac".into()), from: zerod::mcp_servers::Source::File };
    let server = zerod.daemon.mcp_servers.save(zerod::mcp_servers::McpServer {
        id: String::new(),
        name: "Tools".into(),
        command: Some("tools".into()),
        args: vec![],
        url: None,
        env: vec![kept],
        headers: vec![],
        workspaces: vec![],
        enabled: true,
        lazy: false,
    });
    let id = server.unwrap().id;
    let file = zerod.daemon.home().join("mcp-servers.json");
    // As on the machine (the user, 2026-12-04): a server saved through the relay, a value typed in its sheet kept
    // where zerod keeps them and never said back; then renamed, then deleted.
    for (field, typed) in [("env", "remote-env-marker"), ("headers", "remote-header-marker")] {
        let mut server = json!({"id": id, "name": "Tools", "command": "tools"});
        server[field] = json!([{"name": "TOKEN", "value": typed, "from": "file"}]);
        let answer = browser.call(json!({"op": "saveMcpServer", "server": server})).await;
        assert!(
            answer.as_ref().is_ok_and(|saved| !saved.to_string().contains(typed)),
            "{field}: saved, the value not said back: {answer:?}"
        );
        assert!(std::fs::read_to_string(&file).unwrap().contains(typed), "{field}: the typed value is kept");
    }
    let edit = json!({"id": id, "name": "Tools renamed", "command": "tools", "env": [{"name": "TOKEN", "from": "file"}]});
    browser.call(json!({"op": "saveMcpServer", "server": edit})).await.expect("renamed through the relay");
    assert_eq!(zerod.daemon.mcp_servers.list()[0].name, "Tools renamed");
    let listed = browser.call(json!({"op": "mcpServers"})).await;
    assert!(!listed.as_ref().is_ok_and(|l| l.to_string().contains("remote-env-marker")), "a list never says a value: {listed:?}");
    browser.call(json!({"op": "deleteMcpServer", "server": id})).await.expect("deleted through the relay");
    assert!(zerod.daemon.mcp_servers.list().is_empty());
}

/// Over the relay a browser lists the standalone's browsers and phones, but adds none and removes none but itself, until
/// joining by approval lands (standalone::isolated::a_device_is_added_in_the_standalones_page_on_its_own_machine_only has the
/// page on this machine). Never another Mac: not listed. A device is given its name, kind, level and state, nothing
/// it told this Mac (a push token; a relay, but for a linked Mac's, which a page reaches it by while this one is away).
#[cfg(feature = "standalone")]
#[tokio::test]
async fn a_browser_over_the_relay_adds_lists_renames_and_removes_devices_as_the_machines_page() {
    let relay = relay().await;
    let (socket, zerod, mac, theirs) = remote("remote-pairing", &relay).await;
    let device = |key: &str, name: &str, kind| zerod::devices::Device {
        key: key.into(),
        name: name.into(),
        kind,
        level: zerod::devices::Level::Owner,
        added_at: 1,
        relay: Some("wss://relay.example".into()),
        mac: Some("m-other".into()),
        push: Some("push-token-marker".into()),
        addresses: vec!["10.0.0.9".into()],
        trusted: false,
        theirs: None,
        by_key: false,
        read_key: false,
        terminal: None,
        ssh: None,
        note: None,
    };
    zerod.integrations.save_device(device("mac-key", "Other Mac", zerod::devices::Kind::Mac)).unwrap();
    zerod.integrations.save_device(device("phone-key", "iPhone", zerod::devices::Kind::Phone)).unwrap();
    let invite = browser_code(&socket).await;
    let mut first = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&invite.code))).await.unwrap();
    // A browser through the relay adds a device as the page on the machine does: its code pairs another.
    let made = first.call(json!({"op": "pairBrowser"})).await.expect("a code, through the relay");
    let second_code = zerod::tunnel::Invite::parse(made["link"].as_str().unwrap()).unwrap().code;
    let mut second = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&second_code))).await.unwrap();
    second.call(json!({"op": "list"})).await.expect("paired by a code the first browser made through the relay");

    let listed = first.call(json!({"op": "devices"})).await.unwrap();
    let rows = listed.as_array().unwrap();
    assert_eq!(rows.len(), 4, "two browsers, the phone and the Mac, as the page on the machine lists them: {listed}");
    assert!(!listed.to_string().contains("push-token-marker"), "{listed}");
    // A Mac's row alone says its tunnel Mac id: the account's machines are matched to it (Settings › Machines).
    let mac_row = rows.iter().find(|r| r["kind"] == "mac").unwrap();
    assert_eq!(mac_row["mac"], "m-other", "{listed}");
    // And its relay: with its key, a page paired here reaches it when this machine is away.
    assert_eq!(mac_row["relay"], "wss://relay.example", "{listed}");
    for row in rows {
        let mut fields: Vec<&str> = row.as_object().unwrap().keys().map(String::as_str).collect();
        fields.sort();
        let allowed = ["addedAt", "key", "kind", "lastSeen", "level", "name", "state", "terminal", "via", "you"];
        assert!(fields.iter().all(|f| allowed.contains(f) || (["mac", "relay"].contains(f) && row["kind"] == "mac")), "{row}");
        assert_eq!(row["level"], if row["kind"] == "browser" { "work" } else { "owner" }, "{row}");
    }
    let you: Vec<&Value> = rows.iter().filter(|r| r["you"] == true).collect();
    assert_eq!(you.len(), 1, "{listed}");
    let other = rows.iter().find(|r| r["kind"] == "browser" && r["you"] != true).unwrap()["key"].as_str().unwrap().to_string();

    // And removes or renames another, as there: the other browser, the phone. One that isn't there is no device.
    assert!(first.call(json!({"op": "removeDevice", "key": "no-such-key"})).await.is_err());
    first.call(json!({"op": "renameDevice", "key": other, "name": "Renamed from afar"})).await.expect("another device renamed");
    assert!(zerod.integrations.devices.list().iter().any(|d| d.name == "Renamed from afar"));
    for key in ["phone-key", other.as_str()] {
        first.call(json!({"op": "removeDevice", "key": key})).await.unwrap_or_else(|e| panic!("{key}: {e}"));
    }
    assert_eq!(zerod.integrations.devices.list().len(), 2, "this browser and the Mac are left");
    assert!(second.call(json!({"op": "list"})).await.is_err(), "the removed browser's link is closed");
    let mine = rows.iter().find(|r| r["you"] == true).unwrap()["key"].as_str().unwrap().to_string();
    // Removing itself stays allowed: the connection closes, its answer may go with it.
    let answer = first.call(json!({"op": "removeDevice", "key": mine})).await;
    assert!(answer.is_ok() || answer == Err("closed".into()), "{answer:?}");
    assert!(!zerod.integrations.devices.list().iter().any(|d| d.key == mine), "removed");
    assert_eq!(first.call(json!({"op": "list"})).await, Err("closed".into()));
}

/// A browser left open says nothing for minutes (the console in a background tab, the user at the Mac giving an
/// Allow): its link through the relay stays, and a call after the quiet is answered on it (report-journey.md, D).
// Linked and answered in real time, the quiet minutes on paused time only: paused, tokio moves the clock on while the
// runtime waits on the relay's real socket, so the client's own timeouts would end a handshake that was only slow.
#[tokio::test]
async fn a_quiet_browser_over_the_relay_keeps_its_link() {
    let relay = relay().await;
    let (socket, _zerod, mac, theirs) = remote("remote-quiet", &relay).await;
    let invite = browser_code(&socket).await;
    let mut browser = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&invite.code))).await.unwrap();
    browser.call(json!({"op": "list"})).await.expect("served");
    // Events may come meanwhile (the board's): read as they come, so the call after still opens its answer.
    browser.quiet = Duration::from_secs(10 * 60);
    tokio::time::pause();
    let started = tokio::time::Instant::now();
    let quiet_until = started + Duration::from_secs(5 * 60);
    while let Ok(line) = tokio::time::timeout_at(quiet_until, browser.line()).await {
        assert!(line.is_some(), "the Mac closed a quiet browser's link after {:?}", started.elapsed());
    }
    tokio::time::resume();
    browser.quiet = Duration::from_secs(5);
    browser.call(json!({"op": "list"})).await.expect("answered after five quiet minutes");
}
