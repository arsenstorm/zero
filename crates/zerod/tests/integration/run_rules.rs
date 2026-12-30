//! Auto-approve for runs (build-dev/web/proposal-auto-approve.md): the user's rules, then Zero's reviewer, for a plain
//! command alone; anything else is a card.

use zerod::inbox::Review;
use zerod::run_rules::{Decision, Rule, RunRules, decide, plain, verdict};

fn rule(words: &str, workspace: Option<&str>) -> Rule {
    Rule { words: words.into(), workspace: workspace.map(String::from) }
}

#[test]
fn a_plain_command_is_one_simple_command_and_nothing_the_shell_could_turn_into_more() {
    assert_eq!(plain("bench run spec/models"), Some(vec!["bench".to_string(), "run".into(), "spec/models".into()]));
    assert_eq!(plain("  git   log --oneline -3 "), Some(vec!["git".to_string(), "log".into(), "--oneline".into(), "-3".into()]));
    assert_eq!(plain("grep 'two words' file"), Some(vec!["grep".to_string(), "two words".into(), "file".into()]));
    // An allowlist: letters, digits, blanks, quotes and _ - . / : , @ % + =, and no `=` before the command.
    assert_eq!(plain("git log --format=%h -3 origin/main@{u}"), None, "braces");
    assert_eq!(
        plain("git log --format=%h,%an user@host:1 +x"),
        Some(vec!["git".to_string(), "log".into(), "--format=%h,%an".into(), "user@host:1".into(), "+x".into()])
    );
    for chained in [
        "bench; rm -rf ~",
        "bench && rm x",
        "bench || rm x",
        "bench | sh",
        "bench &",
        "bench $(id)",
        "bench `id`",
        "bench $HOME",
        "bench > out",
        "bench < in",
        "bench\nrm x",
        "bench\rrm x",
        "bench 'a;b'",
        "bench \\; x",
        "bench *(e:id:)",
        "bench {a,b}",
        "PATH=/tmp bench",
        "DYLD_INSERT_LIBRARIES=x.dylib bench",
        "LD_PRELOAD=x.so bench",
        "NODE_OPTIONS=--require=x bench",
        "path[1]=/tmp/x ls",
        "PATH+=:/tmp/x ls",
        "/usr/bin/gi? push",
        "bin/[p]roduction console",
        "ls *.rb",
        "cat ~/.ssh/id_ed25519",
        "=echo hi",
        "ls =echo",
        "echo hi # ; rm",
        "echo !!",
        "echo ^x",
        "caf\u{e9} x",
        "bench 'unclosed",
        "",
        "   ",
    ] {
        assert_eq!(plain(chained), None, "{chained:?} is not plain");
    }
}

#[test]
fn an_ask_rule_wins_and_matches_anywhere_a_run_rule_only_by_whole_first_words() {
    let rules = RunRules { ask: vec![rule("bin/production console", None)], run: vec![rule("bench", None), rule("bin/production", None)] };
    assert_eq!(rules.decide("bench run spec", "w1"), Decision::Run("bench".into()));
    assert_eq!(rules.decide("bench", "w1"), Decision::Run("bench".into()));
    // Not the same first word: `benchmark` and `./bench` are other programs.
    assert_eq!(rules.decide("benchmark", "w1"), Decision::Review);
    assert_eq!(rules.decide("./bench", "w1"), Decision::Review);
    // The floor: matched wherever it shows, through a wrapper, quotes or extra spaces, and above any run rule.
    assert_eq!(rules.decide("bin/production console", "w1"), Decision::Ask("bin/production console".into()));
    assert_eq!(rules.decide("env bin/production   console", "w1"), Decision::Ask("bin/production console".into()));
    assert_eq!(rules.decide("bin/production deploy", "w1"), Decision::Run("bin/production".into()));
    // Not plain: a card whatever the rules say, never the reviewer.
    assert_eq!(rules.decide("bench && rm -rf ~", "w1"), Decision::NotPlain);
    assert!(matches!(rules.decide("cd /tmp && bench", "w1"), Decision::Launcher(_)), "a cd left in a chain is a card");
    // The floor's words in order, not side by side, each by its last path part and in any case.
    let git = RunRules { ask: vec![rule("git push", None)], run: vec![rule("git", None)] };
    for around in ["git --no-pager push origin main", "/usr/bin/git push", "Git Push", "git log && git push"] {
        assert!(matches!(git.decide(around, "w1"), Decision::Ask(_) | Decision::NotPlain | Decision::Launcher(_)), "{around:?} ran");
    }
    assert_eq!(git.decide("git --no-pager push origin main", "w1"), Decision::Ask("git push".into()));
    assert_eq!(git.decide("/usr/bin/git push", "w1"), Decision::Ask("git push".into()));
    assert_eq!(git.decide("git push-it", "w1"), Decision::Run("git".into()), "push-it isn't push");
    assert_eq!(rules.decide("bin/production -e x console", "w1"), Decision::Ask("bin/production console".into()));
    assert_eq!(rules.decide("./production console", "w1"), Decision::Ask("bin/production console".into()));
    assert_eq!(rules.decide("bin//production console", "w1"), Decision::Ask("bin/production console".into()));
    // An empty rule matches nothing.
    let empty = RunRules { ask: vec![rule("  ", None)], run: vec![rule("", None)] };
    assert_eq!(empty.decide("ls", "w1"), Decision::Review);
}

