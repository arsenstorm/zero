//! `zero server`: dev servers Zero runs for this task (zerod's servers.rs), on a port of their own, outliving its turns.

use serde_json::{Value, json};

use crate::tasks::target_session;
use crate::wire::zerod;
use crate::{flag, flags, positional, usage};

pub fn server() -> ! {
    let given = positional();
    let session = target_session();
    let name = || given.get(1).cloned().unwrap_or_else(|| usage());
    match given.first().map(String::as_str) {
        Some("start") => {
            let command = given.get(2..).filter(|rest| !rest.is_empty()).map(|rest| rest.join(" ")).unwrap_or_else(|| usage());
            let port = flag("port").filter(|p| p != "auto").map(|p| p.parse::<u16>().unwrap_or_else(|_| usage()));
            let cwd = crate::tasks::full_path(&flag("cwd").unwrap_or_else(|| ".".into()));
            let spec =
                json!({"name": name(), "command": command, "cwd": cwd, "port": port, "ready": flag("ready"), "hosts": flags("host")});
            let started = zerod("serverStart", json!({"session": session, "server": spec}));
            let name = text(&started, "name");
            // Until it listens, exits too often or a minute and a half has gone: its state is the answer.
            for _ in 0..180 {
                let now = list(session.as_deref()).into_iter().find(|s| text(s, "name") == name).unwrap_or(Value::Null);
                match now["state"].as_str() {
                    Some("running") => {
                        println!("zero: {name} is running on port {}: {}", now["port"], text(&now, "link"));
                        std::process::exit(0)
                    }
                    Some("failed") | None => {
                        let log = zerod("serverLogs", json!({"session": session, "server": {"name": name, "lines": 20}}));
                        crate::fail(&format!("zero: {name} didn't start. Its log ends:\n{}", text(&log, "log")))
                    }
                    _ => std::thread::sleep(std::time::Duration::from_millis(500)),
                }
            }
            println!(
                "zero: {name} started on port {} but isn't answering yet: zero server logs {name}. It's {}",
                started["port"],
                text(&started, "link")
            );
        }
        Some("expose") => {
            let port = flag("port").and_then(|p| p.parse::<u16>().ok()).unwrap_or_else(|| usage());
            let exposed =
                zerod("serverExpose", json!({"session": session, "server": {"name": name(), "port": port, "hosts": flags("host")}}));
            println!("zero: {} is {}", text(&exposed, "name"), text(&exposed, "link"));
        }
        Some("list") => {
            let servers = list(session.as_deref());
            if servers.is_empty() {
                println!("zero: no servers");
            }
            for s in servers {
                println!("{}  {}  {}  {}  {}", text(&s, "name"), text(&s, "state"), s["port"], text(&s, "link"), text(&s, "cwd"));
            }
        }
        Some("logs") => {
            let lines = flag("lines").map(|n| n.parse::<u64>().unwrap_or_else(|_| usage()));
            let mut ask = json!({"name": name()});
            if let Some(lines) = lines {
                ask["lines"] = json!(lines);
            }
            let log = zerod("serverLogs", json!({"session": session, "server": ask}));
            println!("{}", text(&log, "log"));
        }
        Some("restart") => {
            let restarted = zerod("serverRestart", json!({"session": session, "server": {"name": name()}}));
            println!("zero: {} is starting again on port {}", text(&restarted, "name"), restarted["port"]);
        }
        Some("stop") => {
            zerod("serverStop", json!({"session": session, "server": {"name": name()}}));
            println!("zero: {} stopped", name());
        }
        _ => usage(),
    }
    std::process::exit(0)
}

fn list(session: Option<&str>) -> Vec<Value> {
    zerod("servers", json!({"session": session})).as_array().cloned().unwrap_or_default()
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or("").to_string()
}
