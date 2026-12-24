//! zerod: runs agent sessions (Codex first) and serves them to Zero's apps over a Unix socket.
//! docs/workspace.md has the layers; this crate is the runtime, adapter, core and host parts of them.

/// std's, each line begun with when (UTC), so a fault in zerod.log can be dated. Every module below has it in place of
/// std's; main.rs imports it.
#[macro_export]
macro_rules! eprintln {
    () => { ::std::eprintln!() };
    ($($arg:tt)*) => { ::std::eprintln!("{} {}", $crate::ask::Time::now().iso(), ::std::format_args!($($arg)*)) };
}

/// The unit tests' temporary files, in a folder of the test program's own (the integration tests' `temp.rs`).
#[cfg(test)]
#[path = "../tests/integration/common/temp.rs"]
mod test_temp;

pub mod about;
pub mod account;
pub mod acp;
pub mod adapter;
pub mod agent_files;
pub mod agent_models;
pub mod alerts;
pub mod ask;
pub mod board;
pub mod bridge;
pub mod browser;
pub mod budget;
pub mod build_cache;
#[cfg(unix)]
pub mod bwrap;
pub mod carried;
pub mod cgroup;
pub mod claude;
pub mod claude_login;
pub mod cli;
pub mod cli_sign_in;
pub mod codex;
pub mod codex_login;
pub mod core;
pub mod daemon;
pub mod desktop;
pub mod device_ops;
pub mod device_state;
pub mod devices;
pub mod fake_agent;
pub mod federation;
pub mod files;
pub mod firefox;
pub mod following;
pub mod git;
pub mod handoff;
pub mod heavy;
pub mod images;
pub mod inbox;
pub mod integrations;
pub mod ipc;
pub mod join;
pub mod later;
pub mod launchd;
pub mod lease;
pub mod left;
pub mod local_names;
pub mod loops;
pub mod mcp;
pub mod mcp_auth;
pub mod mcp_lazy;
pub mod mcp_servers;
pub mod memory;
pub mod mesh;
pub mod model;
pub mod moving;
pub mod naming;
pub mod noise;
pub mod open_in;
pub mod own;
pub mod pads;
pub mod peer;
pub mod process;
pub mod projects;
pub mod recap;
pub mod run_rules;
pub mod runs;
pub mod safari;
pub mod schedules;
pub mod seatbelt;
pub mod self_check;
pub mod server;
pub mod servers;
pub mod session;
pub mod shared;
pub mod signins;
pub mod snapshots;
pub mod storage;
pub mod stuck;
pub mod sys;
pub mod tailscale;
pub mod terminal;
pub mod tunnel;
pub mod urls;
pub mod uses;
pub mod vault;
pub mod watches;
pub mod web;
pub mod websocket;
pub mod workspaces;
pub mod zero_browser;

/// A caller's id for what it makes (so a page can draw it at once), already taken.
pub const ID_TAKEN: &str = "That id is taken";

/// A caller's id for a pad or a Later item: six of the alphabet zerod's own are made from.
pub fn short_id(id: &str) -> Result<(), String> {
    let ours = id.len() == 6 && id.bytes().all(|b| SHORT_ID.contains(&b));
    ours.then_some(()).ok_or_else(|| format!("Not an id zerod makes: six of {}", String::from_utf8_lossy(SHORT_ID)))
}

/// What pad and Later ids are made of: no 0, 1, l or o to misread.
pub const SHORT_ID: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// Now, in seconds since 1970.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Now, in milliseconds since 1970.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
