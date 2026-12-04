//! Sign-ins zerod runs for a browser (build-dev/web/signin-web.md): the CLI's own flow, in a terminal of its own, its
//! page (and Codex's code) given back, and the code Claude's page shows typed into it (`give_code`). What the CLI
//! makes (a token, a login) goes to the sign-ins' store or stays in the account's home: never in an answer, an event
//! or a log line.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The commands run, each before its terminal is put round it; stand-ins in tests.
#[derive(Clone)]
pub struct Commands {
    /// `claude setup-token`: its page, then the code typed in, then the token it prints.
    pub setup_token: Vec<String>,
    /// `codex login --device-auth`: its page and code; Codex keeps the login in CODEX_HOME.
    pub device: Vec<String>,
    /// Codex's app-server in an account's home: who signed in, its usage, a ChatGPT or key sign-in.
    pub app_server: Vec<String>,
}

impl Commands {
    pub fn real() -> Commands {
        Commands {
            // Wide, so the token (about 110 characters) prints on one line.
            setup_token: crate::adapter::login_shell(&["sh", "-c", "stty cols 400 rows 50 2>/dev/null; exec claude setup-token"]),
            // In a file in its home, never a keyring.
            device: crate::adapter::login_shell(&["codex", "-c", "cli_auth_credentials_store=\"file\"", "login", "--device-auth"]),
            // Under the profile where zerod has them, with the account's home its own (server/signins.rs `codex_in`).
            app_server: crate::adapter::codex_in_shell(crate::own::agent_env_file().as_deref(), &["codex", "app-server"]),
        }
    }
}

static STAND_IN: Mutex<Option<Commands>> = Mutex::new(None);

/// Tests' stand-ins for the CLIs, for every sign-in after.
pub fn stand_in(commands: Commands) {
    *STAND_IN.lock().unwrap() = Some(commands)
}

fn commands() -> Commands {
    STAND_IN.lock().unwrap().clone().unwrap_or_else(Commands::real)
}

/// Codex's app-server as an account's home runs it: the real one, or the tests' stand-in.
pub fn app_server() -> Vec<String> {
    commands().app_server
}

/// `argv` in a terminal of its own (`script`): the CLIs' sign-in screens expect one.
fn in_terminal(argv: &[String]) -> Vec<String> {
    #[cfg(target_os = "macos")]
    return ["/usr/bin/script", "-q", "/dev/null"].iter().map(|s| s.to_string()).chain(argv.iter().cloned()).collect();
    // util-linux's script takes the command as one line for a shell, and its exit code only with -e.
    #[cfg(not(target_os = "macos"))]
    {
        let line = argv.iter().map(|word| format!("'{}'", word.replace('\'', r"'\''"))).collect::<Vec<_>>().join(" ");
        vec!["/usr/bin/script".into(), "-qec".into(), line, "/dev/null".into()]
    }
}

/// The pending sign-ins' terminals, by sign-in id: where their code goes, once.
static PENDING: LazyLock<Mutex<HashMap<String, tokio::sync::mpsc::UnboundedSender<String>>>> = LazyLock::new(Default::default);

/// The longest code taken: Claude's is about a hundred characters.
const CODE_MAX: usize = 2048;

/// Where `give_code` sends pending sign-in `id`'s code, once, for a flow that types it in itself (Claude's /login).
pub fn waiting(id: &str) -> tokio::sync::mpsc::UnboundedReceiver<String> {
    let (codes, code) = tokio::sync::mpsc::unbounded_channel();
    PENDING.lock().unwrap().insert(id.to_string(), codes);
    code
}

/// Sign-in `id` cancelled: no code goes to it.
pub fn forget(id: &str) {
    PENDING.lock().unwrap().remove(id);
}

/// Types `code` into pending sign-in `id`'s CLI, as one line, once.
pub fn give_code(id: &str, code: &str) -> Result<(), String> {
    let code = code.trim();
    if code.is_empty() || code.len() > CODE_MAX || code.chars().any(char::is_control) {
        return Err("That isn't a sign-in code: paste the one line the page shows".into());
    }
    let terminal = PENDING.lock().unwrap().remove(id).ok_or("No sign-in is waiting for a code")?;
    terminal.send(code.to_string()).map_err(|_| "The sign-in has ended".to_string())
}

