//! A zero-beta's Claude agents call the `zero` built from source beside it (its `bin`), never the installed one, which
//! the user's shell puts first on PATH (~/.local/bin) and which writes into ~/.zero. Claude Code runs CLAUDE_ENV_FILE
//! ahead of every Bash command, after the user's shell set-up: the file zero-beta gives it settles which `zero` runs.

use crate::common::temp_dir;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn program(path: &Path, says: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\necho {says}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `zero` as an agent's Bash command calls it: the installed one first on PATH, then the env file run, as Claude Code
/// does. What it printed, and whether it ran.
fn agents_zero(home: &Path, bin: &Path, shell: &str) -> (String, bool) {
    let installed = home.join("local-bin");
    program(&installed.join("zero"), "installed");
    let file = zerod::own::agent_env(&home.join("zero"), bin).unwrap();
    let output = std::process::Command::new(shell)
        .args(["-f", "-c", ". \"$CLAUDE_ENV_FILE\"; zero"])
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", installed.display()))
        .env("CLAUDE_ENV_FILE", &file)
        .output()
        .unwrap();
    (String::from_utf8_lossy(&output.stdout).trim().to_string(), output.status.success())
}

#[test]
fn a_beta_agent_calls_the_zero_built_beside_it() {
    for shell in ["/bin/zsh", "/bin/bash"] {
        let home = temp_dir(&format!("beta-agent-zero-{}", &shell[5..]));
        // A folder with a quote in its name stays one word.
        let bin = home.join("it's bin");
        program(&bin.join("zero"), "source");
        assert_eq!(agents_zero(&home, &bin, shell), ("source".into(), true), "{shell}");
    }
}

#[test]
fn without_one_its_agents_reach_no_zero() {
    let home = temp_dir("beta-agent-no-zero");
    let (said, ran) = agents_zero(&home, &home.join("bin"), "/bin/zsh");
    assert!(!ran && !said.contains("installed"), "refused, never the installed one: {said}");
}

/// In a standalone build, every session's environment names that file. Run in a program of its own (as
/// seatbelt::wired): the file is set once per program, and a Claude terminal's command is wrapped from then on.
#[cfg(feature = "standalone")]
#[test]
fn its_sessions_are_given_the_file() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "scripts::its_sessions_are_given_the_file_set", "--ignored", "--test-threads=1"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&output.stderr));
}

#[cfg(feature = "standalone")]
#[test]
#[ignore = "run by its_sessions_are_given_the_file, in a program of its own"]
fn its_sessions_are_given_the_file_set() {
    let home = temp_dir("beta-agent-env");
    let file = zerod::own::agent_env(&home.join("zero"), &home.join("bin")).unwrap();
    zerod::own::set_agent_env(&file);
    let env = zerod::process::environment([("CLAUDE_ENV_FILE".to_string(), "/elsewhere".to_string())].into_iter(), "s1");
    let given: Vec<_> = env.iter().filter(|(k, _)| k == "CLAUDE_ENV_FILE").map(|(_, v)| v.clone()).collect();
    assert_eq!(given.last(), Some(&file.to_string_lossy().to_string()), "the last one set wins: {given:?}");
}

#[cfg(target_os = "macos")]
/// `zero` as a Codex or OpenCode agent finds it: they don't read CLAUDE_ENV_FILE, so the file is run in the login shell
/// they start in, after the user's set-up (here a .zshrc putting the installed one first, as the user's does).
fn codex_agents_zero(home: &Path, bin: &Path) -> (String, bool) {
    let installed = home.join("local-bin");
    program(&installed.join("zero"), "installed");
    std::fs::write(home.join(".zshrc"), format!("export PATH='{}':\"$PATH\"\n", installed.display())).unwrap();
    let file = zerod::own::agent_env(&home.join("zero"), bin).unwrap();
    let argv = zerod::adapter::login_shell_with(Some(&file), &["sh", "-c", "zero"]);
    let output =
        std::process::Command::new(&argv[0]).args(&argv[1..]).env_clear().env("HOME", home).env("PATH", "/usr/bin:/bin").output().unwrap();
    (String::from_utf8_lossy(&output.stdout).trim().to_string(), output.status.success())
}

// macOS's login shell (zsh -lic) reads .zshrc, the set-up these stand in for; elsewhere it's the account's own shell.
#[cfg(target_os = "macos")]
#[test]
fn a_beta_codex_or_opencode_agent_calls_the_zero_built_beside_it() {
    let home = temp_dir("beta-codex-zero");
    let bin = home.join("it's bin");
    program(&bin.join("zero"), "source");
    assert_eq!(codex_agents_zero(&home, &bin), ("source".into(), true));
}

