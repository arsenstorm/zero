//! `zerod [--home DIR] [--socket PATH] [--cli-socket PATH] [--asks FILE]`: Zero's daemon. Sessions
//! live in ~/.zero/zerod and clients connect to ~/.zero/zerod.sock; the inbox keeps its log in asks.jsonl and serves the
//! `zero` CLI on zero.sock, both next to the home (so a test's home keeps them its own). One daemon per socket: a second
//! one finds the first answering and leaves.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use zerod::eprintln;
use zerod::inbox::Runtime;

/// Descriptors up to the hard limit (macOS takes no more than OPEN_MAX): started by the app, zerod has its 256, and
/// two pipes an agent, their transcripts and every client's connection ran it out, failing accepts and spawns.
#[cfg(unix)]
fn more_descriptors() {
    const OPEN_MAX: u64 = 10240;
    let mut limits = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // Safety: both read or write the rlimit they're given.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limits) == 0 {
            limits.rlim_cur = limits.rlim_cur.max(limits.rlim_max.min(OPEN_MAX));
            libc::setrlimit(libc::RLIMIT_NOFILE, &limits);
        }
    }
}

#[tokio::main]
async fn main() {
    // `zerod sandbox …` and `zerod landlock …`: a task's command started in its view on Linux (bwrap.rs), before
    // anything below changes the process (its session, above all).
    #[cfg(unix)]
    match std::env::args().nth(1).as_deref() {
        Some("sandbox") => zerod::bwrap::sandbox(std::env::args().skip(2).collect()),
        Some("landlock") => zerod::bwrap::landlock(std::env::args().skip(2).collect()),
        // A run's SUDO_ASKPASS (runs.rs): the user's password from the run's card, for sudo.
        Some("askpass") => std::process::exit(zerod::runs::askpass()),
        _ => {}
    }
    // Windows sets no HOME: the user's profile is it, for zerod's ~ and every agent's (Git Bash would set the same).
    #[cfg(windows)]
    if std::env::var_os("HOME").is_none_or(|home| home.is_empty())
        && let Some(profile) = std::env::var_os("USERPROFILE")
    {
        // Safety: Windows' environment calls take a lock of their own, and nothing reads it yet.
        unsafe { std::env::set_var("HOME", profile) };
    }
    // A session of its own, so the app that started it quitting (or the terminal it ran in closing) doesn't end it.
    // From a shell it is already a group leader and this fails, harmlessly.
    #[cfg(unix)]
    {
        // Safety: setsid only changes this process's session.
        unsafe { libc::setsid() };
        more_descriptors();
    }
    // An isolated zerod's Keychain calls fail rather than show the user a dialog (it keeps no items; this is for any
    // missed). A Claude login is read through /usr/bin/security, which its item trusts (vault::claude_item).
    if zerod::own::isolated() {
        zerod::vault::no_prompts();
    }
    // Zero Dev's zerod and the standalone keep to a folder of their own, so nothing of the user's Zero is shared.
    let zero = zerod::own::zero_home();
    let mut args = std::env::args().skip(1).peekable();
    // `zerod git-sign <ssh-keygen's arguments>`: an agent's commit signed by the linked machine with the key (git.rs).
    if args.next_if_eq("git-sign").is_some() {
        std::process::exit(zerod::git::sign_command(&args.collect::<Vec<_>>()));
    }
    // `zerod serve [--port N] [--web DIR] [--fake-agent]`: the web UI and its bridge too (web.rs).
    let serve = zerod::own::STANDALONE && args.next_if_eq("serve").is_some();
    // `zerod mcp`: the MCP server on stdio, for an agent, talking to the running zerod.
    let mcp = args.next_if_eq("mcp").is_some();
    // `zerod restart`: the running zerod's graceful restart, and what it didn't carry over (carried.rs).
    let restart = args.next_if_eq("restart").is_some();
    // Started by Chrome as Zero for Chrome's native host (its origin first, then Chrome's own arguments), or by Firefox
    // (the host manifest's path, then the extension's id).
    if args.peek().is_some_and(|a| a.starts_with("chrome-extension://") || a.ends_with(&format!("/{}.json", zerod::browser::HOST))) {
        zerod::browser::host(tokio::io::stdin(), tokio::io::stdout(), zero.join("zerod.sock")).await;
        // Out at once: the runtime would otherwise wait on its blocking read of Chrome's stdin, which Chrome keeps open.
        std::process::exit(0);
    }
    // `zerod mcp lazy <command> <args…>`: standing in for an MCP server until it's first used (mcp_lazy.rs).
    if mcp && args.next_if_eq("lazy").is_some() {
        let Some(command) = args.next() else { return eprintln!("usage: zerod mcp lazy <command> [args…]") };
        return zerod::mcp_lazy::serve(command, args.collect()).await;
    }
    // Started by launchd as the LaunchAgent (launchd.rs): no one reads its output, so it goes to the log.
    let launchd = args.next_if_eq("--launchd").is_some();
    let args = Args::parse(args, &zero, serve);
    // The user's own: on ~/.zero/zerod, with HOME the account's (a copy run under another HOME is a check's).
    let own = args.home == zero.join("zerod") && zero.parent().is_some_and(zerod::vault::accounts_home);
    if mcp {
        return zerod::mcp::serve(&args.socket).await;
    }
    if restart {
        #[cfg(unix)]
        std::process::exit(zerod::carried::restart(&args.socket).await);
        #[cfg(not(unix))]
        return eprintln!("zerod restart: a graceful restart is for macOS and Linux");
    }
    if launchd {
        log_to(&args.beside.join("zerod.log"));
    }
    // launchd's is started as the one before leaves for it, and waits for its home; so does the new build a zerod
    // became (process::replace_self): on a busy machine, for a moment after the exec, its socket still answered and
    // its lock was still held. Any other leaves at once.
    let replaced = std::env::var(zerod::process::REPLACED).is_ok_and(|pid| pid == std::process::id().to_string());
    let waited = if launchd || replaced { lock_within(&args.home, Duration::from_secs(10)).await } else { None };
    if !replaced && zerod::ipc::connect(&args.socket).await.is_ok() {
        eprintln!("{}", zerod::own::already_running(&args.socket, args.home.parent().unwrap_or(&args.home)));
        return;
    }
    let Some(_lock) = waited.or_else(|| lock(&args.home)) else {
        eprintln!("zerod: another zerod has {}", args.home.display());
        return;
    };
    zerod::self_check::at_start(&args.home);
    // The login shell's PATH (zsh -lic: the user's whole .zshrc, ~0.5 s) read now, not by the first `settings` call.
    tokio::task::spawn_blocking(|| zerod::adapter::login_path().len());
    // Under the agents' profile (seatbelt.rs), zerod's agents speak to it on a socket of their own, as their task (F1).
    // On Linux in a folder of their own, which a task's view shows: a socket's file bound alone would keep the one
    // before a restart made it anew.
    let agents = zerod::seatbelt::on().then(|| match cfg!(target_os = "linux") {
        true => args.socket.with_file_name("agents").join("agents.sock"),
        false => args.socket.with_file_name("agents.sock"),
    });
    if let Some(folder) = agents.as_ref().and_then(|a| a.parent()) {
        let _ = std::fs::create_dir_all(folder);
    }
    if zerod::own::isolated() {
        let theirs = agents.as_deref().unwrap_or(&args.socket);
        // And ask on one of their own (asks.sock), which answers a task only: their profile refuses zero.sock too.
        let asks = agents.as_ref().map(|agents| agents.with_file_name("asks.sock"));
        zerod::own::set_sockets(asks.as_deref().unwrap_or(&args.cli_socket), theirs);
        if agents.is_some() {
            zerod::own::set_own_sockets(&[&args.socket, &args.cli_socket]);
        }
        // Its Claude agents' Zero tools from this binary on this socket, never the plugin's (the user's Zero's).
        let exe = std::env::current_exe().and_then(|exe| exe.canonicalize()).unwrap_or_default();
        match zerod::own::tools_in(&args.beside, &exe, theirs) {
            Ok(tools) => zerod::own::set_tools(tools),
            Err(error) => eprintln!("zerod: couldn't write its agents' plugin folder: {error}"),
        }
    }
    // Before any task starts: its profile holds the folder's place (seatbelt.rs).
    zerod::device_ops::move_uploads(&args.beside);
    // The standalone's Claude agents call the `zero` built from source in `bin` beside it (own::agent_env).
    if zerod::own::STANDALONE {
        // Beside its own file, not a link's (macOS names the program by the path it was started as).
        let exe = std::env::current_exe().and_then(|exe| exe.canonicalize()).map(zerod::sys::plain);
        let bin = exe.ok().and_then(|exe| Some(exe.parent()?.join("bin"))).unwrap_or_default();
        if !bin.join(if cfg!(windows) { "zero.exe" } else { "zero" }).is_file() {
            eprintln!("zerod: no zero built from source in {}: its agents' `zero` refuses", bin.display())
        }
        match zerod::own::agent_env(&args.beside, &bin) {
            Ok(file) => zerod::own::set_agent_env(&file),
            Err(error) => eprintln!("zerod: couldn't write its agents' environment: {error}"),
        }
    }
    // From here this zerod runs its Claude tasks under profiles, set up or not: one it can't write is a refusal to
    // start the task, never a start with no limits (seatbelt::under).
    if zerod::seatbelt::on() {
        zerod::seatbelt::arm()
    }
    let daemon = open_daemon(&args);
    // A standalone with nothing to hold a task in (off macOS, or with the profile switched off): it says so, and
    // starts tasks at Full access only, never one that reads as limited and isn't (Daemon::unheld). Its checks' agent
    // is a stand-in that runs nothing, and starts as before.
    if zerod::own::STANDALONE && !zerod::seatbelt::on() && !daemon.fake() {
        eprintln!("zerod: no sandbox on this machine: tasks start at Full access only");
        daemon.has_no_sandbox()
    }
    let inbox = open_inbox(&daemon, &args);
    keep_liveness(&inbox);
    // The CLI's socket answers a task's `zero` as that task, by who the kernel says its peer is; a peer inside no
    // task is the user's own process. Profiled agents get asks.sock, which answers a task only.
    let peer: zerod::cli::Peer = {
        let daemon = daemon.clone();
        Arc::new(move |token| daemon.task_of(token))
    };
    let asks = agents.as_ref().map(|agents| (agents.with_file_name("asks.sock"), true));
    for (socket, tasks_only) in [(args.cli_socket.clone(), false)].into_iter().chain(asks) {
        let (cli, peer) = (inbox.clone(), peer.clone());
        tokio::spawn(async move {
            if let Err(error) = zerod::cli::serve_for(cli, socket.clone(), peer, tasks_only).await {
                eprintln!("zerod: the CLI socket {} stopped: {error}", socket.display())
            }
        });
    }
    let terminate = zerod::sys::terminated();
    tokio::pin!(terminate);
    eprintln!("zerod: {} sessions, listening on {}", daemon.list().len(), args.socket.display());
    let zerod = zerod_for(&args, &daemon, inbox, own);
    // Started only now Zero's MCP sign-ins are read (zerod_for): a task started before was given its servers without
    // their tokens. After a restart, the turns it paused carry on; and parked tasks with words that may go, which
    // nothing woke for them before (a hold that went with that zerod). Workers a zerod that went down cut short mid-turn:
    // their leads told.
    daemon.carry_on();
    daemon.report_cut_short();
    daemon.deliver_stranded();
    // What the zerod before recorded as live, checked once this one has had a moment to bind its sockets and follow
    // what it carried over. ponytail: a fixed 2 s; listeners bound later than that are reported opened again.
    {
        let up = zerod.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if let Some(checked) = zerod::carried::check(&up.daemon, &up.inbox) {
                eprintln!("zerod: the restart's check: {checked}");
            }
        });
    }
    tokio::spawn(zerod::server::archive_completed(zerod.clone()));
    tokio::spawn(zerod::uses::follow(daemon.clone()));
    tokio::spawn(zerod::left::follow(daemon.clone()));
    tokio::spawn(zerod::budget::follow(zerod.clone(), own));
    // The tunnel's direct path, for the user's own zerod only, the standalone's too (a test's or Zero Dev's would take
    // its port). Devices on the LAN or the tailnet reach it without the relay; macOS's firewall may ask once.
    // The standalone's tunnel runs only with `--relay` (serve_remote): its direct path with it, as the same switch.
    let tunnel_runs = !zerod::own::STANDALONE || args.web.as_ref().is_some_and(|web| web.relay.is_some());
    if own && zerod::own::direct_path() && tunnel_runs {
        let listening = zerod.clone();
        tokio::spawn(async move {
            // Tried again until it binds: in a graceful restart the zerod before may hold the port a moment longer.
            let mut said = false;
            while let Err(error) = zerod::tunnel::listen(listening.clone(), &format!("[::]:{}", zerod::tunnel::PORT)).await {
                if !std::mem::replace(&mut said, true) {
                    eprintln!("zerod: the devices' direct path can't listen yet: {error}")
                }
                tokio::time::sleep(std::time::Duration::from_secs(5)).await
            }
        });
    }
    // zero.test (local_names.rs), for the user's own zerod only, the standalone's too: a test's or Zero Dev's would take
    // its ports. A port still held (by the zerod before, in a graceful restart) is tried again; names are never a reason
    // to stop.
    if own && zerod::own::direct_path() {
        let named = zerod.clone();
        tokio::spawn(async move {
            use zerod::local_names::{DNS_PORT, TLS_PORT, dns, https, probe_plain, refresh, resolves};
            let at = |port: u16| std::net::SocketAddr::from(([127, 0, 0, 1], port));
            let (mut answering, mut serving) = (false, false);
            // Every 10 s: the ports if not yet held, whether the setup is done, and the linked machines' servers.
            loop {
                answering = answering || dns(&named, at(DNS_PORT)).await.is_ok();
                serving = serving || https(&named, at(TLS_PORT)).await.is_ok();
                let names = &named.daemon.names;
                names.noted(answering && serving && resolves(), serving && probe_plain(names).await);
                refresh(&named).await;
                tokio::time::sleep(std::time::Duration::from_secs(10)).await
            }
        });
    }
    let (named, notices) = (daemon.clone(), zerod.notices.clone());
    // The turns from before Zero counted them, from the transcripts: once, in the background (they're gigabytes).
    let counting = daemon.clone();
    tokio::task::spawn_blocking(move || {
        let home = counting.home().to_path_buf();
        counting.signins.count_earlier_turns(&[home.join("sessions"), home.join("archive")])
    });
    // Zero writes to the Keychain (MCP servers' sign-ins shared between Claude folders) only as the real zerod.
    // A zerod with no Keychain to use keeps sign-ins' values in its own file instead (signins::VALUES).
    if !daemon.signins.values_in_file() {
        daemon.signins.set_store(std::sync::Arc::new(zerod::mcp_servers::keychain_write));
    }
    tokio::spawn(zerod::server::follow_usage(daemon.clone(), notices.clone()));
    tokio::spawn(zerod::lease::run(zerod.clone()));
    tokio::spawn(async move { zerod::server::name_accounts(&named, &notices).await });
    let mesh = zerod.mesh.clone();
    if zerod::own::isolated() {
        let zerod = zerod.clone();
        tokio::spawn(async move {
            loop {
                zerod::join::sweep(&zerod, zerod::now());
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            }
        });
    }
    if let Some(web) = &args.web {
        serve_web(zerod.clone(), web, &args).await;
    }
    if let Some(agents) = agents {
        let zerod = zerod.clone();
        tokio::spawn(async move {
            if let Err(error) = zerod::server::serve_agents(zerod, agents).await {
                eprintln!("zerod: couldn't serve the agents' socket: {error}");
            }
        });
    }
    tokio::select! {
        served = zerod::server::serve(zerod, args.socket.clone()) => if let Err(error) = served { eprintln!("zerod: {error}"); std::process::exit(1) },
        _ = &mut terminate => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    // The agents end with the daemon, by their process groups: an input that closes ends no turn under way.
    daemon.stop_agents();
    // Before the home goes (with `_lock`) to the zerod after this one: its node opens the folder as this one left it.
    mesh.stop();
    let _ = std::fs::remove_file(&args.socket);
}