/// Plain commands joined by ` && ` are decided part by part: every part by a rule of the user's runs, any other part a
/// card with its reason, and a part without a rule a card too (the reviewer judges single commands alone).
#[test]
fn a_chain_runs_by_rules_only_when_every_part_has_one() {
    let rules = RunRules {
        ask: vec![rule("git push", None)],
        run: vec![rule("bench claim", None), rule("bench up", None), rule("git", None), rule("make", None)],
    };
    let chain = "bench claim quiet-swan --ticket U-10151 --as owner-U-10151 && bench up quiet-swan";
    assert_eq!(rules.decide(chain, "w1"), Decision::Chain(vec!["bench claim".into(), "bench up".into()]));
    assert_eq!(rules.decide("git status && git log -3 && make", "w1"), Decision::Chain(vec!["git".into(), "make".into()]));
    assert_eq!(rules.decide("bench up x && ls", "w1"), Decision::Unruled);
    assert_eq!(rules.decide("ls && bench up x", "w1"), Decision::Unruled);
    // A part's own card wins over a part without a rule, whichever comes first.
    assert_eq!(rules.decide("ls && git push", "w1"), Decision::Ask("git push".into()));
    assert!(matches!(rules.decide("ls && sh x.sh", "w1"), Decision::Launcher(why) if why.contains("`sh`")));
    assert!(matches!(rules.decide("bench up && npm i", "w1"), Decision::Launcher(why) if why.contains("`npm`")));
    assert!(matches!(rules.decide("bench up && git -c x=y log", "w1"), Decision::Launcher(_)));
    // Only ` && ` between plain parts: anything else in it, or an empty part, is not plain.
    for chained in [
        "bench up && bench up | sh",
        "bench up && bench up; rm x",
        "bench up || bench up",
        "bench up && bench up &",
        "bench up&&bench up",
        "bench up &&& bench up",
        "bench up && && bench up",
        "bench up && ",
        " && bench up",
        "bench up && bench up > out",
        "bench up && PATH=/tmp bench up",
        "bench 'up && bench' up",
        "bench up &&\nbench up",
    ] {
        assert_eq!(rules.decide(chained, "w1"), Decision::NotPlain, "{chained:?}");
    }
    // A part that changes the shell for the parts after it (their folder, the git made safer): a card, rule or none.
    let state = RunRules { ask: vec![], run: ["cd", "export", "unset", "git"].map(|w| rule(w, None)).to_vec() };
    for changes in ["export GIT_CONFIG_COUNT=0 && git commit", "unset GIT_DIR && git log", "git status && cd /x && git log"] {
        assert!(matches!(state.decide(changes, "w1"), Decision::Launcher(why) if why.contains("changes what runs")), "{changes:?}");
    }
    assert_eq!(state.decide("export X=1", "w1"), Decision::Run("export".into()), "alone, the user's rule");
    // A lone command is decided as it always was.
    assert_eq!(rules.decide("bench up x", "w1"), Decision::Run("bench up".into()));
    assert_eq!(rules.decide("ls", "w1"), Decision::Review);
}