// macOS's login shell (zsh -lic) reads .zshrc, the set-up these stand in for; elsewhere it's the account's own shell.
#[cfg(target_os = "macos")]
#[test]
fn without_one_a_beta_codex_or_opencode_agent_reaches_no_zero() {
    let home = temp_dir("beta-codex-no-zero");
    let (said, ran) = codex_agents_zero(&home, &home.join("bin"));
    assert!(!ran && !said.contains("installed"), "refused, never the installed one: {said}");
}

/// scripts/install-zerod.sh in a HOME of its own: the builds go into ~/.local/share/zero as `zerod` and `bin/zero`,
/// with `zerod` linked from ~/.local/bin. Another Zero's `zero` there stays (the cut moves it); a free one, or the
/// link an install before made, is linked. A build from before the rename (it names ~/.zero-beta) is refused.
#[test]
fn the_install_takes_zeros_names_and_leaves_another_zeros_zero() {
    let home = temp_dir("beta-install");
    let built = home.join("build-beta");
    program(&built.join("zero-beta"), "daemon");
    program(&built.join("bin/zero"), "source");
    program(&home.join(".local/bin/zero"), "installed");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/install-zerod.sh");
    let install = || {
        let output = std::process::Command::new("/bin/sh")
            .arg(&script)
            .arg(&built)
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .env("SYSTEMCTL", "true")
            .env("SUDO", "false")
            .output()
            .unwrap();
        (output.status.success(), String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr))
    };
    let (ok, said) = install();
    assert!(ok, "{said}");
    let share = home.join(".local/share/zero");
    let run = |path: &Path| String::from_utf8_lossy(&std::process::Command::new(path).output().unwrap().stdout).trim().to_string();
    assert_eq!((run(&share.join("zerod")), run(&share.join("bin/zero"))), ("daemon".into(), "source".into()));
    assert_eq!(std::fs::read_link(home.join(".local/bin/zerod")).unwrap(), share.join("zerod"));
    let zero = home.join(".local/bin/zero");
    assert!(!zero.is_symlink() && run(&zero) == "installed" && said.contains("another Zero's"), "another Zero's zero is left: {said}");
    // On Linux, one process's OOM kill never stops the unit, zerod and every task with it (2026-12-24).
    #[cfg(target_os = "linux")]
    {
        let unit = std::fs::read_to_string(home.join(".config/systemd/user/zerod.service")).unwrap();
        assert!(unit.lines().any(|line| line == "OOMPolicy=continue"), "{unit}");
    }
    // Free, it is linked; and an install after keeps the link.
    std::fs::remove_file(&zero).unwrap();
    for _ in 0..2 {
        let (ok, said) = install();
        assert!(ok, "{said}");
        assert_eq!(std::fs::read_link(&zero).unwrap(), share.join("bin/zero"));
    }
    std::fs::write(built.join("zero-beta"), "#!/bin/sh\n# keeps to ~/.zero-beta\n").unwrap();
    let (ok, said) = install();
    assert!(!ok && said.contains("before the rename") && run(&share.join("zerod")) == "daemon", "{said}");
}

/// With ZERO_RESTART, the install ends on the graceful restart of the zerod running (`zerod restart`, which prints its
/// check), and its exit code is the install's; without a zerod running there's none to restart; unasked, it says how.
#[test]
fn the_install_restarts_the_running_zerod_and_prints_its_check() {
    let home = temp_dir("beta-restart");
    let built = home.join("build-beta");
    std::fs::create_dir_all(built.join("bin")).unwrap();
    std::fs::write(built.join("zero-beta"), "#!/bin/sh\necho \"checked: $*\"\nexit 2\n").unwrap();
    std::fs::set_permissions(built.join("zero-beta"), std::fs::Permissions::from_mode(0o755)).unwrap();
    program(&built.join("bin/zero"), "source");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/install-zerod.sh");
    let install = |restart: bool| {
        let mut command = std::process::Command::new("/bin/sh");
        command
            .arg(&script)
            .arg(&built)
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .env("SYSTEMCTL", "true")
            .env("SUDO", "false");
        if restart {
            command.env("ZERO_RESTART", "1");
        }
        let output = command.output().unwrap();
        (output.status.code(), String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr))
    };
    let (code, said) = install(false);
    assert!(code == Some(0) && said.contains("zerod restart (or ZERO_RESTART=1 here)") && !said.contains("checked:"), "{said}");
    let (code, said) = install(true);
    assert!(code == Some(0) && said.contains("No zerod running to restart"), "{said}");
    std::fs::create_dir_all(home.join(".zero")).unwrap();
    let _zerod = std::os::unix::net::UnixListener::bind(home.join(".zero/zerod.sock")).unwrap();
    let (code, said) = install(true);
    assert!(code == Some(2) && said.contains("checked: restart"), "{said}");
}

