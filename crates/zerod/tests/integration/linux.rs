//! zerod off macOS (Linux): what has no form there is off, not faked, and the user's own zerod keeps to the rules an
//! isolated build has on the Mac (its secrets in files in its home, nothing on its socket the user).

use crate::common::temp_dir;
use zerod::vault::Vault;

/// The account's shell, as its passwd entry has it.
#[cfg(not(target_os = "macos"))]
fn accounts_shell() -> String {
    let user = std::process::Command::new("id").arg("-un").output().unwrap();
    let entry = std::process::Command::new("getent").arg("passwd").arg(String::from_utf8(user.stdout).unwrap().trim()).output().unwrap();
    String::from_utf8(entry.stdout).unwrap().trim().rsplit(':').next().unwrap().to_string()
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_users_own_zerod_keeps_its_secrets_in_files_and_never_calls_a_keychain() {
    let home = temp_dir("linux-vault");
    assert!(
        matches!(zerod::vault::for_home(&home, true), (Vault::File(tokens), Vault::File(mesh)) if tokens == home.join("secrets.json") && mesh == home.join("mesh.json"))
    );
    assert!(Vault::Keychain(None, zerod::vault::TOKENS).read().is_err(), "no Keychain to read");
    assert!(zerod::mcp_servers::keychain_write("Zero sign-ins", "a", Some("v")).is_err());
    assert_eq!(zerod::mcp_servers::keychain("Zero sign-ins", "a"), None);
}

#[cfg(target_os = "macos")]
#[test]
fn the_users_own_zerod_keeps_its_secrets_in_its_keychain_items_and_any_other_in_files() {
    let home = temp_dir("mac-vault");
    let expected_own = !zerod::own::isolated();
    assert_eq!(matches!(zerod::vault::for_home(&home, true), (Vault::Keychain(None, _), Vault::Keychain(None, _))), expected_own);
    assert!(matches!(zerod::vault::for_home(&home, false), (Vault::File(_), Vault::File(_))));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn nothing_on_the_socket_is_zero_app_and_no_bundle_is_signed() {
    let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
    // The peer is known by the kernel's word (its pid, which agents_socket's checks follow), never as the app.
    let token = zerod::peer::audit_token(std::os::fd::AsRawFd::as_raw_fd(&a));
    assert_eq!(token.map(|t| t[5]), Some(std::process::id()));
    assert!(!zerod::peer::is_zero_app(Some([0; 8])));
    assert!(!zerod::peer::is_signed_app(std::path::Path::new("/"), "com.arsen.zero.browser"));
    assert!(!zerod::self_check::quarantined(&temp_dir("linux-quarantine")), "only macOS quarantines");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn agents_and_commands_start_in_the_accounts_own_login_shell() {
    let shell = accounts_shell();
    let name = shell.rsplit('/').next().unwrap().to_string();
    assert_eq!(zerod::adapter::login_shell(&["claude"]), [shell.as_str(), "-lc", "exec \"$@\"", &name, "claude"]);
}

#[cfg(not(target_os = "macos"))]
#[tokio::test]
async fn a_command_run_for_a_task_gives_its_own_output_and_exit_code_only() {
    let dir = temp_dir("linux-run");
    assert_eq!(zerod::process::run("echo hi; exit 3", &dir, "s1", None).await, (Some(3), "hi".to_string()));
}

#[cfg(target_os = "macos")]
#[test]
fn agents_and_commands_start_in_zsh_interactive_so_zshrc_is_read() {
    assert_eq!(zerod::adapter::login_shell(&["claude"]), ["/bin/zsh", "-lic", "exec \"$@\"", "zsh", "claude"]);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn claude_signs_in_in_a_terminal_util_linux_script_makes() {
    let login = zerod::claude_login::Commands::claude().login;
    assert_eq!(login[..2], ["/usr/bin/script", "-qec"]);
    assert_eq!(login[3], "/dev/null");
    // The line script gives the shell is the login shell's words, each quoted.
    let words = zerod::adapter::login_shell(&["claude", "auth", "login", "--claudeai"]);
    let echoed = std::process::Command::new("/bin/sh").args(["-c", &format!("printf '%s\\n' {}", &login[2][..])]).output().unwrap();
    assert_eq!(String::from_utf8(echoed.stdout).unwrap().lines().collect::<Vec<_>>(), words);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn an_image_goes_to_the_agent_as_it_is_with_no_sips_to_make_it_smaller() {
    let path = temp_dir("linux-image").join("shot.png");
    std::fs::write(&path, [0u8; 64]).unwrap();
    assert_eq!(zerod::images::sent(path.to_str().unwrap()).as_deref(), path.to_str());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn no_zerod_is_the_launch_agents_and_no_zero_browser_starts() {
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap());
    assert!(!zerod::launchd::is_default_home(&home.join(".zero/zerod")), "launchd is macOS's");
    let dir = temp_dir("linux-zero-browser");
    let browser = zerod::zero_browser::ZeroBrowser::new(dir.join("Zero Browser.app"), dir.join("log"), false);
    assert_eq!(browser.ensure(|_| panic!("nothing to serve")), Err("Zero Browser runs only on macOS".to_string()));
}

/// A graceful restart after an install replaced the standalone's file: Linux names the running program "<path> (deleted)",
/// and the new build is at <path>.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_restart_finds_the_build_that_replaced_the_running_one() {
    let dir = temp_dir("linux-replaced");
    let program = dir.join("zerod");
    std::fs::copy("/bin/sh", &program).unwrap();
    // Another test's fork may still hold the copy open for writing: Linux then refuses to run it for a moment.
    let spawn = || std::process::Command::new(&program).args(["-c", "sleep 30; true"]).spawn();
    let mut running = (0..50)
        .find_map(|_| match spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(20));
                None
            }
            other => Some(other.unwrap()),
        })
        .expect("the copy runs");
    std::fs::copy("/bin/sh", dir.join("new")).unwrap();
    std::fs::rename(dir.join("new"), &program).unwrap();
    let named = std::fs::read_link(format!("/proc/{}/exe", running.id())).unwrap();
    running.kill().unwrap();
    running.wait().unwrap();
    assert_eq!(named, dir.join("zerod (deleted)"));
    assert_eq!(zerod::process::on_disk(named), program);
    assert_eq!(zerod::process::on_disk(program.clone()), program);
}
