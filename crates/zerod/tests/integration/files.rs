//! A task's folder as a device reads it (files.rs): every path resolved, links followed, and kept inside the task's
//! own folder; never a Zero folder, .git, or a store of credentials, even when the task's folder is the home.

use std::path::{Path, PathBuf};

use crate::common::temp_dir;
use zerod::files::resolve;

/// A home with a project in it, a link out of the project, and what's never read.
fn home(name: &str) -> PathBuf {
    let home = temp_dir(name).join("home");
    let write = |path: &str, text: &str| {
        let path = home.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(".ssh/id_ed25519", "private key");
    write(".zshrc", "export TOKEN=x");
    write("Library/Keychains/login.keychain-db", "keys");
    write("outside/secret.txt", "not the task's");
    write("project/a.txt", "one\n");
    write("project/sub/b.txt", "two\n");
    write("project/.git/config", "[remote] url = https://token@example.com");
    write("project/.aws/credentials", "aws");
    write("project/deep/.ssh/key", "key");
    write("project/.env", "the project's own");
    write(".zero-beta/zerod/signins.json", "{}");
    std::os::unix::fs::symlink(home.join("outside"), home.join("project/out")).unwrap();
    std::os::unix::fs::symlink(home.join("project/a.txt"), home.join("project/in")).unwrap();
    home
}

fn real(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap()
}

#[test]
fn a_path_resolves_inside_the_tasks_own_folder_only() {
    let home = home("files-inside");
    let project = home.join("project");
    assert_eq!(resolve(&project, &home, "a.txt"), Some(real(project.join("a.txt"))));
    assert_eq!(resolve(&project, &home, "sub/b.txt"), Some(real(project.join("sub/b.txt"))));
    assert_eq!(resolve(&project, &home, ""), Some(real(project.clone())), "the folder itself");
    assert_eq!(resolve(&project, &home, "in"), Some(real(project.join("a.txt"))), "a link that stays inside");
    assert_eq!(resolve(&project, &home, ".env"), Some(real(project.join(".env"))), "the project's own files");
    // Gone since (a deleted file's diff): its folder is checked.
    assert_eq!(resolve(&project, &home, "sub/gone.txt"), Some(real(project.join("sub")).join("gone.txt")));
    for refused in [
        "../outside/secret.txt",
        "sub/../a.txt",
        "/etc/passwd",
        "out/secret.txt",
        "out",
        ".git/config",
        ".git",
        ".aws/credentials",
        "deep/.ssh/key",
        "missing/gone.txt",
        "a.txt\0",
    ] {
        assert_eq!(resolve(&project, &home, refused), None, "{refused}");
    }
}

#[test]
fn a_task_in_the_home_reads_none_of_its_hidden_folders_or_library() {
    let home = home("files-home");
    assert_eq!(resolve(&home, &home, "project/a.txt"), Some(real(home.join("project/a.txt"))));
    for refused in [".ssh/id_ed25519", ".zshrc", "Library/Keychains/login.keychain-db", ".zero-beta/zerod/signins.json"] {
        assert_eq!(resolve(&home, &home, refused), None, "{refused}");
    }
    // Above the home: the same, through it.
    let above = home.parent().unwrap().to_path_buf();
    assert_eq!(resolve(&above, &home, "home/.ssh/id_ed25519"), None);
    assert_eq!(resolve(&above, &home, "home/project/a.txt"), Some(real(home.join("project/a.txt"))));
}

#[test]
fn no_task_folder_is_the_whole_disk_or_a_zero_folder() {
    let home = home("files-roots");
    assert_eq!(resolve(Path::new("/"), &home, "etc/hosts"), None);
    assert_eq!(resolve(&home.join(".zero-beta/zerod"), &home, "signins.json"), None);
    assert_eq!(resolve(&home.join("missing"), &home, "a.txt"), None);
}

/// A task may work in a folder no device may read: its folder is held to the rule as a whole, not only what's in it.
#[test]
fn a_task_working_in_a_folder_of_credentials_reads_none_of_it() {
    let home = home("files-cwd");
    std::fs::create_dir_all(home.join(".config/gh")).unwrap();
    std::fs::write(home.join(".config/gh/hosts.yml"), "oauth_token: x").unwrap();
    for (folder, path) in [
        (".ssh", "id_ed25519"),
        ("Library", "Keychains/login.keychain-db"),
        ("Library/Keychains", "login.keychain-db"),
        (".config/gh", "hosts.yml"),
        ("project/.git", "config"),
        ("project/.aws", "credentials"),
        ("project/deep/.ssh", "key"),
    ] {
        assert_eq!(resolve(&home.join(folder), &home, path), None, "{folder}/{path}");
        assert_eq!(resolve(&home.join(folder), &home, ""), None, "{folder} itself");
    }
}

/// The disk ignores case: a name in another case is still the folder it names.
#[test]
fn a_path_in_another_case_is_refused_as_its_own() {
    let home = home("files-case");
    let project = home.join("project");
    for refused in [".GIT/config", ".Git", ".AWS/credentials", "deep/.SSH/key"] {
        assert_eq!(resolve(&project, &home, refused), None, "{refused}");
    }
    for refused in [".SSH/id_ed25519", "LIBRARY/Keychains/login.keychain-db", ".Zero-Beta/zerod/signins.json"] {
        assert_eq!(resolve(&home, &home, refused), None, "{refused}");
    }
    assert_eq!(resolve(&home.join(".SSH"), &home, "id_ed25519"), None);
}
