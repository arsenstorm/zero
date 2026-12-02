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
    let file = zerod::beta::agent_env(&home.join("zero"), bin).unwrap();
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

/// In a beta build, every session's environment names that file.
#[cfg(feature = "beta")]
#[test]
fn its_sessions_are_given_the_file() {
    let home = temp_dir("beta-agent-env");
    let file = zerod::beta::agent_env(&home.join("zero"), &home.join("bin")).unwrap();
    zerod::beta::set_agent_env(&file);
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
    let file = zerod::beta::agent_env(&home.join("zero"), bin).unwrap();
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

/// scripts/install-beta.sh from `make beta`'s build-beta, in a HOME of the test's own: zero-beta and bin/zero go to
/// ~/.local/share/zero-beta, and only zero-beta is linked from ~/.local/bin; the user's own `zero` there stays theirs.
#[test]
fn the_beta_install_links_zero_beta_only() {
    let home = temp_dir("beta-install");
    let built = home.join("build-beta");
    program(&built.join("zero-beta"), "beta");
    program(&built.join("bin/zero"), "source");
    program(&home.join(".local/bin/zero"), "installed");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/install-beta.sh");
    let output = std::process::Command::new("/bin/sh")
        .arg(&script)
        .arg(&built)
        .env_clear()
        .env("HOME", &home)
        .env("PATH", "/usr/bin:/bin")
        .env("SYSTEMCTL", "true")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let share = home.join(".local/share/zero-beta");
    let run = |path: &Path| String::from_utf8_lossy(&std::process::Command::new(path).output().unwrap().stdout).trim().to_string();
    assert_eq!((run(&share.join("zero-beta")), run(&share.join("bin/zero"))), ("beta".into(), "source".into()));
    assert_eq!(std::fs::read_link(home.join(".local/bin/zero-beta")).unwrap(), share.join("zero-beta"));
    let zero = home.join(".local/bin/zero");
    assert!(!zero.is_symlink() && run(&zero) == "installed", "the user's zero is left as it was");
    let linked: Vec<_> = std::fs::read_dir(home.join(".local/bin")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(linked.len(), 2, "{linked:?}");
}

/// scripts/publish-beta-web.sh puts a built web/dist beside zero-beta (web::published): its assets kept for the two
/// publishes before, older ones pruned; a folder with no index.html refused. Installing a new zero-beta removes it, so
/// an older page never shadows the one built in.
#[test]
fn a_published_page_keeps_two_publishes_of_assets_and_an_install_removes_it() {
    let home = temp_dir("beta-publish");
    let share = home.join(".local/share/zero-beta");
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
        let (ok, said) = run("publish-beta-web.sh", &build(name));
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
    let (ok, said) = run("publish-beta-web.sh", &unbuilt);
    assert!(!ok && said.contains("index.html"), "{said}");
    assert!(std::fs::read_to_string(web.join("index.html")).unwrap().contains("ddd"), "a refusal changes nothing");

    let built = home.join("build-beta");
    program(&built.join("zero-beta"), "beta");
    program(&built.join("bin/zero"), "source");
    let (ok, said) = run("install-beta.sh", &built);
    assert!(ok, "{said}");
    assert!(!web.exists(), "a new zero-beta serves its own page: {said}");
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
    let file = zerod::beta::agent_env(&home.join("zero"), &bin).unwrap();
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
