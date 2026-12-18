//! Signing a Codex account in through Codex's own app-server, in that account's home: Codex shows its ChatGPT sign-in
//! page and keeps what it's given; Zero only asks it to start, passes the link on, and reads back who signed in.

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use zerod::codex_login::{Method, account, rate_limits, sign_in};

/// A stand-in app-server: answers each request as Codex's schema has it; `finish` is how the browser part ends.
fn codex(finish: Option<Value>) -> (tokio::io::DuplexStream, tokio::task::JoinHandle<Vec<Value>>) {
    let (zero, server) = tokio::io::duplex(1 << 16);
    let task = tokio::spawn(async move {
        let (read, mut write) = tokio::io::split(server);
        let mut lines = BufReader::new(read).lines();
        let mut heard = vec![];
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            heard.push(message.clone());
            let reply = match message["method"].as_str() {
                Some("initialize") => Some(json!({"id": message["id"], "result": {"userAgent": "codex"}})),
                Some("account/login/start") if message["params"]["type"] == "chatgpt" => Some(
                    json!({"id": message["id"], "result": {"type": "chatgpt", "loginId": "l1", "authUrl": "https://auth.openai.com/authorize?x=1"}}),
                ),
                Some("account/login/start") => Some(json!({"id": message["id"], "result": {"type": "apiKey"}})),
                Some("account/read") => Some(
                    json!({"id": message["id"], "result": {"account": {"type": "chatgpt", "email": "c@example.com", "planType": "pro"}}}),
                ),
                Some("account/rateLimits/read") => Some(json!({"id": message["id"], "result": {"rateLimits": {
                    "primary": {"usedPercent": 12.0, "windowDurationMins": 300, "resetsAt": 1793970000},
                    "secondary": {"usedPercent": 64.0, "windowDurationMins": 10080, "resetsAt": 1794400000}}}})),
                _ => None,
            };
            if let Some(reply) = reply {
                write.write_all(format!("{reply}\n").as_bytes()).await.unwrap()
            }
            if message["method"] == "account/login/start"
                && let Some(finish) = &finish
            {
                write.write_all(format!("{finish}\n").as_bytes()).await.unwrap();
            }
            let renewing = message["params"]["refreshToken"] == true;
            if (message["method"] == "account/read" && !renewing) || message["method"] == "account/rateLimits/read" {
                break;
            }
        }
        heard
    });
    (zero, task)
}

#[tokio::test]
async fn a_chatgpt_sign_in_gives_its_page_then_who_signed_in() {
    let (zero, server) = codex(Some(json!({"method": "account/login/completed", "params": {"loginId": "l1", "success": true}})));
    let (read, write) = tokio::io::split(zero);
    let (link, page) = tokio::sync::oneshot::channel();
    let account = sign_in(read, write, Method::ChatGpt, link).await.unwrap();
    assert_eq!(page.await.unwrap().as_deref(), Some("https://auth.openai.com/authorize?x=1"), "Codex's own page, for the user to open");
    assert_eq!((account.email.as_deref(), account.plan.as_deref()), (Some("c@example.com"), Some("pro")));
    let heard = server.await.unwrap();
    assert_eq!(
        heard.iter().filter_map(|m| m["method"].as_str()).collect::<Vec<_>>(),
        ["initialize", "initialized", "account/login/start", "account/read"]
    );
}

#[tokio::test]
async fn a_sign_in_turned_down_says_why() {
    let (zero, _server) = codex(Some(
        json!({"method": "account/login/completed", "params": {"loginId": "l1", "success": false, "error": "Login was cancelled"}}),
    ));
    let (read, write) = tokio::io::split(zero);
    let (link, _page) = tokio::sync::oneshot::channel();
    assert_eq!(sign_in(read, write, Method::ChatGpt, link).await.unwrap_err(), "Codex didn't sign in: Login was cancelled");
}

#[tokio::test]
async fn an_api_key_is_given_to_codex_to_keep() {
    let (zero, server) = codex(None);
    let (read, write) = tokio::io::split(zero);
    let (link, page) = tokio::sync::oneshot::channel();
    sign_in(read, write, Method::ApiKey("sk-test".into()), link).await.unwrap();
    assert_eq!(page.await.unwrap(), None, "no page to open");
    let heard = server.await.unwrap();
    assert_eq!(heard[2]["params"], json!({"type": "apiKey", "apiKey": "sk-test"}));
}