/// The install puts Zero for Chrome's link build (the build's `chrome` folder) at a fixed folder beside zerod, where
/// Chrome loads it unpacked once: each install replaces it whole (no file of the build before stays, nothing half
/// copied is left), and says where it is.
#[test]
fn the_install_puts_zero_for_chrome_at_a_fixed_folder() {
    let home = temp_dir("install-chrome");
    let built = home.join("build-beta");
    program(&built.join("zero-beta"), "daemon");
    program(&built.join("bin/zero"), "source");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/install-zerod.sh");
    let install = || {
        let output = std::process::Command::new("/bin/sh")
            .arg(&script)
            .arg(&built)
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .env("SYSTEMCTL", "true")
            .env("SUDO", "false")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    let share = home.join(".local/share/zero");
    let chrome = share.join("chrome");
    let said = install();
    assert!(!chrome.exists() && !said.contains("Load unpacked"), "a build without the extension installs none: {said}");

    std::fs::create_dir_all(built.join("chrome/icons")).unwrap();
    std::fs::write(built.join("chrome/manifest.json"), "{\"version\": \"0.8.0\"}").unwrap();
    std::fs::write(built.join("chrome/icons/16.png"), "png").unwrap();
    std::fs::write(built.join("chrome/gone.js"), "old").unwrap();
    let said = install();
    assert!(said.contains(chrome.to_str().unwrap()), "it says the folder: {said}");
    assert_eq!(std::fs::read_to_string(chrome.join("icons/16.png")).unwrap(), "png");

    std::fs::write(built.join("chrome/manifest.json"), "{\"version\": \"0.9.0\"}").unwrap();
    std::fs::remove_file(built.join("chrome/gone.js")).unwrap();
    install();
    assert_eq!(std::fs::read_to_string(chrome.join("manifest.json")).unwrap(), "{\"version\": \"0.9.0\"}");
    assert!(!chrome.join("gone.js").exists(), "the folder is the new build's alone");
    let left: Vec<String> = std::fs::read_dir(&share).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into()).collect();
    assert!(left.iter().all(|name| !name.starts_with("chrome.")), "nothing half copied or swapped out is left: {left:?}");
}

