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
        Some("setup") => setup(),
        _ => usage(),
    }
    std::process::exit(0)
}

/// `zero server setup [--remove] [--dry-run] [--os macos|linux]`: zero.test's root steps, once, run through sudo
/// (the user's password), or printed. They point .test at zerod's DNS, trust this machine's CA, and give
/// 127.0.0.2:443 to zerod's TLS port. What root runs at boot is written here, root's own, never a file in Zero's
/// folder, which a task could change.
fn setup() {
    let ca = zerod("serverCa", json!({}));
    let os = flag("os").unwrap_or_else(|| std::env::consts::OS.to_string());
    let (dns, tls, machine) = (&ca["dns"], &ca["tls"], text(&ca, "machine"));
    let pem = format!("{}\n", text(&ca, "pem").trim_end());
    let remove = flag("remove").is_some();
    let script = match (os.as_str(), remove) {
        ("macos", false) => format!(
            r#"set -e
if [ -e /etc/resolver/test ] && ! grep -qx 'port {dns}' /etc/resolver/test; then
  echo "zero: /etc/resolver/test is another tool's, so Zero leaves it: remove it first" >&2; exit 1
fi
mkdir -p /etc/resolver "/Library/Application Support/Zero"
cat > "{MAC_PEM}" <<'ZERO'
{pem}ZERO
security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain "{MAC_PEM}"
echo 'rdr pass on lo0 inet proto tcp from any to 127.0.0.2 port 443 -> 127.0.0.1 port {tls}' > {ANCHOR}
cat > {PLIST} <<'ZERO'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>com.arsen.zero.names</string>
<key>ProgramArguments</key><array><string>/bin/sh</string><string>-c</string>
<string>/sbin/ifconfig lo0 alias 127.0.0.2 up; /sbin/pfctl -a com.apple/zero-names -f {ANCHOR}; /sbin/pfctl -E</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>
ZERO
chown root:wheel {PLIST} {ANCHOR} "{MAC_PEM}"
chmod 644 {PLIST} {ANCHOR} "{MAC_PEM}"
launchctl bootout system {PLIST} 2>/dev/null || true
launchctl bootstrap system {PLIST}
printf 'nameserver 127.0.0.1\nport {dns}\n' > /etc/resolver/test
"#
        ),
        ("macos", true) => format!(
            r#"launchctl bootout system {PLIST} 2>/dev/null || true
/sbin/pfctl -a com.apple/zero-names -F all 2>/dev/null || true
/sbin/ifconfig lo0 -alias 127.0.0.2 2>/dev/null || true
security remove-trusted-cert -d "{MAC_PEM}" 2>/dev/null || true
security delete-certificate -c "Zero Local CA ({machine})" /Library/Keychains/System.keychain 2>/dev/null || true
grep -qx 'port {dns}' /etc/resolver/test && rm -f /etc/resolver/test || true
rm -f {ANCHOR} {PLIST} "{MAC_PEM}"
"#
        ),
        ("linux", false) => format!(
            r#"set -e
cat > {LINUX_PEM} <<'ZERO'
{pem}ZERO
update-ca-certificates
cat > {UNIT} <<'ZERO'
[Unit]
Description=Zero's plain names: 127.0.0.2:443 is zerod's {tls}
After=network.target
[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/bin/sh -c 'iptables -t nat -C {RULE} 2>/dev/null || iptables -t nat -A {RULE}'
ExecStop=/bin/sh -c 'iptables -t nat -D {RULE} || true'
[Install]
WantedBy=multi-user.target
ZERO
systemctl daemon-reload
systemctl enable --now zero-names.service
mkdir -p /etc/systemd/resolved.conf.d
printf '[Resolve]\nDNS=127.0.0.1:{dns}\nDomains=~test\n' > {RESOLVED}
systemctl restart systemd-resolved
"#,
            RULE = format!("OUTPUT -o lo -p tcp -d 127.0.0.2 --dport 443 -j REDIRECT --to-ports {tls}")
        ),
        ("linux", true) => format!(
            r#"systemctl disable --now zero-names.service 2>/dev/null || true
rm -f {RESOLVED} {UNIT} {LINUX_PEM}
systemctl daemon-reload
update-ca-certificates --fresh
systemctl restart systemd-resolved
"#
        ),
        _ => usage(),
    };
    if flag("dry-run").is_some() {
        print!("{script}");
        return;
    }
    println!("zero: these steps run as root, through sudo:\n\n{script}");
    let ran = std::process::Command::new("sudo").args(["/bin/sh", "-c", &script]).status();
    match ran {
        Ok(status) if status.success() && remove => println!("zero: zero.test is gone from this machine"),
        Ok(status) if status.success() => println!("zero: done: servers' links are their names within 30 seconds (zero server list)"),
        _ => crate::fail("zero: the steps didn't all run: see above"),
    }
}

const MAC_PEM: &str = "/Library/Application Support/Zero/names-ca.pem";
const ANCHOR: &str = "/etc/pf.anchors/zero-names";
const PLIST: &str = "/Library/LaunchDaemons/com.arsen.zero.names.plist";
const RESOLVED: &str = "/etc/systemd/resolved.conf.d/zero-names.conf";
const LINUX_PEM: &str = "/usr/local/share/ca-certificates/zero-names.crt";
const UNIT: &str = "/etc/systemd/system/zero-names.service";

fn list(session: Option<&str>) -> Vec<Value> {
    zerod("servers", json!({"session": session})).as_array().cloned().unwrap_or_default()
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or("").to_string()
}
