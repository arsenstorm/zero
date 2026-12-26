#![recursion_limit = "256"]
//! zerod's integration tests, one program: each file a module, run in parallel. One program, not one per file: each
//! freshly built test program costs seconds to start the first time (macOS checks it), and cargo runs them one after
//! another, so 46 of them spent minutes before any test ran.
//!
//! On Windows only the modules without `cfg(unix)` build: the rest still speak Unix sockets, shells and signals, and come
//! over one by one (build-dev/web/plan-windows.md, (a2)).

#[cfg(unix)]
mod account;
#[cfg(unix)]
mod adopt;
#[cfg(unix)]
mod adopted_servers;
#[cfg(unix)]
mod agents_socket;
#[cfg(unix)]
mod alerts;
#[cfg(unix)]
mod answers;
#[cfg(unix)]
mod ask_links;
#[cfg(target_os = "macos")]
mod askpass;
#[cfg(unix)]
mod attributes;
#[cfg(unix)]
mod auto_follow;
#[cfg(unix)]
mod big_history;
#[cfg(unix)]
mod board;
#[cfg(unix)]
mod bridge;
#[cfg(unix)]
mod browser;
#[cfg(unix)]
mod browser_grants;
#[cfg(unix)]
mod budget;
#[cfg(unix)]
mod build_cache;
#[cfg(unix)]
mod bwrap;
#[cfg(unix)]
mod cgroup;
#[cfg(unix)]
mod claude;
#[cfg(unix)]
mod claude_login;
#[cfg(unix)]
mod cli;
#[cfg(unix)]
mod codex;
#[cfg(unix)]
mod codex_login;
#[cfg(unix)]
mod common;
/// On Windows, only the program's own temporary folder (`ipc`, `windows`): the rest of `common` speaks Unix.
#[cfg(not(unix))]
mod common {
    pub mod temp;
}
#[cfg(unix)]
mod compact;
#[cfg(unix)]
mod compare;
#[cfg(unix)]
mod coordination;
#[cfg(unix)]
mod cross_machine;
#[cfg(unix)]
mod desktop;
#[cfg(unix)]
mod device_ops;
#[cfg(unix)]
mod device_state;
#[cfg(unix)]
mod devices;
#[cfg(unix)]
mod direct_path;
#[cfg(unix)]
mod e2e;
#[cfg(unix)]
mod endings;
#[cfg(unix)]
mod events;
#[cfg(unix)]
mod exits_at_start;
#[cfg(unix)]
mod extension;
#[cfg(unix)]
mod federation;
#[cfg(unix)]
mod files;
#[cfg(unix)]
mod firefox;
#[cfg(unix)]
mod following;
#[cfg(unix)]
mod git;
#[cfg(unix)]
mod graceful;
#[cfg(unix)]
mod health;
#[cfg(unix)]
mod heavy;
#[cfg(unix)]
mod held_messages;
#[cfg(unix)]
mod images;
#[cfg(unix)]
mod inbox;
#[cfg(unix)]
mod integrations;
mod ipc;
#[cfg(unix)]
mod later;
#[cfg(unix)]
mod launchd;
#[cfg(unix)]
mod leads;
#[cfg(unix)]
mod left;
#[cfg(unix)]
mod lifecycle;
#[cfg(unix)]
mod linux;
#[cfg(unix)]
mod local_names;
#[cfg(unix)]
mod login;
#[cfg(unix)]
mod loops;
#[cfg(unix)]
mod mcp;
#[cfg(unix)]
mod mcp_auth;
#[cfg(unix)]
mod mcp_lazy;
#[cfg(unix)]
mod mcp_servers;
#[cfg(unix)]
mod mcp_shared;
#[cfg(unix)]
mod memory;
#[cfg(unix)]
mod mesh_audit;
#[cfg(unix)]
mod mesh_bound;
#[cfg(unix)]
mod mesh_config;
#[cfg(unix)]
mod mesh_harness;
#[cfg(unix)]
mod mesh_home;
#[cfg(unix)]
mod mesh_identity;
#[cfg(unix)]
mod mesh_invariants;
#[cfg(unix)]
mod mesh_link;
#[cfg(unix)]
mod mesh_log;
#[cfg(unix)]
mod mesh_machines;
#[cfg(unix)]
mod mesh_node;
#[cfg(unix)]
mod mesh_pair;
#[cfg(unix)]
mod mesh_phones;
#[cfg(unix)]
mod mesh_projection;
#[cfg(unix)]
mod mesh_rotate;
#[cfg(unix)]
mod mesh_seal;
#[cfg(unix)]
mod mesh_store;
#[cfg(unix)]
mod mesh_transport;
#[cfg(unix)]
mod mesh_vectors;
#[cfg(unix)]
mod mesh_versions;
#[cfg(unix)]
mod mesh_wired;
#[cfg(unix)]
mod mirror;
#[cfg(unix)]
mod moving;
#[cfg(unix)]
mod naming;
#[cfg(unix)]
mod new_folder;
#[cfg(unix)]
mod noise;
#[cfg(unix)]
mod one_at_a_time;
#[cfg(unix)]
mod opencode;
#[cfg(unix)]
mod pads;
#[cfg(unix)]
mod paging;
#[cfg(unix)]
mod parked;
#[cfg(unix)]
mod parking;
#[cfg(unix)]
mod pause;
#[cfg(unix)]
mod peers;
#[cfg(unix)]
mod perf;
#[cfg(unix)]
mod process;
#[cfg(unix)]
mod remote;
#[cfg(unix)]
mod replies;
#[cfg(unix)]
mod restart;
#[cfg(unix)]
mod rewind;
mod run_rules;
#[cfg(unix)]
mod schedules;
#[cfg(unix)]
mod scripts;
mod seatbelt;
#[cfg(unix)]
mod self_check;
#[cfg(unix)]
mod server;
#[cfg(unix)]
mod servers;
#[cfg(unix)]
mod session;
#[cfg(unix)]
mod settled;
#[cfg(unix)]
mod shared_account;
#[cfg(unix)]
mod shared_devices;
#[cfg(unix)]
mod shared_lease;
#[cfg(unix)]
mod shared_signins;
#[cfg(unix)]
mod shared_state;
#[cfg(unix)]
mod signins;
#[cfg(unix)]
mod snapshots;
#[cfg(unix)]
mod standalone;
#[cfg(unix)]
mod start_permissions;
#[cfg(unix)]
mod storage;
#[cfg(unix)]
mod stuck;
#[cfg(unix)]
mod switching;
#[cfg(unix)]
mod tables;
#[cfg(unix)]
mod task_urls;
#[cfg(unix)]
mod temp_folders;
#[cfg(unix)]
#[cfg(feature = "standalone")]
mod terminal;
#[cfg(unix)]
mod terminals;
#[cfg(unix)]
mod timing;
#[cfg(unix)]
mod told_permissions;
#[cfg(unix)]
mod tunnel;
#[cfg(unix)]
mod uses;
#[cfg(unix)]
mod watches;
mod windows;
#[cfg(unix)]
mod wire;
#[cfg(unix)]
mod worker_asks;
#[cfg(unix)]
mod workspaces;
#[cfg(unix)]
mod zero_browser;
