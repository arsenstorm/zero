//! zero-beta's web UI, built into its binary: web/dist's files as a table web.rs serves. Empty in any other build, or
//! before the UI is built (`--web DIR` serves a folder instead).

use std::path::{Path, PathBuf};

fn main() {
    // ZERO_WEB_DIST: another build of the UI's files (a check's), else web/dist.
    println!("cargo:rerun-if-env-changed=ZERO_WEB_DIST");
    let dist = std::env::var_os("ZERO_WEB_DIST")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist"));
    println!("cargo:rerun-if-changed=build.rs");
    let mut files = vec![];
    // Only a beta build watches web/dist: any other never rebuilds for the UI.
    if std::env::var_os("CARGO_FEATURE_BETA").is_some() {
        println!("cargo:rerun-if-changed={}", dist.display());
        // A zero-beta with no pages serves nothing: one built for running (release, `make beta`) is refused. A
        // check's (debug) is told, as its tests and `--web DIR` runs don't need them.
        if !dist.join("index.html").is_file() {
            let said =
                format!("{} has no index.html: build the web UI first (`cd web && bun run build`), or run `make beta`", dist.display());
            if std::env::var("PROFILE").as_deref() == Ok("release") {
                panic!("zero-beta: {said}");
            }
            println!("cargo:warning=zero-beta embeds no web UI: {said}");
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
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() { collect(&path, files) } else { files.push(path) }
    }
}
