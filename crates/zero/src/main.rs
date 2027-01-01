//! `zero`, the command agents reach Zero with, in Rust: the same commands, arguments, output and exit codes as the
//! Swift one (apps/macos/Sources/zero and ZeroFront), on the same sockets, so it runs wherever zerod does. Its help
//! is its own (help.rs): the Swift one, retired, printed the whole reference.

mod asks;
mod guard;
mod heavy;
mod help;
mod servers;
mod sys;
mod tasks;
mod wire;

use std::collections::HashMap;
use std::sync::OnceLock;

/// Flags that take no value.
const SWITCHES: [&str; 20] = [
    "async",
    "card",
    "blocked",
    "done",
    "merged",
    "completed",
    "waiting",
    "any",
    "mine",
    "all",
    "asked",
    "watch",
    "block",
    "ask",
    "lazy",
    "lead",
    "qr",
    "dry-run",
    "remove",
    "keep-alive",
];

struct Args {
    flags: HashMap<String, Vec<String>>,
    positional: Vec<String>,
}

static ARGS: OnceLock<Args> = OnceLock::new();
/// The command given, for `usage`.
static COMMAND: OnceLock<String> = OnceLock::new();

fn args() -> &'static Args {
    ARGS.get().expect("arguments read")
}

/// A flag's last value.
pub fn flag(key: &str) -> Option<String> {
    args().flags.get(key).and_then(|v| v.last().cloned())
}

/// Each value a flag was given.
pub fn flags(key: &str) -> Vec<String> {
    args().flags.get(key).cloned().unwrap_or_default()
}

pub fn positional() -> &'static [String] {
    &args().positional
}

pub fn fail(message: &str) -> ! {
    fail_with(message, 1)
}

pub fn fail_with(message: &str, code: i32) -> ! {
    eprintln!("{message}");
    std::process::exit(code)
}

/// Arguments that don't fit: the command's page, or the short help (none given, or one there isn't).
pub fn usage() -> ! {
    match COMMAND.get().map(|c| (c, help::page(c))) {
        Some((_, Some(page))) => eprint!("{page}"),
        Some((command, None)) => eprint!("zero: no command {command}\n\n{}", help::SHORT),
        None => eprint!("{}", help::SHORT),
    }
    std::process::exit(1)
}

/// `zero help [command | --all]`.
fn help(topic: Option<&str>) {
    match topic {
        None => print!("{}", help::SHORT),
        Some("--all" | "-a") => print!("{}", help::REFERENCE),
        Some(command) => match help::page(command) {
            Some(page) => print!("{page}"),
            None => fail(&format!("zero: no command {command}\n\n{}", help::SHORT.trim_end())),
        },
    }
}

fn main() {
    let mut given: Vec<String> = std::env::args().skip(1).collect();
    if given.is_empty() {
        usage();
    }
    let command = given.remove(0);
    if command == "help" {
        return help(given.first().map(String::as_str));
    }
    // --help after `--` is the command's own: zero watch -- cargo --help.
    if ["--help", "-h"].contains(&command.as_str()) || given.iter().take_while(|a| *a != "--").any(|a| a == "--help" || a == "-h") {
        return help(Some(command.as_str()).filter(|c| !c.starts_with('-')));
    }
    if command == "mcp" && !matches!(given.first().map(String::as_str), Some("add" | "list")) {
        tasks::zerod_mcp(&given);
    }
    let _ = COMMAND.set(command.clone());
    let mut parsed = Args { flags: HashMap::new(), positional: vec![] };
    let mut rest = given.into_iter();
    while let Some(arg) = rest.next() {
        if arg == "--" {
            parsed.positional.extend(rest.by_ref());
            break;
        }
        match arg.strip_prefix("--") {
            // `zero login --link` is a switch; elsewhere --link takes a value (zero later).
            Some(key) if SWITCHES.contains(&key) || command == "login" && key == "link" => {
                parsed.flags.entry(key.into()).or_default().push("1".into())
            }
            Some(key) => {
                let value = rest.next().unwrap_or_else(|| fail(&format!("zero: missing value for --{key}")));
                parsed.flags.entry(key.into()).or_default().push(value);
            }
            None => parsed.positional.push(arg),
        }
    }
    let _ = ARGS.set(parsed);
    let first = positional().first().map(String::as_str);
    match command.as_str() {
        "ask" => asks::ask(),
        "approve" => asks::approve(),
        "permission" => asks::permission(),
        "question" => asks::question(),
        "withdraw" => asks::withdraw(),
        "prompt" => asks::prompt(),
        "run" => asks::run(),
        "note" => asks::note(),
        "done" => asks::done(),
        "blocked" => asks::blocked(),
        "wait" if first.is_some_and(tasks::is_session) => tasks::wait(),
        "wait" => asks::wait(),
        "status" => asks::status(),
        "say" => asks::say(),
        "list" => asks::list(),
        "spawn" => tasks::spawn(),
        "send" => tasks::send(),
        "close" => tasks::close(),
        "archive" => tasks::archive(),
        "move" => tasks::move_task(),
        "workers" => tasks::workers(),
        "adopt" => tasks::adopt(),
        "detach" => tasks::detach(),
        "migrate" => tasks::migrate(),
        "tasks" => tasks::tasks(),
        "board" => tasks::board(),
        "workspaces" => tasks::workspaces(),
        "loops" => tasks::loops(),
        "loop" => tasks::show_loop(),
        "result" => tasks::result(),
        "label" => tasks::label(),
        "table" => tasks::table(),
        "issue" => tasks::issue(),
        "attr" => tasks::attr(),
        "expect" => tasks::expect(),
        "follow" => tasks::follow(),
        "unfollow" => tasks::unfollow(),
        "following" => tasks::following(),
        "later" => tasks::later(),
        "pause" | "unpause" => tasks::pause(&command),
        "browser" => tasks::browser(),
        "slack" => tasks::slack(),
        "mcp" => tasks::mcp(),
        "linear" => tasks::linear(),
        "notify" => tasks::notify(),
        "watch" if matches!(first, Some("list" | "stop")) || flag("file").is_some() => tasks::watch(),
        "watch" if tasks::target_session().is_some() => tasks::watch(),
        "server" => servers::server(),
        "heavy" => heavy::heavy(),
        "schedule" => tasks::schedule(),
        "remind" => tasks::remind(),
        "usage" => tasks::usage_command(),
        "mesh" => tasks::mesh(),
        "machines" => tasks::machines(),
        "login" => tasks::login(),
        "open-terminal" => tasks::open_terminal(),
        "video" => tasks::video(),
        _ => usage(),
    }
}
