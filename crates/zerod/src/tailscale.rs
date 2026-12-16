//! Zero over Tailscale, no relay in the path (docs/tailscale.md): on the user's click, `tailscale serve` puts the web
//! bridge (web.rs, 127.0.0.1) at https://<this machine>.<tailnet>.ts.net, and "Stop" takes it off. Tailscale ends TLS
//! and passes each request on to the bridge from loopback, with X-Forwarded-For and X-Forwarded-Host set (a client
//! can't leave them out), which is how web.rs tells a tailnet request from this machine's own page. Being on the
//! tailnet admits no one: a browser there pairs with a code a paired page made (`code`), and proves its key after.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};

use crate::web::{Admit, Refused};

/// How long a `tailscale` command may take: `serve` can wait on Tailscale's own prompts, which nothing here answers.
const WITHIN: Duration = Duration::from_secs(20);

/// Codes kept at once: an older one is let go as a new one is made.
const CODES: usize = 4;

#[derive(Default)]
pub struct Tailscale {
    /// The CLI, once set (`use_program`) or found.
    program: Mutex<Option<PathBuf>>,
    /// The web bridge's port, once it listens.
    port: Mutex<Option<u16>>,
    /// This machine's MagicDNS name while Tailscale serves the bridge on 443, as the last read found it.
    name: Mutex<Option<String>>,
    /// Pair codes made for tailnet browsers, newest last.
    codes: Mutex<Vec<Admit>>,
    /// Where the name is noted for the browser tools' keep-off (browser::consoles), in the user's own zerod.
    note: Mutex<Option<PathBuf>>,
    /// This machine's MagicDNS name while Tailscale runs, served or not, as last read and when (`dns_name`).
    dns: Mutex<Option<(std::time::Instant, Option<String>)>>,
}

/// How long `dns_name` keeps what it read.
const DNS_KEPT: Duration = Duration::from_secs(300);

impl Tailscale {
    /// The CLI to run: a test's fake, or the one Zero found.
    pub fn use_program(&self, program: PathBuf) {
        *self.program.lock().unwrap() = Some(program);
    }

    pub fn note_in(&self, file: PathBuf) {
        *self.note.lock().unwrap() = Some(file);
    }

    pub fn listening(&self, port: u16) {
        *self.port.lock().unwrap() = Some(port);
    }

    /// The name tailnet requests must carry, while Tailscale serves this bridge.
    pub fn name(&self) -> Option<String> {
        self.name.lock().unwrap().clone()
    }