/// On a Mac the LaunchAgent's program is a launcher that an update never touches, and the installed zerod is what it
/// becomes: macOS's Background Task Management tells the user of a background item again ("zerod can run in the
/// background") whenever the plist, or the file its ProgramArguments name, is another file than it recorded, so an
/// update that replaces that file is a notice at every update. An install moves an agent the cut wrote onto the
/// launcher once, and from then on changes neither file (same inode, same time), whatever build it installs.
#[cfg(target_os = "macos")]
#[test]
fn an_update_on_a_mac_changes_neither_the_launch_agent_nor_the_program_it_names() {
    use std::os::unix::fs::MetadataExt;
    let home = temp_dir("install-launcher");
    let built = home.join("build-beta");
    program(&built.join("zero-beta"), "daemon");
    program(&built.join("bin/zero"), "source");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/install-zerod.sh");
    let install = |sign: Option<&str>| {
        let mut command = std::process::Command::new("/bin/sh");
        command.arg(&script).arg(&built).env_clear().env("HOME", &home).env("PATH", "/usr/bin:/bin");
        if let Some(identity) = sign {
            command.env("ZERO_SIGN", identity);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    let share = home.join(".local/share/zero");
    let (launcher, agent) = (share.join("launch/zerod"), home.join("Library/LaunchAgents/dev.withzero.zerod.plist"));
    // The agent as the cut wrote it: its program the installed zerod itself.
    let wrote = format!(
        "<plist version=\"1.0\"><dict>\n  <key>Label</key><string>dev.withzero.zerod</string>\n  <key>ProgramArguments</key><array>\n    \
         <string>{}</string><string>serve</string><string>--port</string><string>47300</string>\n  </array>\n</dict></plist>\n",
        share.join("zerod").display()
    );
    std::fs::create_dir_all(agent.parent().unwrap()).unwrap();
    std::fs::write(&agent, &wrote).unwrap();

    let said = install(None);
    let runs = |path: &Path| {
        let output = std::process::Command::new(path).arg("serve").output().unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    assert_eq!(runs(&launcher), "daemon", "the launcher becomes the zerod installed beside it");
    // By its own plain path, as zerod reads it back and hands it on (an agent's MCP server is "<that path> mcp").
    program(&built.join("zero-beta"), "$0");
    install(None);
    assert_eq!(runs(&launcher), share.join("zerod").to_str().unwrap(), "no launch/.. in its path");
    program(&built.join("zero-beta"), "daemon");
    install(None);
    let moved = std::fs::read_to_string(&agent).unwrap();
    assert_eq!(moved, wrote.replace(share.join("zerod").to_str().unwrap(), launcher.to_str().unwrap()), "only its program changes");
    assert!(said.contains("one more time"), "it says macOS tells of the background item once more: {said}");
    assert!(said.contains("ZERO_SIGN"), "and that nothing was signed, with how to: {said}");

    // An update: another build, installed twice. Neither file macOS recorded is another file after.
    let same = |path: &Path| {
        let file = std::fs::metadata(path).unwrap();
        (file.ino(), file.mtime(), file.mtime_nsec(), file.len())
    };
    let before = (same(&launcher), same(&agent));
    std::thread::sleep(std::time::Duration::from_millis(20));
    program(&built.join("zero-beta"), "newer");
    for _ in 0..2 {
        let said = install(None);
        assert!(!said.contains("one more time"), "nothing of the agent's changed: {said}");
    }
    assert_eq!((same(&launcher), same(&agent)), before, "an update replaced the agent or its program");
    assert_eq!(runs(&launcher), "newer", "and the launcher runs the new build");
    assert_eq!(std::fs::read_link(home.join(".local/bin/zerod")).unwrap(), share.join("zerod"), "the link is the daemon's, as before");

    // With an identity given, both programs are signed under Zero's own names (here ad hoc: no key is used).
    let said = install(Some("-"));
    assert!(!said.contains("ZERO_SIGN"), "{said}");
    for (file, identifier) in [(share.join("zerod"), "dev.withzero.zerod"), (share.join("bin/zero"), "dev.withzero.zero")] {
        let shown = std::process::Command::new("/usr/bin/codesign").args(["-dv"]).arg(&file).output().unwrap();
        let shown = String::from_utf8_lossy(&shown.stderr).to_string();
        assert!(shown.contains(&format!("Identifier={identifier}\n")), "{}: {shown}", file.display());
    }
    assert_eq!((same(&launcher), same(&agent)), before, "signing changes neither");
    // A signing that fails installs neither program: both are signed before either is moved into place.
    program(&built.join("zero-beta"), "unsigned");
    let failed = std::process::Command::new("/bin/sh")
        .arg(&script)
        .arg(&built)
        .env_clear()
        .env("HOME", &home)
        .env("PATH", "/usr/bin:/bin")
        .env("ZERO_SIGN", "No Such Identity In Any Keychain")
        .output()
        .unwrap();
    assert!(!failed.status.success() && String::from_utf8_lossy(&failed.stderr).contains("nothing was installed"));
    assert_eq!(runs(&launcher), "newer", "the zerod from before is still the one installed");
    assert!(!share.join("zerod.new").exists() && !share.join("bin/zero.new").exists(), "and nothing half-installed is left");
}

/// scripts/publish-web.sh puts a built web/dist beside zerod (web::published): its assets kept for the two
/// publishes before, older ones pruned; a folder with no index.html refused. Installing a new zero-beta removes it, so
/// an older page never shadows the one built in.
#[test]
fn a_published_page_keeps_two_publishes_of_assets_and_an_install_removes_it() {
    let home = temp_dir("beta-publish");
    let share = home.join(".local/share/zero");
    let web = share.join("web");
    let run = |script: &str, dir: &Path| {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts").join(script);
        let output = std::process::Command::new("/bin/sh")
            .arg(&script)
            .arg(dir)
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .env("SYSTEMCTL", "true")
            .env("SUDO", "false")
            .output()
            .unwrap();
        (output.status.success(), String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr))
    };
    let build = |name: &str| {
        let dist = home.join(format!("dist-{name}"));
        let page = format!("<script src=\"/assets/index-{name}.js\"></script>");
        std::fs::create_dir_all(dist.join("assets")).unwrap();
        std::fs::write(dist.join("index.html"), page).unwrap();
        std::fs::write(dist.join(format!("assets/index-{name}.js")), name).unwrap();
        std::fs::write(dist.join("favicon.svg"), name).unwrap();
        dist
    };
    for name in ["aaa", "bbb", "ccc", "ddd"] {
        let (ok, said) = run("publish-web.sh", &build(name));
        assert!(ok, "{said}");
        assert!(said.contains(&format!("assets/index-{name}.js")), "it says the page's asset: {said}");
        assert!(std::fs::read_to_string(web.join("index.html")).unwrap().contains(name));
        assert_eq!(std::fs::read_to_string(web.join("favicon.svg")).unwrap(), name);
    }
    let mut assets: Vec<String> =
        std::fs::read_dir(web.join("assets")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into()).collect();
    assets.sort();
    assert_eq!(assets, ["index-bbb.js", "index-ccc.js", "index-ddd.js"], "the two publishes before kept, older pruned");
    let shown: Vec<String> = std::fs::read_dir(&web)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into())
        .filter(|n: &String| !n.starts_with('.'))
        .collect();
    assert_eq!(shown.len(), 3, "no half-written index left: {shown:?}");

    let unbuilt = home.join("dist-unbuilt");
    std::fs::create_dir_all(unbuilt.join("assets")).unwrap();
    let (ok, said) = run("publish-web.sh", &unbuilt);
    assert!(!ok && said.contains("index.html"), "{said}");
    assert!(std::fs::read_to_string(web.join("index.html")).unwrap().contains("ddd"), "a refusal changes nothing");

    let built = home.join("build-beta");
    program(&built.join("zero-beta"), "beta");
    program(&built.join("bin/zero"), "source");
    let (ok, said) = run("install-zerod.sh", &built);
    assert!(ok, "{said}");
    assert!(!web.exists(), "a new zerod serves its own page: {said}");
}

/// A beta's Codex is told the PATH its commands get (shell_environment_policy.set.PATH): the one its login shell has
/// after the beta's file, so the beta's `bin` comes first even after Codex takes the user's shell set-up again. Here a
/// stand-in `codex` says what it was given.
// macOS's login shell (zsh -lic) reads .zshrc, the set-up these stand in for; elsewhere it's the account's own shell.
#[cfg(target_os = "macos")]
#[test]
fn a_beta_codex_is_given_the_path_with_its_zero_first() {
    let home = temp_dir("beta-codex-path");
    let installed = home.join("local-bin");
    program(&installed.join("zero"), "installed");
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::write(installed.join("codex"), "#!/bin/sh\nfor a in \"$@\"; do echo \"$a\"; done\n").unwrap();
    std::fs::set_permissions(installed.join("codex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(home.join(".zshrc"), format!("export PATH='{}':\"$PATH\"\n", installed.display())).unwrap();
    let bin = home.join("it's bin");
    program(&bin.join("zero"), "source");
    let file = zerod::own::agent_env(&home.join("zero"), &bin).unwrap();
    let given = |file: Option<&Path>| {
        let argv = zerod::adapter::codex_in_shell(file, &["codex", "app-server", "-c", "features.multi_agent=false"]);
        let output = std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).lines().map(String::from).collect::<Vec<_>>()
    };
    let args = given(Some(&file));
    assert_eq!(args[..3], ["app-server", "-c", "features.multi_agent=false"], "its own arguments first: {args:?}");
    let path = args.iter().find_map(|a| a.strip_prefix("shell_environment_policy.set.PATH=")).expect("the PATH set");
    let first = path.split(':').next().unwrap();
    assert!(Path::new(first).join("zero").is_file() && first.ends_with("it's bin"), "{path}");
    assert!(path.contains(&*installed.to_string_lossy()), "the rest of the user's PATH kept: {path}");
    // Not a beta: Codex as it was.
    assert_eq!(given(None), ["app-server", "-c", "features.multi_agent=false"]);
}