#[tokio::test]
async fn whose_home_it_is_is_read_back_without_signing_in() {
    let (zero, server) = codex(None);
    let (read, write) = tokio::io::split(zero);
    let account = account(read, write).await.unwrap();
    assert_eq!((account.email.as_deref(), account.plan.as_deref()), (Some("c@example.com"), Some("pro")));
    let heard = server.await.unwrap();
    assert_eq!(heard.iter().filter_map(|m| m["method"].as_str()).collect::<Vec<_>>(), ["initialize", "initialized", "account/read"]);
}

#[tokio::test]
async fn an_accounts_usage_is_read_without_a_task() {
    let (zero, server) = codex(None);
    let (read, write) = tokio::io::split(zero);
    let usage = rate_limits(read, write, false).await.unwrap();
    let windows: Vec<_> = usage.windows.iter().map(|w| (w.name.as_str(), w.used, w.resets_at)).collect();
    assert_eq!(windows, [("5 hours", 0.12, Some(1793970000)), ("7 days", 0.64, Some(1794400000))]);
    assert!(!usage.limited);
    let heard = server.await.unwrap();
    assert_eq!(
        heard.iter().filter_map(|m| m["method"].as_str()).collect::<Vec<_>>(),
        ["initialize", "initialized", "account/rateLimits/read"]
    );
}

/// A stand-in app-server answering `account/rateLimits/read` with `result`.
fn codex_limits(result: Value) -> tokio::io::DuplexStream {
    let (zero, server) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move {
        let (read, mut write) = tokio::io::split(server);
        let mut lines = BufReader::new(read).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            let reply = match message["method"].as_str() {
                Some("initialize") => json!({"id": message["id"], "result": {"userAgent": "codex"}}),
                Some("account/rateLimits/read") => json!({"id": message["id"], "result": result}),
                _ => continue,
            };
            write.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
        }
    });
    zero
}

/// A read when the account may not go on (Codex's `ordinaryUsageAllowed`), its windows' figures aside, is a limit; a
/// read with no window at all is an account whose plan has none (an API key's), said so rather than nothing known.
#[tokio::test]
async fn a_read_says_when_the_account_is_stopped_and_when_its_plan_has_no_limits() {
    let stopped = codex_limits(json!({"ordinaryUsageAllowed": false, "rateLimits": {
        "primary": {"usedPercent": 100, "windowDurationMins": 300, "resetsAt": 1793970000}, "rateLimitReachedType": "rate_limit_reached"}}));
    let (read, write) = tokio::io::split(stopped);
    let usage = rate_limits(read, write, false).await.unwrap();
    assert!(usage.limited);
    assert_eq!(usage.resets_at, Some(1793970000));
    assert!(!usage.no_limits);

    let key = codex_limits(json!({"rateLimits": {"primary": null, "secondary": null}}));
    let (read, write) = tokio::io::split(key);
    let usage = rate_limits(read, write, false).await.unwrap();
    assert!(usage.no_limits && !usage.limited && usage.windows.is_empty());
}

/// A holder's read near its token's end asks Codex to renew the sign-in first (`account/read` with `refreshToken`):
/// Codex renews only as a task calls the model, so a holder running no task would let the login lapse for every
/// machine. Codex does the renewal; Zero calls no provider.
#[tokio::test]
async fn a_read_that_renews_asks_codex_to_refresh_before_reading_the_limits() {
    let (zero, server) = codex(None);
    let (read, write) = tokio::io::split(zero);
    rate_limits(read, write, true).await.unwrap();
    let heard = server.await.unwrap();
    assert_eq!(
        heard.iter().filter_map(|m| m["method"].as_str()).collect::<Vec<_>>(),
        ["initialize", "initialized", "account/read", "account/rateLimits/read"]
    );
    assert_eq!(heard[2]["params"], json!({"refreshToken": true}));
}

/// A renewal Codex answers with an error says so in a line of its own. (Codex 0.177 mostly logs a failed refresh and
/// answers; the limits' 401 after it is then the refusal, signins.rs `renewal_refused`.)
#[tokio::test]
async fn a_renewal_codex_refuses_says_the_sign_in_couldnt_be_renewed() {
    let (zero, server) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move {
        let (read, mut write) = tokio::io::split(server);
        let mut lines = BufReader::new(read).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            let reply = match message["method"].as_str() {
                Some("initialize") => json!({"id": message["id"], "result": {"userAgent": "codex"}}),
                Some("account/read") => json!({"id": message["id"], "error": {"code": -32603, "message": "Failed to refresh token: 400"}}),
                _ => continue,
            };
            write.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
        }
    });
    let (read, write) = tokio::io::split(zero);
    assert_eq!(rate_limits(read, write, true).await.unwrap_err(), "Codex couldn't renew its sign-in: Failed to refresh token: 400");
}