    /// This machine's MagicDNS name while Tailscale runs, whether or not it serves the bridge: how another machine
    /// reaches it over SSH (device_ops `sshAddress`). Read at most every five minutes.
    pub async fn dns_name(&self) -> Option<String> {
        if let Some((at, name)) = self.dns.lock().unwrap().clone()
            && at.elapsed() < DNS_KEPT
        {
            return name;
        }
        let status = match self.program() {
            Some(program) => run(&program, &["status", "--json"]).await.ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()),
            None => None,
        };
        let name = status
            .filter(|status| status["BackendState"] == "Running")
            .and_then(|status| status["Self"]["DNSName"].as_str().map(|name| name.trim_end_matches('.').to_lowercase()))
            .filter(|name| !name.is_empty());
        *self.dns.lock().unwrap() = Some((std::time::Instant::now(), name.clone()));
        name
    }

    fn program(&self) -> Option<PathBuf> {
        let mut program = self.program.lock().unwrap();
        if program.is_none() {
            let app = PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
            *program = std::env::var_os("PATH")
                .into_iter()
                .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
                .map(|dir| dir.join("tailscale"))
                .chain([app])
                .find(|file| file.is_file());
        }
        program.clone()
    }

    /// Tailscale as it is now, for Settings › Devices: whether it's there and running, this machine's name, whether
    /// the tailnet has HTTPS certificates, and whether it serves this bridge (`serving`, at `url`) or something else
    /// on 443 (`taken`).
    pub async fn read(&self) -> Value {
        let Some(program) = self.program() else {
            self.served(None);
            return json!({"installed": false});
        };
        let status = run(&program, &["status", "--json"]).await.ok().and_then(|s| serde_json::from_str::<Value>(&s).ok());
        let Some(status) = status else {
            self.served(None);
            return json!({"installed": true, "running": false});
        };
        let name = status["Self"]["DNSName"].as_str().unwrap_or_default().trim_end_matches('.').to_lowercase();
        let running = status["BackendState"] == "Running" && !name.is_empty();
        let https = status["CertDomains"].as_array().is_some_and(|d| d.iter().any(|d| d.as_str() == Some(&name)));
        let config = run(&program, &["serve", "status", "--json"]).await.ok().and_then(|s| serde_json::from_str::<Value>(&s).ok());
        let config = config.unwrap_or_default();
        let ours = self.port.lock().unwrap().map(|port| format!("http://127.0.0.1:{port}"));
        let proxy = config["Web"][format!("{name}:443")]["Handlers"]["/"]["Proxy"].as_str().map(|p| p.trim_end_matches('/'));
        let serving = running && ours.is_some() && proxy == ours.as_deref();
        let taken = !serving && (config["TCP"]["443"].is_object() || proxy.is_some());
        self.served(serving.then(|| name.clone()));
        json!({
            "installed": true,
            "running": running,
            "name": (!name.is_empty()).then_some(&name),
            "https": https,
            "serving": serving,
            "taken": taken,
            "url": serving.then(|| format!("https://{name}")),
        })
    }

    /// "Use Tailscale": the bridge served on 443, only where nothing else is.
    pub async fn serve(&self) -> Result<Value, String> {
        let now = self.read().await;
        if now["serving"] == true {
            return Ok(now);
        }
        let program = self.program().ok_or("Tailscale isn't installed on this Mac")?;
        let port = self.port.lock().unwrap().ok_or("Zero's page isn't served on this Mac")?;
        if now["running"] != true {
            return Err("Tailscale isn't running or isn't signed in on this Mac".into());
        }
        if now["https"] != true {
            return Err(
                "Turn on MagicDNS and HTTPS Certificates for your tailnet in Tailscale's admin console (DNS), then try again".into()
            );
        }
        if now["taken"] == true {
            return Err("Tailscale already serves something else on port 443 of this Mac: Zero leaves it as it is".into());
        }
        run(&program, &["serve", "--bg", "--https=443", &format!("http://127.0.0.1:{port}")]).await?;
        let now = self.read().await;
        if now["serving"] != true {
            return Err("Tailscale didn't take it: try again, or see `tailscale serve status`".into());
        }
        Ok(now)
    }

    /// "Stop": the bridge off 443, if Tailscale serves it there; anything else there is left as it is.
    pub async fn stop(&self) -> Result<Value, String> {
        if self.read().await["serving"] == true {
            let program = self.program().ok_or("Tailscale isn't installed on this Mac")?;
            run(&program, &["serve", "--https=443", "off"]).await?;
        }
        self.codes.lock().unwrap().clear();
        Ok(self.read().await)
    }

    /// A one-time code for a browser on the tailnet to pair with, made for a page that's paired already.
    pub fn code(&self) -> Result<Value, String> {
        let name = self.name().ok_or("Use Tailscale first")?;
        let code = crate::web::new_code();
        let mut codes = self.codes.lock().unwrap();
        // ponytail: a few codes, oldest dropped; a wrong try counts against each one open.
        if codes.len() >= CODES {
            codes.remove(0);
        }
        codes.push(crate::web::code(&code, crate::web::CODE_LIFE));
        Ok(json!({"code": code, "url": format!("https://{name}")}))
    }

    /// Whether `typed` is one of the codes made (`code`), spending it.
    pub(crate) fn admit(&self, typed: &str) -> Result<(), Refused> {
        let codes = self.codes.lock().unwrap();
        let tries: Vec<_> = codes.iter().map(|admit| admit(typed)).collect();
        if tries.contains(&Ok(())) {
            Ok(())
        } else if tries.contains(&Err(Refused::Wrong)) {
            Err(Refused::Wrong)
        } else {
            Err(Refused::Gone)
        }
    }

    fn served(&self, name: Option<String>) {
        let mut kept = self.name.lock().unwrap();
        if *kept == name {
            return;
        }
        if let Some(file) = self.note.lock().unwrap().as_ref() {
            let _ = match &name {
                Some(name) => std::fs::write(file, name),
                None => std::fs::remove_file(file),
            };
        }
        *kept = name;
    }
}

/// `program` with `args`, its output, or its own words why not. Nothing on its input, and stopped past WITHIN.
async fn run(program: &std::path::Path, args: &[&str]) -> Result<String, String> {
    let child = tokio::process::Command::new(program).args(args).stdin(std::process::Stdio::null()).kill_on_drop(true).output();
    let output = match tokio::time::timeout(WITHIN, child).await {
        Err(_) => return Err(format!("`tailscale {}` took over {} seconds", args.join(" "), WITHIN.as_secs())),
        Ok(Err(error)) => return Err(format!("Couldn't run tailscale: {error}")),
        Ok(Ok(output)) => output,
    };
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim().lines().take(4).collect::<Vec<_>>().join(" ");
    Err(if said.is_empty() { format!("`tailscale {}` failed", args.join(" ")) } else { format!("Tailscale said: {said}") })
}