/// The sessions in `home`, the processes a restart handed over taken over; zerod ends if they can't be read.
fn open_daemon(args: &Args) -> Arc<zerod::daemon::Daemon> {
    let home = &args.home;
    zerod::stuck::open(home);
    // The standalone's checks: every task's agent is the fake (fake_agent.rs), never a provider's CLI.
    let fake = args.web.as_ref().is_some_and(|w| w.fake_agent);
    let runtime = match fake {
        true => zerod::fake_agent::runtime(args.cli_socket.clone(), Duration::from_millis(40)),
        false => zerod::daemon::real_runtime(),
    };
    let daemon = match zerod::daemon::Daemon::open(home, runtime) {
        Ok(daemon) => daemon,
        Err(error) => {
            eprintln!("zerod: can't open {}: {error}", home.display());
            std::process::exit(1);
        }
    };
    // After a restart: the turns it paused carry on. Their processes started with the window the settings give, as
    // each process taken over records it (Daemon::compact_window_changed).
    zerod::adapter::set_compact_window(zerod::server::Settings::load(home).compact_window());
    daemon.take_over();
    if fake {
        // The fake's tasks get folders beside its home, no name from a model, and Claude's models from the fake.
        daemon.place(&args.beside);
        daemon.plays_fake();
        return daemon;
    }
    // Every task's turns end on Zero's ending, whichever agent runs it: one that doesn't is sent back once.
    daemon.require_endings();
    daemon.name_tasks();
    daemon
}

