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