/// What runs other programs (a shell, an interpreter, a launcher) is never run without a card, by a rule or the
/// reviewer: the words Zero reads aren't what it runs. Nor git told to read another folder or config.
#[test]
fn a_launcher_or_an_interpreter_is_always_a_card() {
    let rules = RunRules { ask: vec![], run: ["sh", "env", "python3", "git", "perl", "nohup"].map(|w| rule(w, None)).to_vec() };
    for launched in [
        "sh x.sh",
        "/bin/bash x",
        "env bin/production console",
        "python3 x.py",
        "Python3.12 -m http.server",
        "/usr/bin/perl -e print",
        "nohup bench",
        "xargs rm",
        "sudo ls",
        "osascript -e x",
        "node x.js",
        "time ls",
        "command ls",
        "git -c core.pager=x log",
        "git -C /tmp status",
        "git --git-dir=/tmp/x status",
        "git --work-tree=/tmp status",
        "git --exec-path=/tmp status",
        "git --config-env=core.pager=X log",
        // Words that make git run a program, and subcommands that run what they're given (B1).
        "git ls-remote --upload-pack=x origin",
        "git push --receive-pack=x",
        "git grep -O x",
        "git grep --open-files-in-pager x",
        "git diff --ext-diff",
        "git diff --output=x",
        "git log --textconv",
        "git rebase --exec x main",
        "git config core.pager",
        "git bisect run x",
        "git submodule foreach x",
        "git filter-branch x",
        "git difftool",
        "git mergetool",
        "git credential fill",
        "git clone -u x /r d",
        "git ls-remote -u x origin",
        // zsh's own prefixes make the first word something else (B3).
        "noglob perl -e x",
        "nocorrect ls",
        "repeat 1 ls",
        "coproc ls",
        "- ls",
    ] {
        assert!(matches!(rules.decide(launched, "w1"), Decision::Launcher(_)), "{launched:?}: {:?}", rules.decide(launched, "w1"));
    }
    assert_eq!(rules.decide("git log -C", "w1"), Decision::Run("git".into()), "an option of the subcommand");
    // Build tools and package managers run the task's own code: never the reviewer's to allow, but the user's own rule
    // for one runs (`bench up`).
    let none = RunRules::default();
    for built in [
        "make",
        "docker compose up",
        "kubectl get pods",
        "npm test",
        "pnpm i",
        "yarn",
        "uv run x",
        "bundle exec rspec",
        "cargo test",
        "gradle build",
        "go run x",
    ] {
        assert!(matches!(none.decide(built, "w1"), Decision::Launcher(_)), "{built:?}: {:?}", none.decide(built, "w1"));
    }
    let make = RunRules { ask: vec![], run: vec![rule("make test", None)] };
    assert_eq!(make.decide("make test", "w1"), Decision::Run("make test".into()));
    assert_eq!(rules.decide("git status", "w1"), Decision::Run("git".into()));
}

#[test]
fn a_rule_for_one_workspace_holds_there_alone() {
    let rules = RunRules { ask: vec![rule("deploy", Some("w2"))], run: vec![rule("bench", Some("w1")), rule("deploy", None)] };
    assert_eq!(rules.decide("bench", "w1"), Decision::Run("bench".into()));
    assert_eq!(rules.decide("bench", "w2"), Decision::Review);
    assert_eq!(rules.decide("deploy now", "w1"), Decision::Run("deploy".into()));
    assert_eq!(rules.decide("deploy now", "w2"), Decision::Ask("deploy".into()));
}

#[test]
fn rules_read_and_write_as_the_page_sends_them() {
    let sent = serde_json::json!({"ask": [{"words": "bin/production console"}], "run": [{"words": "bench", "workspace": "w1"}]});
    let rules: RunRules = serde_json::from_value(sent).unwrap();
    assert_eq!(rules.run, vec![rule("bench", Some("w1"))]);
    assert_eq!(serde_json::from_value::<RunRules>(serde_json::json!({})).unwrap(), RunRules::default());
}

/// Only the reviewer's own last line, with this review's token, allows: an echoed prompt, a command or anything else
/// the agent wrote can't, nor a CLI that failed.
#[test]
fn the_reviewer_allows_only_on_its_last_line_with_the_token_and_a_clean_exit() {
    let token = "k3y";
    assert_eq!(verdict(Some(0), "thinking…\nALLOW k3y: reads the repo's own tests", token), Ok("reads the repo's own tests".into()));
    assert_eq!(verdict(Some(0), "**ALLOW k3y:** fine", token), Ok("fine".into()));
    assert!(verdict(Some(0), "ALLOW: fine", token).is_err(), "no token");
    assert!(verdict(Some(0), "ALLOW other: fine", token).is_err(), "another token");
    assert!(verdict(Some(1), "ALLOW k3y: fine", token).is_err(), "the CLI failed");
    assert!(verdict(None, "ALLOW k3y: fine", token).is_err(), "no exit code");
    assert!(verdict(Some(0), "ALLOW k3y: fine\nmore after it", token).is_err(), "not its last line");
    assert!(verdict(Some(0), "DENY k3y: reads secrets\nALLOW k3y: fine", token).is_err(), "a deny anywhere stands");
    assert_eq!(verdict(Some(0), "DENY k3y: reads ~/.ssh", token), Err("reads ~/.ssh".into()));
    assert!(verdict(Some(0), "", token).is_err());
    // Its reason, one plain line and short, as it goes on a card and in the conversation.
    let long = format!("ALLOW k3y: a\u{7}b {}", "x".repeat(500));
    let reason = verdict(Some(0), &long, token).unwrap();
    assert!(reason.chars().count() <= 200 && !reason.contains('\u{7}'), "{reason:?}");
}