/// The inbox with every runtime its agents run in, and the bridge from tasks to it.
fn open_inbox(daemon: &Arc<zerod::daemon::Daemon>, args: &Args) -> Arc<zerod::inbox::Inbox> {
    let runtimes: Vec<Arc<dyn Runtime>> = vec![Arc::new(zerod::daemon::Sessions::of(daemon))];
    let inbox = zerod::inbox::Inbox::open(Some(args.asks_log.clone()), runtimes);
    // Runs' sudo asks through this binary, by the path it was started from (an install replaces the file there). On a
    // Mac only: elsewhere no signature says the asker is this program, and sudo fails as before.
    #[cfg(target_os = "macos")]
    if let Ok(exe) = std::env::current_exe() {
        inbox.askpass_via(exe, std::path::absolute(&args.socket).unwrap_or(args.socket.clone()));
    }
    let settings = zerod::server::Settings::load(&args.home);
    settings.apply(&inbox);
    settings.apply_git(&args.home);
    zerod::git::hold_now();
    zerod::bridge::Bridge::start(daemon.clone(), inbox.clone());
    zerod::mcp_auth::start(daemon.clone(), inbox.clone());
    zerod::recap::start(daemon.clone(), inbox.clone());
    zerod::server::apply_mcp_asks(daemon, &inbox);
    zerod::server::hold_while_blocked(daemon, &inbox);
    zerod::server::offer_models(daemon, &inbox);
    zerod::server::warn_login_ends(daemon, &inbox);
    zerod::server::ask_codex_hook_trust(daemon, &inbox);
    zerod::server::know_what_wakes(daemon, &inbox);
    zerod::server::know_endings(daemon, &inbox);
    zerod::server::know_workers(daemon, &inbox);
    zerod::server::link_asks(daemon, &inbox);
    inbox
}

