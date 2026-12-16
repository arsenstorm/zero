//! "Open in": a task's folder opened in an app on this machine (Finder, an editor, the terminal app), as the Mac app's
//! menu did by itself with NSWorkspace. It acts on this machine's screen, so it is the user's to do: a device at Work,
//! never an agent's socket. macOS only; elsewhere there is nothing to offer.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Editors by the name shown, the app's file name and its bundle id, offered in this order where installed.
const EDITORS: [(&str, &str, &str); 23] = [
    ("Cursor", "Cursor", "com.todesktop.230313mzl4w4u92"),
    ("VS Code", "Visual Studio Code", "com.microsoft.VSCode"),
    ("VS Code Insiders", "Visual Studio Code - Insiders", "com.microsoft.VSCodeInsiders"),
    ("Windsurf", "Windsurf", "com.exafunction.windsurf"),
    ("Zed", "Zed", "dev.zed.Zed"),
    ("Zed Preview", "Zed Preview", "dev.zed.Zed-Preview"),
    ("IntelliJ IDEA", "IntelliJ IDEA", "com.jetbrains.intellij"),
    ("IntelliJ IDEA CE", "IntelliJ IDEA CE", "com.jetbrains.intellij.ce"),
    ("PyCharm", "PyCharm", "com.jetbrains.pycharm"),
    ("PyCharm CE", "PyCharm CE", "com.jetbrains.pycharm.ce"),
    ("WebStorm", "WebStorm", "com.jetbrains.WebStorm"),
    ("GoLand", "GoLand", "com.jetbrains.goland"),
    ("RubyMine", "RubyMine", "com.jetbrains.rubymine"),
    ("RustRover", "RustRover", "com.jetbrains.rustrover"),
    ("CLion", "CLion", "com.jetbrains.CLion"),
    ("PhpStorm", "PhpStorm", "com.jetbrains.PhpStorm"),
    ("Rider", "Rider", "com.jetbrains.rider"),
    ("Android Studio", "Android Studio", "com.google.android.studio"),
    ("Sublime Text", "Sublime Text", "com.sublimetext.4"),
    ("Nova", "Nova", "com.panic.Nova"),
    ("BBEdit", "BBEdit", "com.barebones.bbedit"),
    ("TextMate", "TextMate", "com.macromates.TextMate"),
    ("Xcode", "Xcode", "com.apple.dt.Xcode"),
];

/// Where apps are installed: the machine's and the user's own.
pub fn app_folders(home: &Path) -> Vec<PathBuf> {
    vec!["/Applications".into(), home.join("Applications")]
}

/// What Xcode opens for a folder: its workspace, else its project, else its package; none, and Xcode isn't offered.
fn xcode_file(folder: &Path) -> Option<PathBuf> {
    let names: Vec<String> = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let pick = |test: &dyn Fn(&str) -> bool| names.iter().find(|n| test(n)).cloned();
    pick(&|n| n.ends_with(".xcworkspace"))
        .or_else(|| pick(&|n| n.ends_with(".xcodeproj")))
        .or_else(|| pick(&|n| n == "Package.swift"))
        .map(|n| folder.join(n))
}

/// The apps `folder` opens in, each `{id, name, kind}`: Finder, the editors found in `apps`, Xcode for a folder it
/// opens, the terminal app. ponytail: an editor is found by its file in an applications folder; one kept elsewhere
/// isn't offered (the Mac app asked Launch Services by bundle id).
pub fn targets(folder: &Path, apps: &[PathBuf]) -> Vec<Value> {
    if !cfg!(target_os = "macos") {
        return vec![];
    }
    let installed = |file: &str| apps.iter().any(|dir| dir.join(format!("{file}.app")).is_dir());
    let mut found = vec![json!({"id": "finder", "name": "Finder", "kind": "finder"})];
    for (name, file, bundle) in EDITORS {
        let xcode = bundle == "com.apple.dt.Xcode";
        if installed(file) && (!xcode || xcode_file(folder).is_some()) {
            found.push(json!({"id": bundle, "name": name, "kind": if xcode { "xcode" } else { "editor" }}))
        }
    }
    found.push(json!({"id": "terminal", "name": "Terminal", "kind": "terminal"}));
    found
}

/// The command that opens `folder` in `target` (an id `targets` gave): never a shell, and only an app that was offered.
pub fn command(folder: &Path, target: &str, apps: &[PathBuf]) -> Result<Vec<String>, String> {
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(format!("Its folder isn't there: {}", folder.display()));
    }
    let offered = targets(folder, apps);
    let kind = offered.iter().find(|t| t["id"] == target).map(|t| t["kind"].as_str().unwrap_or_default().to_string());
    let path = folder.to_string_lossy().into_owned();
    let open = |rest: &[&str]| ["/usr/bin/open"].iter().chain(rest).map(|s| s.to_string()).collect::<Vec<_>>();
    match kind.as_deref() {
        // Shown in Finder, never opened by it: `open <folder>` launches a folder that is an app bundle, and a task can
        // make its own folder one.
        Some("finder") => Ok(open(&["-R", &path])),
        Some("terminal") => Ok(open(&["-a", "Terminal", &path])),
        Some("xcode") => {
            let file = xcode_file(folder).ok_or("Xcode opens nothing in that folder")?;
            Ok(open(&["-b", target, &file.to_string_lossy()]))
        }
        Some(_) => Ok(open(&["-b", target, &path])),
        None => Err("That app isn't one this folder opens in here".into()),
    }
}

