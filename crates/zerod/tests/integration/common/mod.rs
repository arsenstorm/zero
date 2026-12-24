//! Recorded runtimes for tests. A fixture is a transcript of a real session in zerod's own format: `{"in": …}`
//! for what the runtime said, `{"out": …}` for what was said to it. `play` stands in for the runtime: it says
//! the `in` lines in order and, at each `out` line, waits for Zero to say the same thing (the same method, or the
//! same Claude message type), so the session under test has to speak the protocol in the recorded order.
#![allow(dead_code)]

pub mod temp;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf};
use zerod::core::Core;
use zerod::model::{Change, Conversation, Provider};
use zerod::session::{Session, Transport};

pub fn fixture(name: &str) -> Vec<Value> {
    let path = format!("{}/tests/fixtures/{name}.jsonl", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// A fixture through a fresh core, as a replay would: the conversation it ends with and every change on the way.
pub fn replay(provider: Provider, name: &str) -> (Core, Vec<Change>) {
    let mut core = Core::new(Conversation::new("s1", provider, "/work/project"));
    let mut changes = vec![];
    for entry in fixture(name) {
        if let Some(message) = entry.get("out") {
            changes.extend(core.sent(message))
        }
        if let Some(message) = entry.get("in") {
            changes.extend(core.receive(message).changes)
        }
    }
    (core, changes)
}

/// Everything Zero wrote to the runtime, in order; and, once the script has run out, a way to say more.
#[derive(Clone, Default)]
pub struct Seen(
    Arc<Mutex<Vec<Value>>>,
    Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<Value>>>>,
    /// What the runtime answers a control request of this subtype with, in place of an empty success.
    Arc<Mutex<HashMap<String, Value>>>,
);

impl Seen {
    /// Has the runtime say `message` (after its script has played).
    pub fn say(&self, message: Value) {
        if let Some(say) = self.1.lock().unwrap().as_ref() {
            let _ = say.send(message);
        }
    }

    /// Has the runtime answer each control request of `subtype` with `response`.
    pub fn answer(&self, subtype: &str, response: Value) {
        self.2.lock().unwrap().insert(subtype.into(), response);
    }

    pub fn all(&self) -> Vec<Value> {
        self.0.lock().unwrap().clone()
    }

    /// The JSON-RPC methods, or the Claude message types (`control_request:interrupt` for a control request).
    pub fn methods(&self) -> Vec<String> {
        self.all().iter().filter_map(name).collect()
    }

    pub fn first(&self, method: &str) -> Option<Value> {
        self.all().into_iter().find(|m| name(m).as_deref() == Some(method))
    }

    /// What Zero said with this name, once it has: lines nothing answers (a Claude message, an ACP cancel) are
    /// sent before the fake has read them.
    /// Waits up to twenty seconds: what it waits on may run through the login shell, slow on a busy machine.
    pub async fn said(&self, method: &str, count: usize) -> Vec<Value> {
        for _ in 0..2000 {
            let found: Vec<Value> = self.all().into_iter().filter(|m| name(m).as_deref() == Some(method)).collect();
            if found.len() >= count {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("Zero never said {method} {count} times; it said {:?}", self.methods());
    }

    pub fn reply_to(&self, id: &Value) -> Option<Value> {
        self.all().into_iter().find(|m| m.get("method").is_none() && &m["id"] == id)
    }
}

fn name(message: &Value) -> Option<String> {
    if let Some(method) = message["method"].as_str() {
        return Some(method.into());
    }
    match message["type"].as_str()? {
        "control_request" => Some(format!("control_request:{}", message["request"]["subtype"].as_str().unwrap_or(""))),
        other => Some(other.into()),
    }
}

/// Whether what Zero said is the recorded `out` line: the same request or notification, or the answer to the same
/// request of the runtime's.
fn same(recorded: &Value, said: &Value) -> bool {
    match (recorded.get("method"), recorded["type"].as_str()) {
        (Some(method), _) => said.get("method") == Some(method),
        (None, Some("control_response")) => {
            said["type"] == "control_response" && said["response"]["request_id"] == recorded["response"]["request_id"]
        }
        (None, Some(kind)) => name(said) == name(recorded) && said["type"] == kind,
        (None, None) => said.get("method").is_none() && said["id"] == recorded["id"],
    }
}

type In = Lines<BufReader<ReadHalf<DuplexStream>>>;
type Out = WriteHalf<DuplexStream>;

/// A transport whose far end plays `script`, a transcript fixture. Requests Zero makes that the script doesn't
/// expect get an empty success, so a test can go on talking after the script ends; `{"hangup": true}` hangs up.
pub fn play(script: Vec<Value>) -> (Transport, Seen) {
    let (zero_side, runtime_side) = tokio::io::duplex(1 << 20);
    let (zero_read, zero_write) = tokio::io::split(zero_side);
    let (runtime_read, mut runtime_write) = tokio::io::split(runtime_side);
    let seen = Seen::default();
    let recorder = seen.clone();
    let (say, mut said) = tokio::sync::mpsc::unbounded_channel::<Value>();
    *seen.1.lock().unwrap() = Some(say);
    tokio::spawn(async move {
        let mut lines = BufReader::new(runtime_read).lines();
        // Recorded ids of Zero's requests → the ids Zero used this time.
        let mut ids: HashMap<String, Value> = HashMap::new();
        for entry in script {
            if entry.get("hangup").is_some() {
                return;
            }
            if let Some(message) = entry.get("in") {
                let mut message = message.clone();
                if message.get("method").is_none()
                    && let Some(actual) = message.get("id").and_then(|id| ids.get(&key(id)))
                {
                    message["id"] = actual.clone()
                }
                if message["type"] == "control_response"
                    && let Some(actual) = ids.get(&key(&message["response"]["request_id"]))
                {
                    message["response"]["request_id"] = actual.clone();
                }
                write(&mut runtime_write, &message).await;
            }
            if let Some(recorded) = entry.get("out") {
                let Some(said) = wait(&mut lines, &mut runtime_write, &recorder, &|m| same(recorded, m)).await else { return };
                if recorded.get("method").is_some()
                    && let (Some(from), Some(to)) = (recorded.get("id"), said.get("id"))
                {
                    ids.insert(key(from), to.clone());
                }
                if recorded["type"] == "control_request" {
                    ids.insert(key(&recorded["request_id"]), said["request_id"].clone());
                }
            }
        }
        // The script is over: keep answering what Zero says, and say what the test asks for.
        loop {
            tokio::select! {
                line = lines.next_line() => {
                    let Ok(Some(line)) = line else { return };
                    let message: Value = serde_json::from_str(&line).unwrap();
                    recorder.0.lock().unwrap().push(message.clone());
                    if message.get("method").is_some() && message.get("id").is_some() {
                        write(&mut runtime_write, &json!({"jsonrpc": "2.0", "id": message["id"], "result": {}})).await;
                    }
                    if message["type"] == "control_request" {
                        write(&mut runtime_write, &control_answer(&recorder, &message)).await;
                    }
                }
                Some(message) = said.recv() => write(&mut runtime_write, &message).await,
            }
        }
    });
    (Transport::new(zero_read, zero_write), seen)
}

/// Reads what Zero says until `wanted` matches, answering any other request on the way.
async fn wait(lines: &mut In, out: &mut Out, seen: &Seen, wanted: &(dyn Fn(&Value) -> bool + Sync)) -> Option<Value> {
    while let Ok(Some(line)) = lines.next_line().await {
        let message: Value = serde_json::from_str(&line).unwrap();
        seen.0.lock().unwrap().push(message.clone());
        if wanted(&message) {
            return Some(message);
        }
        if message.get("method").is_some() && message.get("id").is_some() {
            write(out, &json!({"jsonrpc": "2.0", "id": message["id"], "result": {}})).await;
        }
        if message["type"] == "control_request" {
            write(out, &control_answer(seen, &message)).await;
        }
    }
    None
}

fn control_answer(seen: &Seen, request: &Value) -> Value {
    let subtype = request["request"]["subtype"].as_str().unwrap_or_default();
    let response = seen.2.lock().unwrap().get(subtype).cloned().unwrap_or(json!({}));
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": request["request_id"], "response": response}})
}

fn key(id: &Value) -> String {
    id.as_str().map(String::from).unwrap_or_else(|| id.to_string())
}

async fn write(out: &mut Out, message: &Value) {
    let mut line = serde_json::to_vec(message).unwrap();
    line.push(b'\n');
    let _ = out.write_all(&line).await;
}

/// The compact window is zerod-wide (adapter::set_compact_window): the tests that set it take turns.
pub static COMPACT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Waits up to five seconds for the session's conversation to satisfy `test`.
pub async fn until(session: &Session, test: impl Fn(&Conversation) -> bool) -> Conversation {
    for _ in 0..500 {
        let now = session.snapshot();
        if test(&now) {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out; the conversation is {:#?}", session.snapshot());
}

/// Waits up to ten seconds for `test`, then fails saying `what`: for a condition that comes late on a busy machine.
pub async fn eventually(what: &str, test: impl Fn() -> bool) {
    for _ in 0..1000 {
        if test() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

/// Waits for a task started or spawned on `daemon` to have its process: its first turn starts only once its folder is
/// kept for rewind (daemon/start.rs start_first_turn), which a busy machine takes its time over.
pub async fn attached(daemon: &zerod::daemon::Daemon, id: &str) {
    eventually(&format!("{id}'s process"), || daemon.session(id).is_ok_and(|s| s.is_attached())).await
}

/// The quickest of `n` runs of `run`: what it costs, without the waits for a core a busy machine adds to some runs.
pub fn quickest(n: usize, mut run: impl FnMut()) -> Duration {
    (0..n)
        .map(|_| {
            let began = std::time::Instant::now();
            run();
            began.elapsed()
        })
        .min()
        .unwrap_or_default()
}

/// A stand-in task's process tree, a shell with two children, killed with them when dropped: the test process's own
/// tree is the whole suite's, which grows as other tests run.
pub struct Tree(pub std::process::Child);

impl Tree {
    pub fn new() -> Tree {
        use std::os::unix::process::CommandExt;
        let child = std::process::Command::new("/bin/sh").args(["-c", "sleep 60 & sleep 60 & wait"]).process_group(0).spawn().unwrap();
        Tree(child)
    }
    pub fn pid(&self) -> i32 {
        self.0.id() as i32
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        unsafe { libc::kill(-(self.0.id() as i32), libc::SIGKILL) };
        let _ = self.0.wait();
    }
}

/// A process a test started (a zerod, say), killed and reaped when dropped: a test that fails before it stops the
/// process leaves it running no more than one that passes (2026-12-24: a run left 78 zerods, 1.5 GB, for days).
/// tokio's are `kill_on_drop`. What it started in turn, temp.rs kills as the program exits.
pub struct Started(pub std::process::Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl std::ops::Deref for Started {
    type Target = std::process::Child;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Started {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Every file under `dir`, read as text.
pub fn all_text(dir: &std::path::Path) -> String {
    let mut text = String::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            text += &all_text(&path);
        } else {
            text += &String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default());
        }
    }
    text
}

/// A folder of its own in the test program's temporary folder (`temp.rs`: removed as the program exits), empty.
pub fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = temp::root().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The fake value a stand-in CLI makes: it must reach the sign-ins' store and nothing the browser is sent.
pub const FAKE_TOKEN: &str = "sk-ant-oat01-FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE0000";

/// The folders the `claude auth logout` stand-in signed out, one a line.
pub fn signed_out() -> String {
    stand_ins();
    let dir = temp::root().join("sign-in-clis");
    std::fs::read_to_string(dir.join("logout.done")).unwrap_or_default()
}

/// Stand-ins for `claude setup-token` (its page, then the code typed in, then the token) and `codex login
/// --device-auth` (its page and code, then auth.json in CODEX_HOME), as zerod runs them, in a terminal.
pub fn stand_ins() {
    static WRITTEN: std::sync::Once = std::sync::Once::new();
    WRITTEN.call_once(|| {
        let dir = temp::root().join("sign-in-clis");
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: String| {
            let path = dir.join(name);
            std::fs::write(&path, body).unwrap();
            vec!["/bin/sh".to_string(), path.to_string_lossy().into_owned()]
        };
        let setup_token = script(
            "setup-token",
            format!(
                "echo $$ > \"$CLAUDE_CONFIG_DIR.pid\"\n\
             printf 'Browser didn'\"'\"'t open? \\033[1mhttps://claude.example/oauth/authorize?code=true\\033[0m\\n'\n\
             printf 'Paste code here if prompted > '\nread code\n\
             [ \"$code\" = good-code ] || {{ echo 'Invalid code'; exit 1; }}\n\
             printf '\\nYour OAuth token: \\033[32m{FAKE_TOKEN}\\033[0m\\n'\n"
            ),
        );
        let device = script(
            "device",
            format!(
                "printf 'Open \\033[4mhttps://auth.example/codex/device\\033[0m and enter \\033[1mWXYZ-12345\\033[0m\\n'\n\
             sleep 0.3\nprintf '{{\"tokens\":\"{FAKE_TOKEN}\"}}' > \"$CODEX_HOME/auth.json\"\necho 'Successfully logged in'\n"
            ),
        );
        // Codex's app-server, as asked who an account is: its email and plan; and its ChatGPT sign-in, which waits for
        // the browser on a port of its own (Codex's on 1455) and signs in once /auth/callback?code=good-code comes.
        let chatgpt = script(
            "chatgpt.py",
            // As Codex 0.160.1's login server: 127.0.0.1 in its redirect_uri; a good callback answered 302 to /success
            // (with the id token, which a client must not pass on), the sign-in done only once /success is fetched; a
            // refused one answered 200 with an error page.
            "import http.server, json, socketserver, sys\n\
             server = socketserver.TCPServer(('127.0.0.1', 0), http.server.BaseHTTPRequestHandler)\n\
             port = server.server_address[1]\n\
             url = f'https://auth.example/oauth/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A{port}%2Fauth%2Fcallback&state=s'\n\
             print(json.dumps({'id': 2, 'result': {'type': 'chatgpt', 'authUrl': url}}), flush=True)\n\
             seen = []\n\
             class Back(http.server.BaseHTTPRequestHandler):\n\
             \x20   def do_GET(self):\n\
             \x20       seen.append(self.path)\n\
             \x20       if self.path == '/auth/callback?code=good-code&state=s':\n\
             \x20           self.send_response(302); self.send_header('Location', '/success?id_token=FAKEFAKE'); self.end_headers()\n\
             \x20       else:\n\
             \x20           self.send_response(200); self.end_headers(); self.wfile.write(b'Sign-in error')\n\
             server.RequestHandlerClass = Back\n\
             while not seen or seen[-1].split('?')[0] != '/success':\n\
             \x20   server.handle_request()\n\
             open('auth.json', 'w').write('{\"tokens\":\"FAKEFAKE\"}')\n\
             print(json.dumps({'method': 'account/login/completed', 'params': {'success': True}}), flush=True)\n\
             for line in sys.stdin:\n\
             \x20   if 'account/read' in line:\n\
             \x20       print(json.dumps({'id': 3, 'result': {'account': {'type': 'chatgpt', 'email': 'browser@example.com', 'planType': 'pro'}}}), flush=True)\n"
                .into(),
        );
        let app_server = script(
            "app-server",
            format!(
            "while read line; do case \"$line\" in\n\
             *'\"initialize\"'*) echo '{{\"id\":1,\"result\":{{\"userAgent\":\"codex\"}}}}' ;;\n\
             *'account/login/start'*) exec python3 -I {} ;;\n\
             *'account/read'*) echo '{{\"id\":3,\"result\":{{\"account\":{{\"type\":\"chatgpt\",\"email\":\"device@example.com\",\"planType\":\"plus\"}}}}}}'; exit 0 ;;\n\
             esac; done\n",
                chatgpt[1]
            ),
        );
        zerod::cli_sign_in::stand_in(zerod::cli_sign_in::Commands { setup_token, device, app_server });
        // `claude auth login`: its page as an OSC 8 link, the code typed in if asked, the login written in its folder
        // (and shown, so a frame holding it is seen); `claude auth status` says who signed in once it's there.
        let login = script(
            "login",
            format!(
                "echo $$ > \"$CLAUDE_CONFIG_DIR.pid\"\n\
             echo 'Opening browser to sign in…'\n\
             printf 'If the browser didn'\"'\"'t open, visit:\\n\\033]8;;https://claude.example/oauth/login\\033\\\\https://claude.example/oauth/login\\033]8;;\\033\\\\\\n'\n\
             printf 'Paste code here if prompted > '\nread code\n\
             [ \"$code\" = good-code ] || {{ echo 'Invalid code'; exit 1; }}\n\
             printf '{{\"claudeAiOauth\":{{\"refreshToken\":\"{FAKE_TOKEN}\"}}}}' > \"$CLAUDE_CONFIG_DIR/.credentials.json\"\n\
             echo 'Login successful: {FAKE_TOKEN}'\n"
            ),
        );
        let status = script(
            "status",
            "[ -f \"$CLAUDE_CONFIG_DIR/.credentials.json\" ] && echo '{\"loggedIn\": true, \"email\": \"beta@example.com\", \"subscriptionType\": \"max\"}' || echo '{\"loggedIn\": false}'\n".into(),
        );
        // In a terminal, as zerod runs the real one: a code typed ends with Enter (\r), which only a terminal makes a line.
        #[cfg(target_os = "macos")]
        let login = ["/usr/bin/script", "-q", "/dev/null"].into_iter().map(String::from).chain(login).collect();
        #[cfg(not(target_os = "macos"))]
        let login = vec!["/usr/bin/script".into(), "-qec".into(), login.join(" "), "/dev/null".into()];
        // `claude auth logout`: notes the folder it signed out, if it's still there, and fails (a failed one still
        // removes the account).
        let logout = script("logout", "[ -d \"$CLAUDE_CONFIG_DIR\" ] && echo \"$CLAUDE_CONFIG_DIR\" >> \"$0.done\"; exit 1\n".into());
        zerod::claude_login::stand_in(zerod::claude_login::Commands { login, status, logout });
    })
}