/// What a connection reaches, each part opened from where it's kept, and what follows on its own set going.
/// The user's own zerod (`own`, on ~/.zero/zerod) keeps the integrations' tokens in its Keychain item and makes the
/// app's own ops only for Zero.app; one on another home (a test's, a copy run by hand) has nothing of the user's to
/// keep from anyone: its tokens are in a file there, and its client is whoever started it.
fn zerod_for(args: &Args, daemon: &Arc<zerod::daemon::Daemon>, inbox: Arc<zerod::inbox::Inbox>, own: bool) -> zerod::server::Zerod {
    let (home, beside) = (&args.home, &args.beside);
    let (vault, mesh) = zerod::vault::for_home(home, own);
    // The standalone joins no network tonight: no mesh node, no relay.
    let mesh = Arc::new(if zerod::own::STANDALONE { Default::default() } else { zerod::mesh::home::Mesh::start(home, mesh) });
    let integrations = zerod::integrations::Integrations::open_in(home, Arc::new(zerod::integrations::Commands::default()), vault);
    // A connection's change goes into the shared state from the start, before any link (shared.rs).
    integrations.share_into(daemon.shared.clone());
    // Agents commit signed through the machine with their key, linked now or not (never unsigned: shared.rs).
    zerod::shared::apply_signer(&daemon.shared, &integrations);
    zerod::server::mcp_sign_ins(daemon, &integrations);
    zerod::server::review_runs(daemon, &inbox, &integrations);
    if cfg!(feature = "dev") && !zerod::own::STANDALONE {
        zerod::mesh::links::dev_relay(home, &integrations);
    }
    // The standalone has no app: the user acts through the browser (a device, web.rs), and nothing on its socket is them.
    let peers: zerod::server::Peers = match (zerod::own::STANDALONE, own) {
        (true, _) => Arc::new(|_| false),
        (false, true) => Arc::new(zerod::peer::is_zero_app),
        (false, false) => Arc::new(|_| true),
    };
    // Zero for Mac, by its signature, for the user's zerod, the standalone's too: its page pairs with a code it asks for.
    let mac_app: zerod::server::Peers = if own { Arc::new(zerod::peer::is_mac_app) } else { Arc::new(|_| true) };
    let pads = Arc::new(zerod::pads::Pads::open(&beside.join("scratchpads")));
    let later = Arc::new(zerod::later::Later::open(&beside.join("later")));
    let loops = Arc::new(zerod::loops::Loops::open(&beside.join("loops")));
    let following = zerod::following::Following::open(home, Arc::new(zerod::integrations::Commands::default()), integrations.clone());
    daemon.set_following(following.clone());
    let browsers = open_browsers(home);
    browsers.follow(daemon.clone(), inbox.clone());
    // Who on its socket may attach as a browser (browser::gate_for), and in the standalone each task kept on its browser.
    zerod::browser::set_up(&browsers, zerod::own::STANDALONE, own, &integrations);
    let places = Arc::new(zerod::board::Places::default());
    tokio::spawn(places.clone().follow(home.clone()));
    // A change of the browsers is a notice, as a change of the devices is: a page reads the list then, never by a clock.
    let notices = tokio::sync::broadcast::channel(64).0;
    let told = notices.clone();
    browsers.on_change(Arc::new(move || _ = told.send("browsers")));
    let zerod = zerod::server::Zerod {
        daemon: daemon.clone(),
        inbox,
        integrations,
        pads,
        later,
        loops,
        following,
        browsers,
        desktop: Default::default(),
        places,
        notices,
        peers,
        browser_codes: Arc::new(zerod::web::BrowserCodes::new(mac_app)),
        mesh,
        terminals: Default::default(),
        heavy: Default::default(),
    };
    poll_following(zerod.clone());
    zerod
}

