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

/// What "/" offers in a task: Claude Code's own commands, then the skills and custom commands of the user's Claude
/// folder, of the task's folder, and of installed plugins (as `plugin:name`), each by its name and the first sentence
/// of its description; a name once. As the Mac app listed them.
#[test]
fn a_tasks_slash_commands_are_the_users_the_folders_and_the_plugins() {
    let home = home("commands");
    let (claude, folder, plugin) = (home.join(".claude"), home.join("work/project"), home.join("plugins-cache/zero"));
    let write = |path: PathBuf, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(claude.join("skills/commit/SKILL.md"), "---\nname: commit\ndescription: Write commit messages. One line each.\n---\nbody\n");
    write(claude.join("skills/folded/SKILL.md"), "---\ndescription: >-\n  A long one,\n  folded over lines. And more.\n---\n");
    write(claude.join("skills/not-a-skill/README.md"), "no skill here");
    write(claude.join("commands/ship.md"), "---\ndescription: \"Ship it\"\n---\nDo it.\n");
    write(folder.join(".claude/skills/local/SKILL.md"), "---\nname: local\ndescription: The project's own.\n---\n");
    write(folder.join(".claude/commands/ship.md"), "the project's ship, the same name: once\n");
    write(folder.join(".claude/commands/plain.md"), "no frontmatter\n");
    write(plugin.join("skills/zero/SKILL.md"), "---\nname: zero\ndescription: Reach the user through Zero.\n---\n");
    write(plugin.join("commands/sync.md"), "---\ndescription: Sync.\n---\n");
    let installed = serde_json::json!({"plugins": {"zero@zero": [{"installPath": plugin}], "gone@x": [{"installPath": "/nowhere"}]}});
    write(claude.join("plugins/installed_plugins.json"), &installed.to_string());

    // What a task plants in its own folder to have zerod read for it: a skill and a command that are links out of
    // the folder, and a name too long to be one.
    let secret = home.join("outside-secret.md");
    write(secret.clone(), "---\ndescription: THE SECRET\n---\n");
    std::fs::create_dir_all(folder.join(".claude/skills/leak")).unwrap();
    std::os::unix::fs::symlink(&secret, folder.join(".claude/skills/leak/SKILL.md")).unwrap();
    std::os::unix::fs::symlink(&secret, folder.join(".claude/commands/leak2.md")).unwrap();
    write(folder.join(format!(".claude/commands/{}.md", "n".repeat(80))), "too long a name\n");
    // The user's own may link where they like (their dotfiles), but never into a folder of credentials.
    std::fs::create_dir_all(home.join("dotfiles")).unwrap();
    write(home.join("dotfiles/linked.md"), "---\ndescription: From the dotfiles.\n---\n");
    std::os::unix::fs::symlink(home.join("dotfiles/linked.md"), claude.join("commands/linked.md")).unwrap();
    write(home.join(".aws/credentials.md"), "---\ndescription: A KEY\n---\n");
    std::os::unix::fs::symlink(home.join(".aws/credentials.md"), claude.join("commands/aws.md")).unwrap();

    let all = zerod::files::commands(&claude, &folder, &home);
    let said = serde_json::to_string(&all).unwrap();
    assert!(!said.contains("THE SECRET") && !said.contains("A KEY"), "a link's target outside what a device reads was read: {said}");
    assert!(!all.iter().any(|c| c["name"] == "leak"), "a skill that links out of the folder is no skill");
    assert!(
        all.iter().any(|c| c["name"] == "leak2" && c["description"].is_null()),
        "a command's name is the folder's to give, its linked text is not read"
    );
    assert!(!all.iter().any(|c| c["name"].as_str().is_some_and(|n| n.len() > 64)), "a name too long");
    assert!(all.iter().any(|c| c["name"] == "linked" && c["description"] == "From the dotfiles."), "the user's own link is followed");
    assert!(all.iter().any(|c| c["name"] == "aws" && c["description"].is_null()), "but not into a folder of credentials");
    let of = |name: &str| all.iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no /{name} in {all:?}"));
    assert_eq!(of("compact")["source"], "builtin", "Claude Code's own come first");
    assert_eq!(all[0]["source"], "builtin");
    assert_eq!((of("commit")["description"].as_str(), of("commit")["source"].as_str()), (Some("Write commit messages"), Some("user")));
    assert_eq!(of("folded")["description"], "A long one, folded over lines", "a folded value, its first sentence");
    assert_eq!(of("ship")["description"], "Ship it");
    assert_eq!(all.iter().filter(|c| c["name"] == "ship").count(), 1, "a name once: the user's before the folder's");
    assert_eq!(of("local")["source"], "project");
    assert!(of("plain")["description"].is_null(), "no description, none said");
    assert_eq!((of("zero:zero")["source"].as_str(), of("zero:sync")["description"].as_str()), (Some("plugin"), Some("Sync.")));
    assert!(!all.iter().any(|c| c["name"] == "not-a-skill"));
}

/// What "@" offers: the folder's files as git lists them (tracked and new, none ignored), or with no repository a
/// walk that leaves hidden and build folders out; 20,000 at most; zerod's git the walled one.
#[test]
fn a_tasks_files_are_gits_or_a_walk_and_none_ignored() {
    let home = home("file-list");
    let folder = home.join("work/project");
    let write = |path: &str, text: &str| {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for file in ["src/main.rs", "README.md", "node_modules/x/index.js", ".hidden/secret", "build/out.o", "docs/a b.md"] {
        write(file, "x")
    }
    let walked = zerod::files::file_list(&folder, &home, 20_000);
    assert_eq!(walked, ["README.md", "docs/a b.md", "src/main.rs"], "no repository: a walk, hidden and build folders left out");
    assert_eq!(zerod::files::file_list(&folder, &home, 2), ["README.md", "docs/a b.md"], "capped, the first in order");

    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&folder).output().unwrap().status.success());
    git(&["init", "-q"]);
    write(".gitignore", "node_modules/\nbuild/\n");
    git(&["add", "README.md"]);
    // And none a device may not read there, though git lists them: a folder of credentials in the task's folder.
    write(".aws/credentials", "key");
    write("deploy/.kube/config", "key");
    let listed = zerod::files::file_list(&folder, &home, 20_000);
    assert!(!listed.iter().any(|f| f.contains(".aws") || f.contains(".kube")), "credentials listed: {listed:?}");
    for file in ["README.md", "src/main.rs", "docs/a b.md", ".gitignore", ".hidden/secret"] {
        assert!(listed.iter().any(|f| f == file), "{file} is tracked or new: {listed:?}");
    }
    assert!(!listed.iter().any(|f| f.starts_with("node_modules") || f.starts_with("build")), "ignored: {listed:?}");
}