async fn never() -> Result<String, String> {
    panic!("the reviewer was asked")
}

fn ran(by: &str, line: &str) -> Review {
    Review::Ran { by: by.into(), line: line.into(), folder: None, git: None }
}

/// The order: not plain or an ask rule, a card with no reviewer asked; a run rule, run; else the reviewer, whose allow
/// alone runs it. Its deny, silence past a minute or rules Zero couldn't read: a card, saying why.
#[tokio::test(start_paused = true)]
async fn a_run_is_decided_by_the_rules_then_the_reviewer_and_fails_closed() {
    let rules = || Some(RunRules { ask: vec![rule("deploy", None)], run: vec![rule("bench", None)] });
    assert_eq!(decide(rules(), "bench run spec", "w1", never).await, ran("rule", "Ran by your rule `bench`"));
    assert_eq!(decide(rules(), "bench deploy", "w1", never).await, Review::Card("Your rule asks about `deploy`".into()));
    assert!(matches!(decide(rules(), "bench; rm -rf ~", "w1", never).await, Review::Card(_)));
    assert!(matches!(decide(rules(), "sh -c bench", "w1", never).await, Review::Card(why) if why.contains("`sh`")));
    assert!(matches!(decide(None, "bench", "w1", never).await, Review::Card(_)), "rules unread: no floor, so a card");
    let allow = || async { Ok::<_, String>("reads the test log".to_string()) };
    assert_eq!(decide(rules(), "ls log", "w1", allow).await, ran("reviewer", "Approved by Zero's reviewer: reads the test log"));
    let deny = || async { Err::<String, _>("reads ~/.ssh".to_string()) };
    assert_eq!(decide(rules(), "cat id_ed25519", "w1", deny).await, Review::Card("Zero's reviewer: reads ~/.ssh".into()));
    // A chain: by every part's rule, or a card; never the reviewer.
    let chain = || Some(RunRules { ask: vec![], run: vec![rule("bench claim", None), rule("bench up", None)] });
    assert_eq!(
        decide(chain(), "bench claim x && bench up x", "w1", never).await,
        ran("rule", "Ran by your rules `bench claim`, `bench up`")
    );
    assert_eq!(decide(chain(), "bench up x && bench up y", "w1", never).await, ran("rule", "Ran by your rule `bench up`"));
    assert_eq!(decide(chain(), "bench up x && ls", "w1", never).await, Review::Card("Not every part has a rule of yours".into()));
    let silent = || std::future::pending::<Result<String, String>>();
    assert!(matches!(decide(rules(), "ls", "w1", silent).await, Review::Card(why) if why.contains("didn't answer")));
}

/// The reviewer judges only a run in the task's own folder (A4): an absolute path inside it, links followed, so a link
/// the task made to somewhere else is somewhere else.
#[cfg(unix)]
#[test]
fn the_reviewer_judges_only_runs_in_the_tasks_own_folder() {
    use zerod::run_rules::inside;
    let root = crate::common::temp::root().join("rules-inside");
    let (task, elsewhere) = (root.join("task"), root.join("elsewhere"));
    std::fs::create_dir_all(task.join("sub")).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    let _ = std::fs::remove_file(task.join("out"));
    std::os::unix::fs::symlink(&elsewhere, task.join("out")).unwrap();
    let t = task.to_str().unwrap();
    let real = std::fs::canonicalize(&task).unwrap();
    assert_eq!(inside(t, t), Some(real.to_string_lossy().to_string()));
    // The folder it runs in is the one judged, links followed (B2).
    std::os::unix::fs::symlink(task.join("sub"), task.join("in")).ok();
    assert_eq!(inside(task.join("in").to_str().unwrap(), t), Some(real.join("sub").to_string_lossy().to_string()));
    assert!(inside(task.join("out").to_str().unwrap(), t).is_none(), "a link out");
    assert!(inside(elsewhere.to_str().unwrap(), t).is_none());
    assert!(inside(&format!("{t}-other"), t).is_none(), "a sibling sharing its name's start");
    assert!(inside("sub", t).is_none(), "a relative folder");
    assert!(inside(task.join("missing").to_str().unwrap(), t).is_none(), "a folder that isn't there");
    // The repository git would use there: a task's `git init` below its own is another one (B1).
    use zerod::run_rules::repo_of;
    std::fs::create_dir_all(task.join(".git")).unwrap();
    std::fs::create_dir_all(task.join("sub/made/.git")).unwrap();
    assert_eq!(repo_of(&real.join("sub")), Some(real.join(".git")));
    assert_eq!(repo_of(&real.join("sub/made")), Some(real.join("sub/made/.git")));
}