/// Where this zerod keeps its sessions and serves them, from its flags; the rest beside its home.
struct Args {
    home: PathBuf,
    socket: PathBuf,
    cli_socket: PathBuf,
    asks_log: PathBuf,
    /// The folder the home is in: the `zero` CLI's socket, the inbox's log, scratchpads, later and loops by default.
    beside: PathBuf,
    /// `zerod serve`: the web bridge's.
    web: Option<WebArgs>,
}

struct WebArgs {
    port: u16,
    /// The UI's files from a folder; none, the ones built in.
    folder: Option<PathBuf>,
    fake_agent: bool,
    /// Where the pairing code is also written (the checks read it there), owner-only.
    code_file: Option<PathBuf>,
    /// `--relay`: browsers elsewhere reach it through this relay (tunnel::start_remote); without it, no relay socket.
    relay: Option<String>,
}

impl Args {
    /// Every flag takes a value; anything else is a usage error.
    fn parse(mut args: impl Iterator<Item = String>, zero: &Path, serve: bool) -> Args {
        let (mut home, mut socket) = (zero.join("zerod"), zero.join("zerod.sock"));
        let (mut cli_socket, mut asks_log): (Option<PathBuf>, Option<PathBuf>) = (None, None);
        let mut web =
            serve.then_some(WebArgs { port: zerod::own::WEB_PORT, folder: None, fake_agent: false, code_file: None, relay: None });
        while let Some(arg) = args.next() {
            if let Some(web) = web.as_mut().filter(|_| arg == "--fake-agent") {
                web.fake_agent = true;
                continue;
            }
            match (arg.as_str(), args.next(), web.as_mut()) {
                ("--home", Some(value), _) => home = value.into(),
                ("--socket", Some(value), _) => socket = value.into(),
                ("--cli-socket", Some(value), _) => cli_socket = Some(value.into()),
                ("--asks", Some(value), _) => asks_log = Some(value.into()),
                ("--port", Some(value), Some(web)) if value.parse::<u16>().is_ok() => web.port = value.parse().unwrap(),
                ("--web", Some(value), Some(web)) => web.folder = Some(value.into()),
                ("--code-file", Some(value), Some(web)) => web.code_file = Some(value.into()),
                ("--relay", Some(value), Some(web)) => web.relay = Some(value),
                _ => {
                    eprintln!("usage: zerod [mcp] [--home DIR] [--socket PATH] [--cli-socket PATH] [--asks FILE]");
                    if zerod::own::STANDALONE {
                        eprintln!(
                            "       zerod serve [--port N] [--web DIR] [--fake-agent] [--code-file FILE] [--relay URL] [the flags above]"
                        );
                    }
                    std::process::exit(2);
                }
            }
        }
        // Absolute, as agents and the CLI are handed them in folders of their own.
        let absolute = |path: PathBuf| std::path::absolute(&path).unwrap_or(path);
        let (home, socket) = (absolute(home), absolute(socket));
        let beside = home.parent().map(PathBuf::from).unwrap_or_else(|| zero.to_path_buf());
        Args {
            cli_socket: absolute(cli_socket.unwrap_or_else(|| beside.join("zero.sock"))),
            asks_log: absolute(asks_log.unwrap_or_else(|| beside.join("asks.jsonl"))),
            home,
            socket,
            beside,
            web,
        }
    }
}