/// scripts/switch-to-beta.sh, the cut, in a HOME of the test's own with stand-ins for launchd, the app and the
/// builds: a dry run by default; --apply stops both Zeros (the retired one disabled first), looks twice that nothing
/// runs from the app before a folder moves, sets the retired Zero's folder and app aside, carries pads and the lead,
/// makes zero-beta's folder ~/.zero, installs under Zero's names and starts it; refused while a turn runs; --back
/// puts every byte back, keeping what Zero made since in a folder of its own.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "the cut is a Mac's: it retires Zero.app and its LaunchAgents")]
fn the_cut_makes_zero_beta_zero_and_goes_back_byte_for_byte() {
    use std::process::Command;
    let home = temp_dir("beta-cut").canonicalize().unwrap();
    let write = |rel: &str, text: &str| {
        let path = home.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
    let stand_in = |rel: &str, body: &str| {
        let path = write(rel, &format!("#!/bin/sh\n{body}\n"));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let calls = home.join("calls");
    let logs = |tool: &str| format!("echo {tool} \"$@\" >>'{}'", calls.display());
    for tool in ["osascript", "open", "lsregister", "kill"] {
        stand_in(&format!("tools/{tool}"), &logs(tool));
    }
    stand_in(
        "tools/launchctl",
        &format!(
            "{}\n[ \"$1\" = print-disabled ] && grep -q 'launchctl disable' '{}' && echo '\t\"com.arsen.zero.zerod\" => disabled'\nexit 0",
            logs("launchctl"),
            calls.display()
        ),
    );
    stand_in("tools/ps", &format!("cat '{}' 2>/dev/null\nexit 0", home.join("running").display()));
    stand_in("tools/curl", "printf 200");
    stand_in("tools/claude", "exit 1");
    let app = home.join("Zero.app");
    stand_in("Zero.app/Contents/MacOS/zero-cli", "echo retired-zero");
    stand_in("Zero.app/Contents/MacOS/zerod", "echo retired-zerod");
    stand_in("build/zero-beta", "echo new-zerod \"$@\"");
    stand_in("build/bin/zero", "echo new-zero \"$@\"");
    std::fs::create_dir_all(home.join(".local/bin")).unwrap();
    std::os::unix::fs::symlink(app.join("Contents/MacOS/zero-cli"), home.join(".local/bin/zero")).unwrap();
    stand_in(".local/share/zero-beta/zero-beta", "echo beta");
    std::os::unix::fs::symlink(home.join(".local/share/zero-beta/zero-beta"), home.join(".local/bin/zero-beta")).unwrap();
    write("Library/LaunchAgents/dev.withzero.beta.plist", "<plist>beta</plist>");
    let mcp = write(
        "plugins/cache/zero/zero/0.7.0/.mcp.json",
        &format!(
            "{{\n  \"mcpServers\": {{\n    \"zero\": {{ \"command\": \"{}\", \"args\": [\"mcp\"] }}\n  }}\n}}\n",
            app.join("Contents/MacOS/zerod").display()
        ),
    );
    let host = write("Chrome Hosts/dev.zero.browser.json", &format!("{{\"path\":\"{}\"}}", app.join("Contents/MacOS/zerod").display()));
    write("Chrome Hosts/other.json", "{}");
    // The retired Zero: a lead, a pad, its signing key, follows. zero-beta: a file of its own, a signed-in folder.
    let status = |status: &str| format!("{{\"change\":{{\"error\":null,\"status\":\"{status}\",\"turn\":null,\"type\":\"status\"}}}}\n");
    write(".zero/zerod/sessions/lead1/meta.json", "{\"id\":\"lead1\",\"provider\":\"claude\",\"parent\":null}");
    let transcript = write(".zero/zerod/sessions/lead1/transcript.jsonl", &status("idle"));
    write(".zero/scratchpads/A.md", "# A");
    let key = write(".zero/zerod/git-signing-key", "key");
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    write(".zero/zerod/following.json", "{}");
    write(".zero-beta/zerod/marker", "zero-beta's own");
    write(".zero-beta/zerod/signins.json", "{\"signins\":[{\"id\":\"acct1\",\"label\":\"work account\"}]}");
    write(".zero-beta/zerod/claude-homes/acct1/.claude.json", "{}");

    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/switch-to-beta.sh");
    let cut = |args: &[&str]| {
        let tool = |name: &str| (name.to_uppercase(), home.join("tools").join(name));
        let output = Command::new("/bin/sh")
            .arg(&script)
            .args(args)
            .env_clear()
            .envs([("HOME", &home), ("APP", &app), ("HOSTS", &home.join("Chrome Hosts")), ("PLUGINS", &home.join("plugins"))])
            .envs(["launchctl", "osascript", "open", "lsregister", "ps", "kill", "curl", "claude"].map(tool))
            .envs([("WAIT", "0"), ("PORT", "47999"), ("PATH", "/usr/bin:/bin")])
            .output()
            .unwrap();
        (output.status.success(), String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr))
    };
    let called = || std::fs::read_to_string(&calls).unwrap_or_default();
    // Every file and link under the HOME but the tools' log: its path, bytes or target, and mode.
    fn listed(dir: &Path, into: &mut Vec<(std::path::PathBuf, Vec<u8>, u32)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let (path, meta) = (entry.path(), entry.path().symlink_metadata().unwrap());
            if meta.is_symlink() {
                into.push((path.clone(), std::fs::read_link(&path).unwrap().to_string_lossy().as_bytes().to_vec(), 0));
            } else if meta.is_dir() {
                listed(&path, into);
            } else {
                into.push((path.clone(), std::fs::read(&path).unwrap(), meta.permissions().mode()));
            }
        }
    }
    let snapshot = || {
        let mut all = vec![];
        listed(&home, &mut all);
        all.retain(|(path, ..)| {
            !["calls", "running", "Library/Caches", ".zero-cut-"].iter().any(|skip| path.to_string_lossy().contains(skip))
        });
        all.sort();
        all
    };
    let before = snapshot();
    let with_lead = ["--from", &home.join("build").to_string_lossy(), "--lead", "lead1"].map(String::from);
    let args = |first: &[&str]| first.iter().map(|a| a.to_string()).chain(with_lead.clone()).collect::<Vec<_>>();
    let run = |first: &[&str]| cut(&args(first).iter().map(String::as_str).collect::<Vec<_>>());

    let (ok, said) = run(&[]);
    assert!(ok, "{said}");
    for line in [
        ".zero-old/Zero.app.archived",
        "the lead lead1",
        "dev.withzero.zerod.plist",
        "Don't run make install",
        "joins again",
        "Dry run: nothing changed",
    ] {
        assert!(said.contains(line), "the dry run says {line}: {said}");
    }
    assert!(snapshot() == before && called().is_empty(), "a dry run stops and changes nothing: {}", called());

    // Refused while a turn runs in the retired Zero, as its transcript has it, and nothing stopped; offline since: none.
    std::fs::write(&transcript, status("idle") + &status("working")).unwrap();
    let (ok, said) = run(&["--apply"]);
    assert!(!ok && said.contains("the retired Zero has a turn running (task lead1)") && called().is_empty(), "{said}");
    std::fs::write(&transcript, status("idle")).unwrap();
    // Something still runs from the app after the stop: it is ended by its PID; still there, the cut stops before a
    // folder moves, puts back what it changed and starts both Zeros again.
    std::fs::write(home.join("running"), format!("  77 {} mcp\n", app.join("Contents/MacOS/zerod").display())).unwrap();
    let (ok, said) = run(&["--apply"]);
    assert!(!ok && said.contains("1 a Claude Code session's Zero tools") && said.contains("no folder has moved"), "{said}");
    assert!(snapshot() == before, "nothing moved, and the plugin and the browser's host are back");
    assert!(called().contains("kill 77\n") && called().ends_with(&format!("open {}\n", app.display())), "{}", called());
    std::fs::remove_file(home.join("running")).unwrap();
    std::fs::remove_file(&calls).unwrap();

    let uid = String::from_utf8(Command::new("id").arg("-u").output().unwrap().stdout).unwrap().trim().to_string();
    let (ok, said) = run(&["--apply"]);
    assert!(ok, "{said}");
    let at = |call: &str| called().find(call).unwrap_or_else(|| panic!("{call} wasn't run: {}", called()));
    let order = [
        "launchctl disable gui/",
        "lsregister -u",
        "osascript -e",
        "launchctl kill SIGTERM gui/",
        "launchctl print-disabled",
        "launchctl bootout gui/501/com.arsen.zero.zerod".replace("501", &uid).as_str(),
        "launchctl bootstrap gui/",
    ]
    .map(at);
    assert!(order.is_sorted(), "the retired zerod is disabled before anything else: {}", called());
    assert!(called().contains("/dev.withzero.beta\n") && called().contains("dev.withzero.zerod.plist"), "{}", called());
    let read = |rel: &str| std::fs::read_to_string(home.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
    assert!(!app.exists() && read(".zero-old/Zero.app.archived/Contents/MacOS/zerod").contains("retired-zerod"), "the app is no app");
    assert_eq!(read(".zero-old/zerod/following.json"), "{}", "the retired Zero's folder, whole");
    assert_eq!(read(".zero/zerod/marker"), "zero-beta's own");
    assert!(!home.join(".zero-beta").exists() && !home.join(".zero/zerod/following.json").exists(), "no follows carried");
    assert_eq!((read(".zero/scratchpads/A.md"), read(".zero/zerod/sessions/lead1/transcript.jsonl")), ("# A".to_string(), status("idle")));
    assert_eq!(home.join(".zero/zerod/git-signing-key").metadata().unwrap().permissions().mode() & 0o777, 0o600);
    let share = home.join(".local/share/zero");
    assert_eq!(std::fs::read_link(home.join(".local/bin/zero")).unwrap(), share.join("bin/zero"));
    assert_eq!(std::fs::read_link(home.join(".local/bin/zerod")).unwrap(), share.join("zerod"));
    assert!(!home.join(".local/bin/zero-beta").exists() && !home.join("Library/LaunchAgents/dev.withzero.beta.plist").exists());
    let agent = read("Library/LaunchAgents/dev.withzero.zerod.plist");
    // Its program is the launcher an update never touches (install-zerod.sh), not zerod itself.
    let launcher = format!("<string>{}</string>", share.join("launch/zerod").display());
    assert!(share.join("launch/zerod").is_file(), "the launcher the agent names is installed");
    for part in [launcher, "<string>47999</string>".into(), "wss://relay.withzero.dev".into()] {
        assert!(agent.contains(&part), "the LaunchAgent has {part}: {agent}");
    }
    let server: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&mcp).unwrap()).unwrap();
    assert_eq!(server["mcpServers"]["zero"], serde_json::json!({"command": share.join("zerod"), "args": ["mcp"]}));
    assert!(!host.exists() && home.join("Chrome Hosts/other.json").exists(), "the retired Zero's browser host goes, no one else's");
    assert!(said.contains("work account: SIGNED OUT") && said.contains("The lead lead1 is in the task list"), "{said}");

    let (ok, said) = run(&["--apply"]);
    assert!(!ok && said.contains("already cut"), "{said}");
    // What Zero makes after the cut doesn't go back: it stays in a folder of its own.
    write(".zero/zerod/sessions/new1/meta.json", "{}");
    let (ok, said) = cut(&["--back", "--dry-run"]);
    assert!(ok && said.contains("renamed back to") && said.contains("goes back into neither Zero"), "{said}");
    assert!(home.join(".zero-old").exists() && !called().contains("launchctl enable"));
    let (ok, said) = cut(&["--back"]);
    assert!(ok, "{said}");
    assert!(snapshot() == before, "every file, link and mode as before the cut");
    let kept: Vec<_> =
        std::fs::read_dir(&home).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".zero-cut-")).collect();
    assert!(kept.len() == 1 && kept[0].path().join("zerod/sessions/new1/meta.json").exists(), "what Zero made since is kept");
    // The new zerod stopped first; then zero-beta's LaunchAgent, the app's links, its LaunchAgent enabled, the app.
    let back = called();
    let back = &back[back.rfind("/dev.withzero.zerod\n").expect("the new zerod is booted out")..];
    let order = ["dev.withzero.beta.plist", "lsregister -f", "launchctl enable gui/", "open "]
        .map(|call| back.find(call).unwrap_or_else(|| panic!("{call} wasn't run: {back}")));
    assert!(order.is_sorted(), "{back}");
    assert!(called().ends_with(&format!("open {}\n", app.display())), "{}", called());
    let (ok, said) = cut(&["--back"]);
    assert!(!ok && said.contains("nothing to put back"), "{said}");
}