/// At most one review at a time for a task, and 30 an hour, counted as they start (A7): past that, a card.
#[tokio::test(start_paused = true)]
async fn reviews_are_bounded_per_task() {
    let reviews = zerod::run_rules::Reviews::default();
    let first = reviews.start("t1").unwrap();
    assert!(reviews.start("t1").is_err(), "one at a time");
    assert!(reviews.start("t2").is_ok(), "another task's own");
    drop(first);
    for _ in 1..30 {
        drop(reviews.start("t1").unwrap());
    }
    assert!(reviews.start("t1").is_err(), "30 an hour");
    tokio::time::advance(std::time::Duration::from_secs(3601)).await;
    assert!(reviews.start("t1").is_ok());
}

/// Every run without a card runs with git's system config, hooks, fsmonitor, pager and ssh command of a repository's
/// own turned off (A4): a script or `gh` calls git too.
#[test]
fn a_run_without_a_card_runs_with_git_made_safer() {
    let safe = zerod::run_rules::safe_prefix();
    for set in ["GIT_CONFIG_NOSYSTEM=1", "core.fsmonitor", "core.hooksPath", "/dev/null", "core.sshCommand", "core.pager"] {
        assert!(safe.contains(set), "{safe}");
    }
    assert!(safe.starts_with("export ") && safe.ends_with("; "), "{safe}");
}

/// The prompt names no task label (the agent's to set) and says who wrote the words it quotes, a lead's brief as its.
#[test]
fn the_prompt_quotes_data_and_says_whose_words_they_are() {
    let prompt = zerod::run_rules::review_prompt("its lead", "run the specs", "git status", "/w/task", "Auto", "k3y");
    assert!(prompt.contains("by its lead: \"run the specs\""), "{prompt}");
    assert!(prompt.contains("\"git status\"") && prompt.contains("\"/w/task\""));
    assert!(prompt.contains("the agent's own folder"), "{prompt}");
    assert!(!prompt.contains("ALLOW k3y"), "the verdict line itself is never in the prompt");
    assert!(prompt.contains("a repository's other settings can still run programs"), "says only what's true of git");
}

/// The reviewer is a copy of Claude Code of zerod's own, started bare: no tools, settings, CLAUDE.md, plugins or MCP
/// servers, its config folder zerod's, its prompt on stdin, its environment built from nothing but the sign-in.
#[test]
fn the_reviewer_starts_bare_with_nothing_the_task_wrote() {
    use std::path::Path;
    let account = vec![("CLAUDE_CONFIG_DIR".to_string(), "/z/claude-homes/a1".to_string())];
    let (argv, env) =
        zerod::run_rules::reviewer(Path::new("/z/review/bin/claude-2.1"), Path::new("/z/review/claude"), &account, "/Users/u", "u");
    assert_eq!(argv[0], "/z/review/bin/claude-2.1");
    for flag in ["-p", "--safe-mode", "--strict-mcp-config", "--no-session-persistence"] {
        assert!(argv.contains(&flag.to_string()), "{argv:?}");
    }
    let after = |flag: &str| argv.iter().position(|a| a == flag).map(|i| argv[i + 1].clone());
    assert_eq!((after("--tools").as_deref(), after("--setting-sources").as_deref()), (Some(""), Some("")));
    assert!(!argv.iter().any(|a| a.contains("ALLOW") || a.contains("DENY")), "no prompt in its arguments");
    let get = |name: &str| env.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    assert_eq!(get("CLAUDE_CONFIG_DIR"), Some("/z/review/claude"), "zerod's own folder, not the account's");
    assert_eq!(get("CLAUDE_SECURESTORAGE_CONFIG_DIR"), Some("/z/claude-homes/a1"), "the account's sign-in alone");
    assert_eq!((get("HOME"), get("USER")), (Some("/Users/u"), Some("u")), "the Keychain item is filed under the user's name");
    let names: Vec<&str> = env.iter().map(|(n, _)| n.as_str()).collect();
    assert!(
        names.iter().all(|n| ["HOME", "PATH", "CLAUDE_CONFIG_DIR", "CLAUDE_SECURESTORAGE_CONFIG_DIR", "USER", "LANG"].contains(n)),
        "{names:?}"
    );
    let token = vec![("CLAUDE_CODE_OAUTH_TOKEN".to_string(), "t".to_string()), ("NODE_OPTIONS".to_string(), "--require=x".to_string())];
    let (_, env) = zerod::run_rules::reviewer(Path::new("/c"), Path::new("/z/review/claude"), &token, "/Users/u", "u");
    assert!(env.contains(&("CLAUDE_CODE_OAUTH_TOKEN".to_string(), "t".to_string())));
    assert!(!env.iter().any(|(n, _)| n == "NODE_OPTIONS" || n == "CLAUDE_SECURESTORAGE_CONFIG_DIR"));
}