/// One daemon per home, however many start at once: two would serve the same inbox and deliver every answer twice.
/// The home's lock, held while it's kept; none, another zerod has it.
fn lock(home: &Path) -> Option<std::fs::File> {
    let file = std::fs::create_dir_all(home).and_then(|_| std::fs::File::create(home.join("zerod.lock"))).ok()?;
    file.try_lock().is_ok().then_some(file)
}

/// The home's lock once whoever holds it lets go, within `wait`.
async fn lock_within(home: &Path, wait: Duration) -> Option<std::fs::File> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        if let Some(file) = lock(home) {
            return Some(file);
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// stdout and stderr appended to `log`, as the app has them when it starts zerod.
fn log_to(log: &Path) {
    let _ = std::fs::create_dir_all(log.parent().unwrap_or(log));
    let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(log) else { return };
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // Safety: both descriptors are open; the file's own closes when it drops, the duplicates stay.
        unsafe {
            libc::dup2(file.as_raw_fd(), 1);
            libc::dup2(file.as_raw_fd(), 2);
        }
    }
    // Windows: the file's handle becomes the process's stdout and stderr, kept open for its life.
    #[cfg(windows)]
    {
        use std::os::windows::io::IntoRawHandle;
        use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
        let handle = file.into_raw_handle();
        // Safety: a handle this process owns, never closed.
        unsafe {
            SetStdHandle(STD_OUTPUT_HANDLE, handle);
            SetStdHandle(STD_ERROR_HANDLE, handle);
        }
    }
}