/// Homebrew sandboxes every install with `sandbox-exec`, which can't start inside the task's profile, and it refuses to
/// skip that in its default prefix: the standalone's `brew`, on agents' PATH, says to ask the user (`zero run`) instead
/// of failing in a way that reads as no network. Only inside the profile (ZERO_SANDBOXED, from its start): Codex and
/// OpenCode agents run the same env file outside it, where Homebrew installs. Its other commands are Homebrew's own.
#[cfg(all(feature = "standalone", target_os = "macos"))]
#[test]
fn an_agent_s_brew_install_points_to_the_user() {
    let home = temp_dir("beta-agent-brew");
    let real = home.join("homebrew");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("brew"), "#!/bin/sh\necho \"real $*\"\n").unwrap();
    std::fs::set_permissions(real.join("brew"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let file = zerod::own::agent_env(&home.join("zero"), &home.join("bin")).unwrap();
    let brew = |args: &str, sandboxed: bool| {
        let mut command = std::process::Command::new("/bin/zsh");
        command
            .args(["-f", "-c", &format!(". \"$CLAUDE_ENV_FILE\"; brew {args}")])
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", real.display()))
            .env("CLAUDE_ENV_FILE", &file);
        if sandboxed {
            command.env("ZERO_SANDBOXED", "1");
        }
        let output = command.output().unwrap();
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).trim().to_string(),
            String::from_utf8_lossy(&output.stderr).to_string(),
        )
    };
    for install in ["install pari", "instal pari", "reinstall pari", "upgrade", "postinstall pari", "bundle", "bundle install"] {
        let (code, out, said) = brew(install, true);
        assert!(code == Some(69) && said.contains("zero run") && out.is_empty(), "{install}: {code:?} {out} {said}");
    }
    // The command it gives runs as typed: each word quoted where the shell needs it.
    let (_, _, said) = brew(r#"install "a b" "it's""#, true);
    assert!(said.contains(r#"zero run 'brew install '\''a b'\'' '\''it'\''\'\'''\''s'\''' --why"#), "{said}");
    assert!(brew(r"install 'a\nb'", true).2.contains(r"a\nb"), "the command is printed as typed");
    for through in ["--prefix", "install --dry-run pari", "install --help", "bundle check"] {
        assert_eq!(brew(through, true).1, format!("real {through}"));
    }
    assert_eq!(brew("install pari", false), (Some(0), "real install pari".into(), String::new()), "outside the profile");
}
