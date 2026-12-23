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
        "servers" => Ok(json!(daemon.servers(request.session.as_deref()))),
        "serverStart" => {
            let spec = crate::servers::Spec {
                name: name()?,
                command: text("command").unwrap_or_default(),
                cwd: text("cwd"),
                port,
                ready: text("ready"),
                hosts,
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