/// Which agents still run, for the bar's dots and for resuming one before a message: looked at every 5 seconds.
fn keep_liveness(inbox: &Arc<zerod::inbox::Inbox>) {
    let watched = Arc::downgrade(inbox);
    tokio::spawn(async move {
        while let Some(inbox) = watched.upgrade() {
            inbox.refresh_liveness().await;
            drop(inbox);
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
}

/// What tasks follow, polled every 5 seconds, each change told to its task: held a while for one between turns. What
/// only confirms a finished task's end is noted without waking it, and once all it follows has ended it stops.
fn poll_following(zerod: zerod::server::Zerod) {
    use zerod::following::Heard;
    tokio::spawn(async move {
        let (poller, polled) = (zerod.following.clone(), zerod.daemon.clone());
        // A follow's trouble starting or ending shows on its row in the app.
        let (mut changed, notices) = (poller.changed.subscribe(), zerod.notices.clone());
        tokio::spawn(async move {
            while let Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) = changed.recv().await {
                let _ = notices.send("following");
            }
        });
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let settled = std::sync::Mutex::new(vec![]);
            poller
                .tick(
                    |id| polled.exists(id),
                    |id| polled.summary(id).is_none_or(|c| c.status != zerod::model::Status::Working),
                    |id, words, heard| match heard {
                        Heard::Own | Heard::Trouble => polled.say_quietly(id, words),
                        Heard::Settled if polled.settle(id, words, || zerod.done(id)) => settled.lock().unwrap().push(id.to_string()),
                        Heard::Settled | Heard::News | Heard::Urgent => {
                            let told = if heard == Heard::Urgent { polled.notify_urgent(id, words) } else { polled.notify(id, words) };
                            if let Err(error) = told {
                                eprintln!("zerod: couldn't tell {id} what it follows changed: {error}")
                            }
                        }
                    },
                )
                .await;
            for id in settled.into_inner().unwrap() {
                if poller.finished(&id) {
                    poller.unfollow(&id, None);
                }
            }
        }
    });
}

/// The browsers tasks use: Chrome opened by a call that finds it closed (behind what the user's doing), Safari, and
/// Firefox Developer Edition under remote control with Zero's extension from the app's resources.
fn open_browsers(home: &Path) -> Arc<zerod::browser::Browsers> {
    let browsers = zerod::browser::Browsers::open(home);
    if let Some(zero_browser) = zerod::zero_browser::ZeroBrowser::bundled(home.join("zero-browser.log")) {
        browsers.set_zero_browser(zero_browser)
    }
    // Zero Dev's zerod has Zero Browser alone, the standalone none: neither opens or drives the user's Chrome, Firefox or
    // Safari. Nor does a zerod off macOS: it finds and opens them the Mac's way.
    if zerod::own::isolated() || !cfg!(target_os = "macos") {
        return browsers;
    }
    browsers.set_launcher(zerod::browser::Browsers::chrome());
    if let Ok(exe) = std::env::current_exe()
        && exe.starts_with("/Applications")
    {
        let _ = zerod::browser::install_firefox(&exe);
    }
    let firefox_extension =
        std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.parent()?.join("Resources/firefox"))).unwrap_or_default();
    browsers.set_safari(zerod::safari::Safari::new(Some(home.join("safari-session"))));
    browsers.set_firefox(zerod::firefox::Firefox::new(
        &format!("127.0.0.1:{}", zerod::firefox::PORT),
        firefox_extension,
        Some(zerod::firefox::Firefox::launcher()),
        Some(home.join("firefox-session")),
    ));
    browsers
}