/// The CLI's screen as text: colours, cursor moves and links taken out.
fn plain(screen: &str) -> String {
    static CONTROLS: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b\[[0-9;?<>=]*[ -/]*[@-~]|\x1b[()][A-Za-z0-9]").unwrap());
    CONTROLS.replace_all(screen, "").into_owned()
}

fn page(text: &str) -> Option<String> {
    let start = text.find("https://")?;
    let url: String = text[start..].chars().take_while(|c| !c.is_whitespace() && !c.is_control()).collect();
    (url.len() > "https://".len()).then_some(url)
}

/// What a sign-in's CLI showed, read as it comes, `found` asked of all of it so far each time; ends with the CLI.
async fn watch(argv: &[String], env: &[(String, String)], id: Option<&str>, mut found: impl FnMut(&str) -> bool) -> Result<bool, String> {
    let argv = in_terminal(argv);
    let mut child = tokio::process::Command::new(&argv[0])
        .args(&argv[1..])
        .envs(env.iter().cloned())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Couldn't start the sign-in: {e}"))?;
    let mut input = child.stdin.take().ok_or("The sign-in has no input")?;
    let mut output = child.stdout.take().ok_or("The sign-in has no output")?;
    let (codes, mut code) = tokio::sync::mpsc::unbounded_channel::<String>();
    if let Some(id) = id {
        PENDING.lock().unwrap().insert(id.to_string(), codes);
    }
    let (mut screen, mut chunk) = (String::new(), [0u8; 4096]);
    let ended = loop {
        tokio::select! {
            read = output.read(&mut chunk) => match read {
                Ok(0) | Err(_) => break false,
                Ok(n) => {
                    // ponytail: what a sign-in shows is a few KB; a CLI printing more is cut off at 1 MB.
                    if screen.len() < 1 << 20 {
                        screen.push_str(&String::from_utf8_lossy(&chunk[..n]));
                    }
                    if found(&plain(&screen)) {
                        break true;
                    }
                }
            },
            Some(typed) = code.recv() => {
                // Enter, as the terminal's keyboard sends it.
                let _ = input.write_all(format!("{typed}\r").as_bytes()).await;
            }
        }
    };
    if let Some(id) = id {
        PENDING.lock().unwrap().remove(id);
    }
    let status = if ended { None } else { child.wait().await.ok() };
    Ok(ended || status.is_some_and(|s| s.success()))
}

/// `claude setup-token` with `env`, for pending sign-in `id`: its page to `page` as soon as it shows one, the code
/// taken by `give_code`, and the token it prints.
pub async fn setup_token(
    env: &[(String, String)], id: &str, page_to: tokio::sync::oneshot::Sender<Option<String>>,
) -> Result<String, String> {
    static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"sk-ant-oat[0-9]{2}-[A-Za-z0-9_-]{40,}").unwrap());
    let (mut page_to, mut token) = (Some(page_to), None);
    watch(&commands().setup_token, env, Some(id), |screen| {
        if let Some(url) = page(screen)
            && let Some(to) = page_to.take()
        {
            let _ = to.send(Some(url));
        }
        // Whole: the token is followed by its line's end, not cut mid-way by a chunk.
        token = TOKEN.find(screen).filter(|t| screen[t.end()..].starts_with(['\r', '\n'])).map(|t| t.as_str().to_string());
        token.is_some()
    })
    .await?;
    if let Some(to) = page_to {
        let _ = to.send(None);
    }
    token.ok_or_else(|| "Claude Code's sign-in ended without a token".into())
}

/// `codex login --device-auth` with `env` (the account's CODEX_HOME): its page and code to `shown`, then whether Codex
/// signed in.
pub async fn codex_device(env: &[(String, String)], shown: tokio::sync::oneshot::Sender<Option<(String, String)>>) -> Result<(), String> {
    static CODE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\b[A-Z0-9]{4,}-[A-Z0-9]{4,}\b").unwrap());
    let mut shown = Some(shown);
    // Under the profile where zerod has them, the account's new home its own, as Codex's other runs there.
    let home = env.iter().find(|(name, _)| name == "CODEX_HOME").map(|(_, home)| std::path::PathBuf::from(home));
    let device = crate::seatbelt::codex_own_run(commands().device, &home.unwrap_or_else(|| "/dev/null".into()))?;
    let signed_in = watch(&device, env, None, |screen| {
        if let (Some(url), Some(code)) = (page(screen), CODE.find(screen))
            && let Some(to) = shown.take()
        {
            let _ = to.send(Some((url, code.as_str().to_string())));
        }
        false
    })
    .await?;
    if let Some(to) = shown {
        let _ = to.send(None);
    }
    if signed_in { Ok(()) } else { Err("Codex didn't sign in".into()) }
}
