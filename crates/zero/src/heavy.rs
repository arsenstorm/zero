//! `zero heavy -- command`: a heavy command (a build, a test suite, a browser's tests) run in its turn, one heavy run at
//! a time on this machine (zerod's heavy.rs). It waits for its place to come up, saying why on stderr, then runs the
//! command as its own child and exits with its code; its place goes with its connection to zerod, at its end or a
//! kill. zerod restarting doesn't free it: a waiting run comes back to the line, a running one to its front.
//! `zero heavy` alone: the line.

use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::tasks::target_session;
use crate::wire::{Zerod, env};
use crate::{positional, wire};

/// Set for the command it runs: a `zero heavy` inside one runs at once, as part of it.
const INSIDE: &str = "ZERO_HEAVY";
const POLL: Duration = Duration::from_secs(2);
/// How long zerod has to come back after its link went (a restart) before the command runs without a place.
const BACK_WITHIN: Duration = Duration::from_secs(60);
/// Between tries to come back: a waiting run leaves the running one time to come back first, at the front.
const WAITING_PAUSE: Duration = Duration::from_secs(5);
const RUNNING_PAUSE: Duration = Duration::from_secs(1);
/// A waiting run back first, and first in line: how long it leaves the running one (trying every RUNNING_PAUSE) to
/// come back ahead of it before it asks again.
const SETTLE: Duration = Duration::from_secs(3);

pub fn heavy() -> ! {
    let command = positional();
    if command.is_empty() {
        print_line(&wire::zerod("heavyQueue", json!({})));
        std::process::exit(0)
    }
    let ask = json!({"session": target_session(), "command": command.join(" ")});
    let mut said = Value::Null;
    // No zerod, or one that doesn't know heavy (an older one): the command runs, as without Zero.
    let held = match env(INSIDE) {
        Some(_) => None,
        None => match turn(&ask, &mut said) {
            Turn::Go(zerod) => Some(zerod),
            Turn::Gone => back(&ask, &mut said, false),
            Turn::Absent | Turn::Refused => None,
        },
    };
    let child = Command::new(&command[0]).args(&command[1..]).env(INSIDE, "1").spawn();
    if let Some(zerod) = held {
        let mut running = ask.clone();
        running["running"] = json!(true);
        std::thread::spawn(move || hold(zerod, &running));
    }
    let code = match child.and_then(|mut child| child.wait()) {
        Ok(status) => status.code().unwrap_or_else(|| 128 + signal(&status)),
        Err(error) => {
            eprintln!("zero: {}: {error}", command[0]);
            127
        }
    };
    std::process::exit(code)
}

enum Turn {
    /// Its turn: the link holds its place while the command runs.
    Go(Zerod),
    /// No zerod to link to.
    Absent,
    /// The link went while it waited (zerod restarted).
    Gone,
    /// zerod refused (an older one).
    Refused,
}

/// Waits for its turn on a new link.
fn turn(ask: &Value, said: &mut Value) -> Turn {
    let Ok(socket) = wire::Socket::connect(&wire::daemon_socket()) else { return Turn::Absent };
    wait_on(Zerod::from(socket), ask, said)
}

/// Waits for its turn on `zerod`, saying why on stderr each time its place changes.
fn wait_on(mut zerod: Zerod, ask: &Value, said: &mut Value) -> Turn {
    loop {
        match zerod.try_call("heavy", ask.clone()) {
            Ok(turn) if turn["go"] == true => return Turn::Go(zerod),
            Ok(turn) => {
                if turn["ahead"] != *said {
                    eprintln!("zero: {}", turn["words"].as_str().unwrap_or("waiting for another heavy run to end"));
                    *said = turn["ahead"].clone();
                }
                std::thread::sleep(POLL);
            }
            Err(error) if lost(&error) => return Turn::Gone,
            Err(_) => return Turn::Refused,
        }
    }
}

/// zerod went (a restart): its place again, if it comes back within BACK_WITHIN. A waiting run that finds itself
/// first leaves the running one SETTLE to come back ahead of it, then waits its turn again on the same link.
fn back(ask: &Value, said: &mut Value, running: bool) -> Option<Zerod> {
    let since = Instant::now();
    while since.elapsed() < BACK_WITHIN {
        std::thread::sleep(if running { RUNNING_PAUSE } else { WAITING_PAUSE });
        let came = match turn(ask, said) {
            Turn::Go(zerod) if !running => {
                std::thread::sleep(SETTLE);
                wait_on(zerod, ask, said)
            }
            other => other,
        };
        match came {
            Turn::Go(zerod) => return Some(zerod),
            Turn::Refused => return None,
            Turn::Absent | Turn::Gone => {}
        }
    }
    None
}

/// While the command runs: keeps its place, and after a restart takes it back at the front (`running`), so a run
/// that waited doesn't start beside it.
fn hold(mut zerod: Zerod, running: &Value) {
    loop {
        std::thread::sleep(POLL);
        if let Err(error) = zerod.try_call("heavy", running.clone())
            && lost(&error)
        {
            match back(running, &mut Value::Null, true) {
                Some(again) => zerod = again,
                None => return,
            }
        }
    }
}

/// The link went, rather than zerod refusing (wire.rs's words).
fn lost(error: &str) -> bool {
    error.starts_with("zerod closed") || error.starts_with("Couldn't write")
}

#[cfg(unix)]
fn signal(status: &std::process::ExitStatus) -> i32 {
    std::os::unix::process::ExitStatusExt::signal(status).unwrap_or(0)
}

#[cfg(not(unix))]
fn signal(_: &std::process::ExitStatus) -> i32 {
    0
}

fn print_line(line: &Value) {
    let runs = line.as_array().cloned().unwrap_or_default();
    if runs.is_empty() {
        println!("No heavy run on this machine.");
    }
    for (place, run) in runs.iter().enumerate() {
        let state = if place == 0 { "runs" } else { "waits" };
        let task = run["task"].as_str().map(|t| format!(" (task {t})")).unwrap_or_default();
        let minutes = run["seconds"].as_u64().unwrap_or(0) / 60;
        println!("{}. {state}, {minutes} min: {}{task}", place + 1, run["command"].as_str().unwrap_or(""));
    }
}