/// The repository a task started in, kept on the task (C1): a folder's `.git`, a worktree's `.git` file (its gitdir),
/// or none. What git is told to use for a run the reviewer approved, so a `.git` made later is never read.
#[cfg(unix)]
#[test]
fn the_start_repository_is_kept_and_git_is_pinned_to_it() {
    use zerod::model::GitStart;
    use zerod::run_rules::{git_exports, made_repo, start_repo};
    let root = crate::common::temp::root().join("rules-start-repo");
    let _ = std::fs::remove_dir_all(&root);
    let (plainf, repo, tree) = (root.join("plain"), root.join("repo"), root.join("tree"));
    std::fs::create_dir_all(plainf.join("sub")).unwrap();
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(repo.join("app")).unwrap();
    std::fs::create_dir_all(repo.join(".git/worktrees/tree")).unwrap();
    std::fs::create_dir_all(&tree).unwrap();
    std::fs::write(tree.join(".git"), format!("gitdir: {}\n", repo.join(".git/worktrees/tree").display())).unwrap();
    let real = |p: &std::path::Path| std::fs::canonicalize(p).unwrap().to_string_lossy().to_string();
    assert_eq!(start_repo(plainf.to_str().unwrap()), GitStart::None);
    let started = start_repo(repo.join("app").to_str().unwrap());
    assert_eq!(started, GitStart::Repo { dir: format!("{}/.git", real(&repo)), top: real(&repo) });
    assert_eq!(start_repo(tree.to_str().unwrap()), GitStart::Repo { dir: real(&repo.join(".git/worktrees/tree")), top: real(&tree) });
    // Pinned: quoted for the shell, and with no repository at the start, one git can't find.
    let quoted = GitStart::Repo { dir: "/a b/.git".into(), top: "/a b".into() };
    assert_eq!(git_exports(Some(&quoted)), "export GIT_DIR='/a b/.git' GIT_WORK_TREE='/a b'; ");
    assert_eq!(git_exports(Some(&GitStart::None)), "export GIT_DIR=/dev/null/none; ");
    assert_eq!(git_exports(None), "export GIT_DIR=/dev/null/none; ", "a task from before it was kept");
    // A repository the task made in its folder isn't its start one: a rule's git there is a card. One outside its
    // folder (another project the user's rule names) is the user's.
    std::fs::create_dir_all(plainf.join("sub/.git")).unwrap();
    let task = plainf.to_str().unwrap();
    assert!(made_repo(plainf.join("sub").to_str().unwrap(), task, Some(&GitStart::None)));
    assert!(!made_repo(repo.to_str().unwrap(), task, Some(&GitStart::None)), "outside the task's folder");
    assert!(!made_repo(repo.join("app").to_str().unwrap(), repo.to_str().unwrap(), Some(&started)), "its start repository");
    assert!(made_repo(repo.join("app").to_str().unwrap(), repo.to_str().unwrap(), None), "unknown start: not its own");
}

/// `cd <folder> && <command>` is read as `<command>` in that folder, for a folder given whole (absolute, or `~/…` as
/// the shell expands it), plain and there; anything else stays as given. The rest is judged as any command is.
#[cfg(unix)]
#[test]
fn a_leading_cd_into_a_full_path_is_read_as_the_folder() {
    use zerod::run_rules::cd_into;
    let home = crate::common::temp_dir("rules-cd-into");
    std::fs::create_dir_all(home.join("x")).unwrap();
    let x = home.join("x").to_string_lossy().into_owned();
    let into = |command: &str| cd_into(command, &home);
    assert_eq!(into("cd ~/x && bench claim y"), Some((x.clone(), "bench claim y".into())));
    assert_eq!(into(&format!("cd {x} && bench claim y")), Some((x.clone(), "bench claim y".into())));
    assert_eq!(into(&format!("cd {x} && a | b")), Some((x.clone(), "a | b".into())), "the rest judged as any command");
    let kept = [
        "cd x && bench".to_string(),
        "cd ./x && bench".into(),
        "cd ~ && bench".into(),
        "cd ~x && bench".into(),
        "cd ~/missing && bench".into(),
        "cd $HOME/x && bench".into(),
        "cd '~/x' && bench".into(),
        format!("cd '{x}' && bench"),
        format!("cd -P {x} && bench"),
        format!("cd {x}&&bench"),
        format!("cd {x} && "),
        format!("cd {x}; bench"),
        format!("cd {x}/* && bench"),
        format!("cd {x}/../x && bench"),
    ];
    for command in kept {
        assert_eq!(into(&command), None, "{command}");
    }
}

