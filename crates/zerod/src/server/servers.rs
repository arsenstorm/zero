//! Tasks' dev servers over the socket (servers.rs, daemon/servers.rs): `zero server start|expose|list|logs|restart|stop`.

use serde_json::{Value, json};

use super::{Request, Zerod, unknown};

pub(super) async fn handle(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    let given = request.server.clone().unwrap_or(Value::Null);
    let text = |key: &str| given[key].as_str().map(String::from);
    let name = || text("name").ok_or("Which server? Give its name");
    let port = given["port"].as_u64().map(|p| u16::try_from(p).map_err(|_| format!("{p} isn't a port"))).transpose()?;
    let hosts: Vec<String> = given["hosts"].as_array().into_iter().flatten().filter_map(|h| h.as_str().map(String::from)).collect();
    match request.op.as_str() {
        "servers" => {
            let here = crate::tunnel::mac_name();
            let mut rows: Vec<Value> = (daemon.servers(request.session.as_deref()).into_iter())
                .map(|s| {
                    let mut row = json!(s);
                    row["machine"] = json!(here);
                    row["label"] = json!(crate::local_names::machine());
                    row
                })
                .collect();
            // The user's whole list (the page's) has every linked machine's too: each asked for its own alone, so
            // nothing goes round.
            if request.session.is_none() && !request.task && given["here"] != true {
                rows.extend(linked(zerod).await);
            }
            Ok(json!(rows))
        }
        "serverStart" => {
            let spec = crate::servers::Spec {
                name: name()?,
                command: text("command").unwrap_or_default(),
                cwd: text("cwd"),
                port,
                ready: text("ready"),
                hosts,
                keep_alive: given["keepAlive"] == true,
            };
            daemon.start_server(&request.session()?, spec, request.task).map(|s| json!(s))
        }
        "serverExpose" => {
            let port = port.ok_or("Expose which port? --port N")?;
            daemon.expose_server(&request.session()?, &name()?, port, hosts, request.task).map(|s| json!(s))
        }
        "serverLogs" => {
            let lines = given["lines"].as_u64().unwrap_or(100) as usize;
            daemon.server_logs(&request.session()?, &name()?, lines, given["all"] == true).map(|log| json!({"log": log}))
        }
        "serverRestart" => daemon.restart_server(&request.session()?, &name()?, request.task).await.map(|s| json!(s)),
        "serverStop" => daemon.stop_server(&request.session()?, &name()?, request.task).await.map(|_| Value::Null),
        // What `zero server setup` trusts and points .test at: the CA's certificate (public) and the ports.
        "serverCa" => {
            let ca = daemon.names.ca()?;
            let (dns, tls) = (crate::local_names::DNS_PORT, crate::local_names::TLS_PORT);
            Ok(json!({"pem": ca.pem(), "dns": dns, "tls": tls, "machine": crate::local_names::machine()}))
        }
        other => unknown(other),
    }
}

/// Each online linked machine's own servers, their tasks as `id@machine` and named as this machine names it. A
/// machine that doesn't answer within a few seconds is left out.
async fn linked(zerod: &Zerod) -> Vec<Value> {
    let mut asked = tokio::task::JoinSet::new();
    for (device, _) in crate::federation::online(zerod) {
        let zerod = zerod.clone();
        asked.spawn(async move {
            let ask = json!({"op": "servers", "server": {"here": true}});
            let answer = crate::federation::ask_within(&zerod, &device, ask, std::time::Duration::from_secs(5)).await;
            let machine = crate::federation::name(&zerod, &device);
            let rows = answer.ok().and_then(|a| a.as_array().cloned()).unwrap_or_default();
            rows.into_iter()
                .map(|mut row| {
                    row["task"] = json!(format!("{}@{device}", row["task"].as_str().unwrap_or("")));
                    row["machine"] = json!(machine);
                    // Reached here by its name there, once .test resolves here; never its port there.
                    let name = format!("{}.{}.zero.test", row["name"].as_str().unwrap_or(""), row["label"].as_str().unwrap_or(""));
                    let names = &zerod.daemon.names;
                    row["link"] = json!(names.resolving().then(|| names.link(&name, 0)));
                    row
                })
                .collect::<Vec<_>>()
        });
    }
    asked.join_all().await.into_iter().flatten().collect()
}
