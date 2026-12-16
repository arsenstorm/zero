//! The standalone's web UI, built into its binary: web/dist's files as a table web.rs serves. Empty in any other build, or
//! before the UI is built (`--web DIR` serves a folder instead).

use std::path::{Path, PathBuf};

fn main() {
    // ZERO_WEB_DIST: another build of the UI's files (a check's), else web/dist.
    println!("cargo:rerun-if-env-changed=ZERO_WEB_DIST");
    let dist = std::env::var_os("ZERO_WEB_DIST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../web/dist"));
    println!("cargo:rerun-if-changed=build.rs");
    let mut files = vec![];
    // Only a standalone build watches web/dist: any other never rebuilds for the UI.
    if std::env::var_os("CARGO_FEATURE_STANDALONE").is_some() {
        watch(&dist);
        // A standalone with no pages serves nothing: one built for running (release, `make standalone`) is refused. A
        // check's (debug) is told, as its tests and `--web DIR` runs don't need them.
        if !dist.join("index.html").is_file() {
            let said = format!(
                "{} has no index.html: build the web UI first (`cd web && bun run build`), or run `make standalone`",
                dist.display()
            );
            if std::env::var("PROFILE").as_deref() == Ok("release") {
                panic!("zerod: {said}");
            }
            println!("cargo:warning=zerod embeds no web UI: {said}");
        }
        collect(&dist, &mut files);
    }
    let entries: String = files
        .iter()
        .map(|file| {
            let name = file.strip_prefix(&dist).unwrap().to_string_lossy().replace('\\', "/");
            println!("cargo:rerun-if-changed={}", file.display());
            format!("({name:?}, include_bytes!({:?}) as &[u8]),\n", file.canonicalize().unwrap())
        })
        .collect();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("web_files.rs");
    std::fs::write(out, format!("&[\n{entries}]")).unwrap();
    extension();
}

/// Zero for Chrome's link build, zipped by apps/chrome-link/build.sh (`make standalone` runs it): built into a standalone zerod,
/// which hands it to a paired page (browser.rs, `extensionZip`). Its version is the link manifest's, in every build.
fn extension() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let manifest = root.join("apps/chrome-link/manifest.json");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest).unwrap_or_default();
    let version = text.split("\"version\"").nth(1).and_then(|rest| rest.split('"').nth(1)).unwrap_or_default();
    println!("cargo:rustc-env=ZERO_EXTENSION_VERSION={version}");
    println!("cargo:rerun-if-env-changed=ZERO_EXTENSION_ZIP");
    let zip = std::env::var_os("ZERO_EXTENSION_ZIP").map(PathBuf::from).unwrap_or_else(|| root.join("build-beta/chrome.zip"));
    let standalone = std::env::var_os("CARGO_FEATURE_STANDALONE").is_some();
    if standalone {
        watch(&zip);
    }
    let embedded = match (standalone, zip.canonicalize()) {
        (true, Ok(zip)) => format!("Some(include_bytes!({zip:?}))"),
        _ => "None".into(),
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("extension_zip.rs");
    std::fs::write(out, embedded).unwrap();
}

/// Watches a path that exists. Cargo reruns a build script that watches a missing path on every build, and so rebuilds
/// zerod each time (a worktree has no build-beta/chrome.zip nor web/dist: a test run that changed nothing took
/// minutes), and a folder above it would be scanned whole, target folder included. So only a release build, which
/// `make standalone` makes once both exist, watches one that's missing.
fn watch(path: &Path) {
    if path.exists() || std::env::var("PROFILE").as_deref() == Ok("release") {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() { collect(&path, files) } else { files.push(path) }
    }
}