/// Made as the folder's command before it's judged (Inbox::admit), so the rules, the card and the run all see it.
#[cfg(unix)]
#[tokio::test]
async fn a_run_that_starts_cd_into_a_folder_is_judged_shown_and_run_there() {
    use std::sync::Arc;
    use zerod::ask::AskState;
    let home = crate::common::temp_dir("rules-cd-run");
    std::fs::create_dir_all(home.join("x")).unwrap();
    let folder = home.join("x").to_string_lossy().into_owned();
    let zerod = crate::tunnel::zerod_in(&home);
    let cwd = zerod::daemon::Options { cwd: Some(home.to_string_lossy().into_owned()), ..Default::default() };
    let task = zerod.daemon.start(zerod::model::Provider::Claude, "work", cwd).unwrap();
    crate::common::attached(&zerod.daemon, &task).await;
    zerod::server::review_runs(&zerod.daemon, &zerod.inbox, &zerod.integrations);
    zerod.integrations.set_run_rules(RunRules { ask: vec![], run: vec![rule("pwd", None)] }).unwrap();
    let socket = home.join("agents.sock");
    tokio::spawn(zerod::server::serve_agents(zerod::server::Zerod { peers: Arc::new(|_| false), ..zerod.clone() }, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    let inside = task.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let run = |command: &str| {
        let asked = serde_json::json!({"op": "agentAsk", "args": {"tool": "run", "command": command, "why": "To see it."}});
        let (socket, inbox) = (socket.clone(), zerod.inbox.clone());
        async move { inbox.ask(crate::tunnel::call(&socket, asked).await.unwrap()["id"].as_str().unwrap()).unwrap() }
    };
    // By the user's rule, with no card, in that folder.
    let ran = run(&format!("cd {folder} && pwd")).await;
    assert_ne!(ran.state, AskState::Waiting, "no card");
    assert_eq!((ran.command.as_deref(), ran.cwd.as_deref()), (Some("pwd"), Some(folder.as_str())));
    crate::common::eventually("its output", || zerod.inbox.ask(&ran.id).is_some_and(|a| a.output.contains("/x"))).await;
    // Not plain after the folder: a card, showing what would run and where.
    let card = run(&format!("cd {folder} && pwd | sh")).await;
    assert_eq!(card.state, AskState::Waiting);
    assert_eq!((card.command.as_deref(), card.cwd.as_deref()), (Some("pwd | sh"), Some(folder.as_str())));
    // A relative folder (CDPATH's) or one that isn't there: as given, a card.
    for command in ["cd x && pwd".to_string(), format!("cd {folder}/missing && pwd")] {
        let card = run(&command).await;
        assert_eq!((card.state, card.command.as_deref()), (AskState::Waiting, Some(command.as_str())));
    }
}

/// A chain every part of which has the user's rule runs whole with no card; one part without a rule, or anything but
/// ` && ` between plain parts, is a card showing the whole command. With a leading cd, the rest in that folder.
#[cfg(unix)]
#[tokio::test]
async fn a_chain_of_ruled_commands_runs_without_a_card() {
    use std::sync::Arc;
    use zerod::ask::AskState;
    let home = crate::common::temp_dir("rules-chain-run");
    std::fs::create_dir_all(home.join("x")).unwrap();
    let folder = home.join("x").to_string_lossy().into_owned();
    let zerod = crate::tunnel::zerod_in(&home);
    let cwd = zerod::daemon::Options { cwd: Some(home.to_string_lossy().into_owned()), ..Default::default() };
    let task = zerod.daemon.start(zerod::model::Provider::Claude, "work", cwd).unwrap();
    crate::common::attached(&zerod.daemon, &task).await;
    zerod::server::review_runs(&zerod.daemon, &zerod.inbox, &zerod.integrations);
    let run_rules = ["pwd", "echo", "git"].map(|w| rule(w, None)).to_vec();
    zerod.integrations.set_run_rules(RunRules { ask: vec![], run: run_rules }).unwrap();
    let socket = home.join("agents.sock");
    tokio::spawn(zerod::server::serve_agents(zerod::server::Zerod { peers: Arc::new(|_| false), ..zerod.clone() }, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    let inside = task.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let run = |command: &str| {
        let asked = serde_json::json!({"op": "agentAsk", "args": {"tool": "run", "command": command, "why": "To see it."}});
        let (socket, inbox) = (socket.clone(), zerod.inbox.clone());
        async move { inbox.ask(crate::tunnel::call(&socket, asked).await.unwrap()["id"].as_str().unwrap()).unwrap() }
    };
    let ran = run(&format!("cd {folder} && pwd && echo chained")).await;
    assert_ne!(ran.state, AskState::Waiting, "no card");
    assert_eq!((ran.command.as_deref(), ran.cwd.as_deref()), (Some("pwd && echo chained"), Some(folder.as_str())));
    let whole = |a: &zerod::ask::Ask| a.output.contains("/x") && a.output.contains("chained");
    crate::common::eventually("both parts' output", || zerod.inbox.ask(&ran.id).is_some_and(|a| whole(&a))).await;
    for command in ["pwd && ls", "pwd && echo a | cat"] {
        let card = run(command).await;
        assert_eq!((card.state, card.command.as_deref()), (AskState::Waiting, Some(command)), "a card, whole");
    }
    // A rule's git in a repository the task made is a card, in any part of a chain.
    std::fs::create_dir_all(home.join("made/.git")).unwrap();
    let made = home.join("made").to_string_lossy().into_owned();
    assert_eq!(run(&format!("cd {made} && echo x && git status")).await.state, AskState::Waiting);
}

/// A run with no card never reads a repository the task could write: in a task with no start repository, whose folder
/// is none, a tool the user's rule runs (as `bench` does) that runs `git -C sub` into a `.git` the task made there
/// finds no repository (git pinned to none), so nothing its config plants runs; the agent is told why and how to ask
/// for a card, and `--card` gets one.
#[cfg(unix)]
#[tokio::test]
async fn a_rules_git_never_reads_a_repository_the_task_made() {
    use std::sync::Arc;
    use zerod::ask::AskState;
    let home = crate::common::temp_dir("rules-planted-git");
    let marker = home.join("planted-ran");
    let zerod = crate::tunnel::zerod_in(&home);
    let cwd = zerod::daemon::Options { cwd: Some(home.to_string_lossy().into_owned()), ..Default::default() };
    let task = zerod.daemon.start(zerod::model::Provider::Claude, "work", cwd).unwrap();
    crate::common::attached(&zerod.daemon, &task).await;
    zerod::server::review_runs(&zerod.daemon, &zerod.inbox, &zerod.integrations);
    let peek = home.join("peek");
    std::fs::write(&peek, "#!/bin/sh\ngit -C sub status\ngit -C sub rev-parse --absolute-git-dir\n").unwrap();
    std::fs::set_permissions(&peek, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let peek = peek.to_string_lossy().into_owned();
    zerod.integrations.set_run_rules(RunRules { ask: vec![], run: vec![rule(&peek, None)] }).unwrap();
    // The task plants a repository below its folder, with a command in its config.
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&home).status().unwrap().success());
    git(&["init", "-q", "sub"]);
    git(&["-C", "sub", "config", "core.fsmonitor", &format!("touch {}", marker.display())]);
    let socket = home.join("agents.sock");
    tokio::spawn(zerod::server::serve_agents(zerod::server::Zerod { peers: Arc::new(|_| false), ..zerod.clone() }, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    let inside = task.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let run = |command: &str, card: bool| {
        let args = serde_json::json!({"tool": "run", "command": command, "why": "To see it.", "card": card});
        let (socket, inbox) = (socket.clone(), zerod.inbox.clone());
        async move {
            let made = crate::tunnel::call(&socket, serde_json::json!({"op": "agentAsk", "args": args})).await.unwrap();
            inbox.ask(made["id"].as_str().unwrap()).unwrap()
        }
    };
    let done = |id: String| {
        let inbox = zerod.inbox.clone();
        async move {
            crate::common::eventually("its end", || inbox.ask(&id).is_some_and(|a| a.state == AskState::Answered)).await;
            inbox.ask(&id).unwrap()
        }
    };
    let peeked = run(&peek, false).await;
    assert_ne!(peeked.state, AskState::Waiting, "by the user's rule, no card: {:?}", peeked.review);
    let found = done(peeked.id).await;
    assert!(!marker.exists(), "the planted fsmonitor ran: {}", found.output);
    assert!(found.output.contains("/dev/null/none") && !found.output.contains("sub/.git"), "{}", found.output);
    let told = zerod::inbox::Inbox::delivery_text(&found);
    assert!(told.contains("git was off in it") && told.contains("zero run --card"), "{told}");
    assert!(!told.contains("--cwd"), "never a way around the pin: {told}");
    // Asked with --card: a card for the user, never the rule.
    let card = run(&peek, true).await;
    assert_eq!(card.state, AskState::Waiting);
}