/// The web UI and its bridge on 127.0.0.1 (web.rs), with a pairing code printed for the browser.
async fn serve_web(zerod: zerod::server::Zerod, web: &WebArgs, args: &Args) {
    if let Some(relay) = &web.relay {
        serve_remote(&zerod, relay).await
    }
    let listener = match zerod::ipc::tcp(&format!("127.0.0.1:{}", web.port)).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("zerod: can't listen on 127.0.0.1:{}: {error}", web.port);
            std::process::exit(1)
        }
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(web.port);
    // Where the user's Zero reads it, so its browser tools keep off this console too (browser::consoles).
    let args_zero_folder = args.home.parent().unwrap_or(&args.home).to_path_buf();
    if let Err(error) = std::fs::write(zerod::own::web_port_file(&args_zero_folder), port.to_string()) {
        eprintln!("zerod: couldn't note the port in {}: {error}", args.home.display())
    }
    let files = match &web.folder {
        Some(folder) => zerod::web::Files::Folder(folder.clone()),
        None => match zerod::web::published().filter(|_| zerod::own::STANDALONE) {
            Some(folder) => zerod::web::Files::Published(folder, zerod::web::BUILT),
            None => zerod::web::Files::Built(zerod::web::BUILT),
        },
    };
    // Tailscale may serve this page still (`serve --bg` outlives zerod): read as it is now, never changed here.
    let tailscale = zerod.clone();
    tokio::spawn(async move {
        let tailscale = &tailscale.integrations.tailscale;
        tailscale.note_in(zerod::own::web_tailnet_file(&args_zero_folder));
        tailscale.listening(port);
        tailscale.read().await;
    });
    let code = zerod::web::new_code();
    if let Some(file) = &web.code_file
        && let Err(error) = zerod::integrations::write_private(file, code.as_bytes())
    {
        eprintln!("zerod: couldn't write the code to {}: {error}", file.display())
    }
    let admit = zerod::web::code(&code, zerod::web::CODE_LIFE);
    let again = zerod::web::again(&args.socket, web.code_file.as_deref());
    println!("zerod: open http://{}:{port} and pair with code {} {}", zerod::web::NAME, &code[..3], &code[3..]);
    println!("zerod: the code works once, for 10 minutes. Home: {}", args.home.display());
    tokio::spawn(async move {
        if let Err(error) = zerod::web::serve(listener, Arc::new(zerod::web::Web { zerod, files, admit, again })).await {
            eprintln!("zerod: the web bridge stopped: {error}")
        }
    });
}

/// `--relay`: the tunnel on that relay, and a browser code printed as its pair link (remote.md). A relay the standalone may
/// not use stops it here.
async fn serve_remote(zerod: &zerod::server::Zerod, relay: &str) {
    // Its secrets unread, it serves on without a tunnel (no key to make one with that wouldn't be saved over them).
    if zerod.integrations.damaged().is_some() {
        return eprintln!("zerod: no tunnel on {relay} until the secrets are fixed");
    }
    if let Err(error) = zerod::tunnel::start_remote(zerod, relay) {
        eprintln!("zerod: {error}");
        std::process::exit(2)
    }
    let level = serde_json::json!({"level": "work", "kind": "browser"});
    match zerod::tunnel::op(zerod, "pairCode", level).await {
        Ok(code) => {
            let link = code["link"].as_str().unwrap_or("");
            println!("zerod: a browser elsewhere pairs with {link} (once, for 5 minutes)");
            if let Some(console) = zerod::tunnel::console_link(link) {
                println!("zerod: or opens {console}");
            }
        }
        Err(error) => eprintln!("zerod: no browser code: {error}"),
    }
}