/// Editors that open a folder on another machine over SSH, by the name shown, the app's file name, its bundle id and
/// how: a VS Code's `<scheme>://vscode-remote/ssh-remote+<host><path>` link (its Remote - SSH), or Zed's own CLI in its
/// bundle with `ssh://<host><path>`. Both reach an editor that is open already. ponytail: forks of VS Code whose remote
/// link isn't confirmed (Windsurf) aren't offered.
const REMOTE_EDITORS: [(&str, &str, &str, Remote); 5] = [
    ("Cursor", "Cursor", "com.todesktop.230313mzl4w4u92", Remote::Link("cursor")),
    ("VS Code", "Visual Studio Code", "com.microsoft.VSCode", Remote::Link("vscode")),
    ("VS Code Insiders", "Visual Studio Code - Insiders", "com.microsoft.VSCodeInsiders", Remote::Link("vscode-insiders")),
    ("Zed", "Zed", "dev.zed.Zed", Remote::Cli),
    ("Zed Preview", "Zed Preview", "dev.zed.Zed-Preview", Remote::Cli),
];

#[derive(Clone, Copy)]
enum Remote {
    Link(&'static str),
    Cli,
}

/// A host to reach over SSH, as another machine says it or the user set it: `user@host` or `host`, plain letters,
/// digits, `.`, `-` and `_` (an ssh config alias too), never starting with `-`, which ssh would read as an option.
pub fn ssh_host(host: &str) -> Result<&str, String> {
    let plain = |part: &str| {
        !part.is_empty() && !part.starts_with('-') && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    };
    let ok = match host.split_once('@') {
        Some((user, name)) => plain(user) && plain(name),
        None => plain(host),
    };
    if ok { Ok(host) } else { Err(format!("{host:?} isn't a host to reach over SSH: user@host or host, plain letters and digits")) }
}

/// A folder on another machine, as it says it: a whole path, one line.
fn remote_folder(folder: &str) -> Result<&str, String> {
    if folder.starts_with('/') && !folder.contains(['\n', '\r', '\0']) {
        Ok(folder)
    } else {
        Err(format!("Its folder there isn't a whole path: {folder:?}"))
    }
}

/// `text` as one word to a POSIX shell.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A path in a link: what isn't a plain character (a space, a quote) percent-encoded, `/` kept.
fn link_path(path: &str) -> String {
    path.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The command that opens a shell in `folder` on `host` over SSH: what Copy SSH command gives, and what the terminal
/// runs.
pub fn ssh_command(host: &str, folder: &str) -> Result<String, String> {
    let (host, folder) = (ssh_host(host)?, remote_folder(folder)?);
    let there = format!("cd {} && exec \"$SHELL\" -l", quoted(folder));
    Ok(format!("ssh -t -- {host} {}", quoted(&there)))
}

/// What another machine's task's `folder` opens in here, over SSH to `host`: the remote editors found in `apps`, the
/// terminal app (macOS), and Copy SSH command (`kind: copy`, its `command`).
pub fn remote_targets(host: &str, folder: &str, apps: &[PathBuf]) -> Result<Vec<Value>, String> {
    let command = ssh_command(host, folder)?;
    let installed = |file: &str| apps.iter().any(|dir| dir.join(format!("{file}.app")).is_dir());
    let mut found: Vec<Value> = REMOTE_EDITORS
        .iter()
        .filter(|(_, file, ..)| installed(file))
        .map(|(name, _, bundle, _)| json!({"id": bundle, "name": name, "kind": "editor"}))
        .collect();
    if cfg!(target_os = "macos") {
        found.push(json!({"id": "terminal", "name": "Terminal", "kind": "terminal"}));
    }
    found.push(json!({"id": "ssh", "name": "Copy SSH command", "kind": "copy", "command": command}));
    Ok(found)
}

/// The command that opens another machine's task's `folder` in `target` here, over SSH to `host`: never a shell. The
/// terminal's runs a `.command` file written in `scratch`, as Terminal opens one.
pub fn remote_command(host: &str, folder: &str, target: &str, apps: &[PathBuf], scratch: &Path) -> Result<Vec<String>, String> {
    let (host, folder) = (ssh_host(host)?, remote_folder(folder)?);
    let installed =
        |file: &str| apps.iter().find(|dir| dir.join(format!("{file}.app")).is_dir()).map(|dir| dir.join(format!("{file}.app")));
    if target == "terminal" && cfg!(target_os = "macos") {
        std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
        let file = scratch.join(format!("ssh-{}.command", crate::now()));
        std::fs::write(&file, format!("#!/bin/sh\nexec {}\n", ssh_command(host, folder)?)).map_err(|e| e.to_string())?;
        crate::sys::set_mode(&file, 0o700).map_err(|e| e.to_string())?;
        return Ok(vec!["/usr/bin/open".into(), "-a".into(), "Terminal".into(), file.to_string_lossy().into_owned()]);
    }
    let (_, file, _, how) =
        REMOTE_EDITORS.iter().find(|(_, _, bundle, _)| *bundle == target).ok_or("That app doesn't open a folder on another machine")?;
    let app = installed(file).ok_or("That app isn't one this folder opens in here")?;
    Ok(match how {
        Remote::Link(scheme) => vec!["/usr/bin/open".into(), format!("{scheme}://vscode-remote/ssh-remote+{host}{}", link_path(folder))],
        Remote::Cli => vec![app.join("Contents/MacOS/cli").to_string_lossy().into_owned(), format!("ssh://{host}{}", link_path(folder))],
    })
}

/// The command that runs `script` on `host` over SSH, in a terminal: Continue in Terminal on another machine's task.
pub fn ssh_run(host: &str, script: &str) -> Result<String, String> {
    Ok(format!("ssh -t -- {} {}", ssh_host(host)?, quoted(remote_folder(script)?)))
}
