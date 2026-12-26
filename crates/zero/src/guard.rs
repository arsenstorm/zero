//! `zero server check`: the agents' CLIs' hook before a shell command runs (Claude Code's and Codex's PreToolUse, read
//! from stdin). A dev server or a watcher started by hand, in the foreground or the background, is refused (exit 2)
//! with the `zero server` command to run instead, so Zero sees, sleeps and stops it: agents' own servers once ran a
//! Mac out of memory. Narrow on purpose, as a short command refused costs more than a server missed: only what runs
//! until stopped, at a command's place (not in an argument, a message or a heredoc), and never under `timeout`,
//! `zero`, or beside a `kill` (a server started, tried and stopped in one command).

use serde_json::Value;

pub fn check() -> ! {
    let mut input = vec![];
    let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut input);
    let input: Value = serde_json::from_slice(&input).unwrap_or(Value::Null);
    let tool = &input["tool_input"];
    // Codex may give the command as its argv.
    let command = match &tool["command"] {
        Value::String(text) => text.clone(),
        Value::Array(argv) => argv.iter().filter_map(Value::as_str).map(quoted).collect::<Vec<_>>().join(" "),
        _ => std::process::exit(0),
    };
    let cwd = input["cwd"].as_str().unwrap_or("");
    if let Some(why) = refusal(&command, cwd) {
        eprintln!("{why}");
        std::process::exit(2)
    }
    std::process::exit(0)
}

/// Why `command`, run in `cwd`, is refused: the `zero server` command to run instead. None for anything else.
pub fn refusal(command: &str, cwd: &str) -> Option<String> {
    let (server, folder) = found(command)?;
    let line = server.iter().map(|w| quoted(w)).collect::<Vec<_>>().join(" ");
    let name = name_for(folder.as_deref().unwrap_or(cwd));
    let mut at = folder.map(|f| format!(" --cwd {}", quoted(&f))).unwrap_or_default();
    // A port it's given is the one Zero waits on.
    if let Some(port) = port_of(&server) {
        at.push_str(&format!(" --port {port}"));
    }
    Some(format!(
        "Zero runs dev servers and watchers, so it can see, sleep and stop them. Run: zero server start {name}{at} -- {line}\n\
         It runs in this folder unless --cwd names another (a worktree too), sets $PORT and puts its port in {{port}} (a \
         server that ignores $PORT takes {{port}} in its own port flag), and outlives your turns: zero server list | logs \
         {name} | stop {name}. For a short check, run it under timeout: timeout 30 {line}"
    ))
}

/// The port `words` give their server: `PORT=N` before it, or `-p N`, `--port N`, `--port=N` after.
fn port_of(words: &[String]) -> Option<u16> {
    words.iter().enumerate().find_map(|(at, word)| {
        let value = match word.as_str() {
            "-p" | "--port" => words.get(at + 1).map(String::as_str),
            w => w.strip_prefix("PORT=").or_else(|| w.strip_prefix("--port=")),
        };
        value.and_then(|v| v.parse().ok())
    })
}

/// The server or watcher `command` starts, as words, and the folder a `cd` before it moved to.
fn found(command: &str) -> Option<(Vec<String>, Option<String>)> {
    let commands = simple_commands(command);
    let stopped = commands.iter().any(|c| c.words.first().is_some_and(|w| w == "kill"));
    let mut folder = None;
    for c in &commands {
        if c.words.first().is_some_and(|w| w == "cd") {
            folder = c.words.get(1).cloned();
            continue;
        }
        // Started, tried and killed in one command: it ends with it.
        if c.background && stopped {
            continue;
        }
        if let Some(server) = server(&c.words) {
            return Some((server, folder));
        }
    }
    None
}

/// Script names that run until stopped, in package.json and the like.
const SCRIPTS: [&str; 6] = ["dev", "start", "serve", "server", "preview", "watch"];

/// What a script named `dev:…` or `start:…` does once and ends.
const ONCE: [&str; 11] = ["seed", "migrate", "setup", "db", "build", "test", "lint", "clean", "reset", "check", "init"];

/// Programs whose `--watch` runs them until stopped.
const WATCHES: [&str; 13] =
    ["node", "jest", "vitest", "mocha", "rollup", "esbuild", "tsup", "babel", "sass", "tailwindcss", "postcss", "nodemon", "tsx"];

/// The script a package manager's arguments run: the first word past its flags (and a flag's value), `run`, and a
/// workspace's name. `npm install serve` runs `install`; `pnpm --filter web dev` runs `dev`.
fn script(args: &[String]) -> Option<&str> {
    let mut at = 0;
    while let Some(arg) = args.get(at) {
        match arg.as_str() {
            "--filter" | "-F" | "--prefix" | "-C" | "--cwd" | "--dir" | "-w" | "--workspace" | "workspace" => at += 2,
            "run" | "run-script" | "task" => at += 1,
            flag if flag.starts_with('-') => at += 1,
            word => return Some(word),
        }
    }
    None
}

/// The server `words` start, as the words to run it with: none when it isn't one.
fn server(words: &[String]) -> Option<Vec<String>> {
    let mut at = 0;
    // Prefixes that run what follows: an environment set for it is kept with it.
    let mut env = vec![];
    while let Some(word) = words.get(at) {
        match word.as_str() {
            "timeout" | "gtimeout" | "zero" => return None,
            "nohup" | "setsid" | "exec" | "time" | "command" | "sudo" | "disown" => at += 1,
            "nice" | "env" | "caffeinate" => {
                at += 1;
                while words.get(at).is_some_and(|w| w.starts_with('-')) {
                    at += if words[at] == "-n" || words[at] == "-u" { 2 } else { 1 };
                }
            }
            w if assignment(w) => {
                env.push(w.to_string());
                at += 1;
            }
            _ => break,
        }
    }
    let rest = words.get(at..).filter(|r| !r.is_empty())?;
    let (program, args) = (base(&rest[0]), &rest[1..]);
    if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help" | "-v" | "-V" | "--version")) {
        return None;
    }
    let positional: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with('-')).collect();
    let first = positional.first().copied();
    let has = |flag: &str| args.iter().any(|a| a == flag || a.starts_with(&format!("{flag}=")));
    let with_env = |words: &[String]| Some(env.iter().cloned().chain(words.iter().cloned()).collect());
    let serves = match program {
        // A shell's -c, a terminal multiplexer's window: the command inside.
        "sh" | "bash" | "zsh" | "dash" => {
            let at = args.iter().position(|a| a.starts_with('-') && !a.starts_with("--") && a.contains('c'))?;
            // One that changes folder first runs whole, so it still does (`bash -c 'cd web && bun run dev'`).
            return found(args.get(at + 1)?).and_then(|(s, folder)| if folder.is_some() { with_env(rest) } else { Some(s) });
        }
        "tmux"
            if args.iter().any(|a| {
                matches!(a.as_str(), "new" | "new-session" | "new-window" | "neww" | "split-window" | "splitw" | "send-keys" | "send")
            }) =>
        {
            return args.iter().find_map(|a| found(a).map(|(s, _)| s));
        }
        "screen" => {
            let mut at = 0;
            while args.get(at).is_some_and(|a| a.starts_with('-')) {
                at += if args[at].ends_with('S') { 2 } else { 1 };
            }
            return server(args.get(at..)?);
        }
        "npx" | "bunx" | "pnpx" => {
            let at = args.iter().position(|a| !a.starts_with('-'))?;
            return server(&args[at..]).and_then(|s| with_env(&s));
        }
        "npm" | "pnpm" | "yarn" | "bun" | "deno" if matches!(first, Some("x" | "dlx" | "exec")) => {
            let at = args.iter().position(|a| !a.starts_with('-') && !matches!(a.as_str(), "x" | "dlx" | "exec"))?;
            return server(&args[at..]).and_then(|s| with_env(&s));
        }
        // A package's script that runs until stopped (`npm run dev`, `bun dev`, `pnpm --filter web dev:api`), or watch mode.
        "npm" | "pnpm" | "yarn" | "bun" | "deno" | "turbo" | "nx" => {
            // `dev:api` serves, `dev:seed` and `start:migrate` run once.
            let long = |a: &str| {
                let once = a.split(':').nth(1).is_some_and(|then| ONCE.contains(&then));
                !once && SCRIPTS.iter().any(|s| a == *s || a.starts_with(&format!("{s}:")))
                    || a.ends_with(":serve")
                    || a.ends_with(":watch")
            };
            has("--watch") || script(args).is_some_and(long)
        }
        "python" | "python3" => {
            let module = args.iter().position(|a| a == "-m").and_then(|at| args.get(at + 1..));
            return match module {
                Some(module) => server(module).and_then(|_| with_env(rest)),
                None => (positional.windows(2).any(|w| w[0].ends_with("manage.py") && w[1] == "runserver")).then(|| with_env(rest))?,
            };
        }
        "http.server" | "uvicorn" | "gunicorn" | "hypercorn" | "daphne" | "nodemon" | "ts-node-dev" | "tsnd" | "http-server"
        | "live-server" | "browser-sync" | "json-server" | "webpack-dev-server" | "start-storybook" | "air" | "watchexec" | "entr"
        | "ngrok" | "serve" => true,
        "vite" => !matches!(first, Some("build" | "optimize")),
        "parcel" => !matches!(first, Some("build")),
        "next" | "nuxt" | "nuxi" | "astro" | "remix" | "svelte-kit" | "expo" => matches!(first, Some("dev" | "start" | "preview")),
        "react-scripts" => first == Some("start"),
        "webpack" => matches!(first, Some("serve" | "s")) || has("--watch"),
        "ng" => matches!(first, Some("serve" | "s")),
        "vue-cli-service" => first == Some("serve"),
        "gatsby" => matches!(first, Some("develop" | "serve")),
        "wrangler" | "netlify" | "vercel" | "storybook" => first == Some("dev"),
        "rails" => matches!(first, Some("s" | "server")),
        "foreman" | "overmind" => matches!(first, Some("start" | "s")),
        "flask" | "streamlit" => first == Some("run"),
        "hugo" => matches!(first, Some("server" | "serve")),
        "jekyll" => matches!(first, Some("serve" | "s")),
        "mkdocs" => first == Some("serve"),
        "jupyter" => matches!(first, Some("notebook" | "lab" | "server")),
        "caddy" => first == Some("run"),
        "cargo" => first == Some("watch"),
        "php" => has("-S") || positional[..] == ["artisan", "serve"],
        "tsc" => has("--watch") || has("-w"),
        // Waits on a pull request or a run, and ends: not a watcher.
        "gh" => false,
        _ => rest[0].ends_with("bin/dev") || WATCHES.contains(&program) && has("--watch"),
    };
    serves.then(|| with_env(rest))?
}

/// A command between `;`, `&&`, `||`, `|`, `&`, a newline or parentheses: its words, and whether `&` ends it.
#[derive(Debug, Default)]
struct Simple {
    words: Vec<String>,
    background: bool,
}

/// The simple commands in `text`, as a shell reads them closely enough: quotes, escapes, comments, redirections and
/// heredocs (their bodies left out, as they're text, not commands).
fn simple_commands(text: &str) -> Vec<Simple> {
    let chars: Vec<char> = text.chars().collect();
    let (mut all, mut now, mut word, mut quoted_word) = (vec![], Simple::default(), String::new(), false);
    let mut heredocs: Vec<(String, bool)> = vec![];
    let mut i = 0;
    let end_word = |now: &mut Simple, word: &mut String, quoted_word: &mut bool| {
        if !word.is_empty() || *quoted_word {
            now.words.push(std::mem::take(word));
        }
        *quoted_word = false;
    };
    let end = |all: &mut Vec<Simple>, now: &mut Simple, background: bool| {
        if !now.words.is_empty() {
            now.background = background;
            all.push(std::mem::take(now));
        }
    };
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' if i + 1 < chars.len() => {
                if chars[i + 1] != '\n' {
                    word.push(chars[i + 1]);
                }
                i += 2;
                continue;
            }
            '\'' => {
                let close = chars[i + 1..].iter().position(|&c| c == '\'').map_or(chars.len(), |p| i + 1 + p);
                word.extend(&chars[i + 1..close.min(chars.len())]);
                quoted_word = true;
                i = close + 1;
                continue;
            }
            '"' => {
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    word.push(chars[i]);
                    i += 1;
                }
                quoted_word = true;
                i += 1;
                continue;
            }
            '#' if word.is_empty() && !quoted_word => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            ' ' | '\t' => end_word(&mut now, &mut word, &mut quoted_word),
            '<' | '>' => {
                // A redirection: an fd before it (2>&1) and its target are no words. `<<WORD` starts a heredoc.
                if word.chars().all(|c| c.is_ascii_digit()) && !quoted_word {
                    word.clear();
                } else {
                    end_word(&mut now, &mut word, &mut quoted_word);
                }
                let start = i;
                while i < chars.len() && matches!(chars[i], '<' | '>' | '&' | '|' | '-') {
                    i += 1;
                }
                let op: String = chars[start..i].iter().collect();
                while i < chars.len() && matches!(chars[i], ' ' | '\t') {
                    i += 1;
                }
                // Its target: one word, quotes taken off.
                let mut target = String::new();
                while i < chars.len() && !matches!(chars[i], ' ' | '\t' | '\n' | ';' | '&' | '|' | '(' | ')' | '<' | '>') {
                    if !matches!(chars[i], '\'' | '"') {
                        target.push(chars[i]);
                    }
                    i += 1;
                }
                if op.starts_with("<<") && !op.starts_with("<<<") {
                    heredocs.push((target, op.ends_with('-')));
                }
                continue;
            }
            '\n' => {
                end_word(&mut now, &mut word, &mut quoted_word);
                end(&mut all, &mut now, false);
                // Each heredoc started on the line: its body, to the line that ends it.
                for (delimiter, tabs) in heredocs.drain(..) {
                    loop {
                        let from = i + 1;
                        let to = chars[from.min(chars.len())..].iter().position(|&c| c == '\n').map_or(chars.len(), |p| from + p);
                        let line: String = chars[from.min(chars.len())..to].iter().collect();
                        i = to;
                        let line = if tabs { line.trim_start_matches('\t') } else { &line };
                        if line == delimiter || i >= chars.len() {
                            break;
                        }
                    }
                }
            }
            ';' | '|' | '(' | ')' | '`' => {
                end_word(&mut now, &mut word, &mut quoted_word);
                end(&mut all, &mut now, false);
            }
            '$' if chars.get(i + 1) == Some(&'(') => {
                end_word(&mut now, &mut word, &mut quoted_word);
                end(&mut all, &mut now, false);
                i += 2;
                continue;
            }
            '&' => {
                end_word(&mut now, &mut word, &mut quoted_word);
                // `&>file`: a redirection, read as one next.
                if chars.get(i + 1) == Some(&'>') {
                    i += 1;
                    continue;
                }
                if chars.get(i + 1) == Some(&'&') {
                    end(&mut all, &mut now, false);
                    i += 2;
                    continue;
                }
                end(&mut all, &mut now, true);
            }
            _ => word.push(c),
        }
        i += 1;
    }
    end_word(&mut now, &mut word, &mut quoted_word);
    end(&mut all, &mut now, false);
    all
}

/// `NAME=value` before a command.
fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// A program by its name alone: `./node_modules/.bin/vite` is vite.
fn base(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

/// A server's name from its folder: lowercase letters, digits and hyphens.
fn name_for(folder: &str) -> String {
    let last = folder.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let name: String = last.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let name = name.trim_matches('-');
    if name.is_empty() { "web".into() } else { name.chars().take(40).collect::<String>().trim_end_matches('-').to_string() }
}

/// `arg` as one word for a shell: as it is when every character is plain, else in single quotes. `$PORT`, `{port}` and
/// `NAME=value` stay as they are, for the server's shell to read.
pub fn quoted(arg: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-${}".contains(c);
    if !arg.is_empty() && arg.chars().all(plain) {
        return arg.to_string();
    }
    format!("'{}'", arg.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::refusal;

    fn refused(command: &str) -> bool {
        refusal(command, "/work/my-app").is_some()
    }

    #[test]
    fn servers_and_watchers_started_by_hand_are_refused() {
        for command in [
            "npm run dev",
            "bun run dev &",
            "bun dev",
            "pnpm dev",
            "yarn start",
            "pnpm --filter web dev:api",
            "cd web && npm run dev",
            "cd web && PORT=3000 npm run dev > /tmp/dev.log 2>&1 &",
            "nohup npm run dev > dev.log 2>&1 &",
            "setsid npx vite --port 5173 &",
            "npx vite",
            "vite dev",
            "./node_modules/.bin/vite",
            "next dev -p 3001",
            "python3 -m http.server 8000",
            "python manage.py runserver",
            "bin/rails server",
            "rails s -p 3000",
            "bin/dev",
            "tsc --watch",
            "cargo watch -x run",
            "uvicorn app:app --reload",
            "tmux new-session -d -s web 'npm run dev'",
            "screen -dmS web npm run dev",
            "bash -lc 'cd web && bun run dev'",
            "sh -c \"npm start\" &",
            "docs=1; npm run dev & disown",
            "wrangler dev",
            "php -S localhost:8000",
            "jest --watch",
            "yarn workspace web dev",
            "nx run app:serve",
            "node --watch server.js",
            "npm run dev:web",
            "npm run dev:checkout",
        ] {
            assert!(refused(command), "refused: {command}");
        }
    }

    #[test]
    fn short_commands_and_mentions_are_left_alone() {
        for command in [
            "npm run build",
            "npm test",
            "npm install",
            "bun install && bun run build",
            "vite build",
            "next build",
            "cargo build --release",
            "zero server start web -- bun run dev",
            "zero server start web --cwd ../wt -- 'npm run dev -- --port {port}'",
            "zero heavy -- npm run build",
            "zero run 'npm run dev' --why 'the user's server'",
            "zero spawn \"run npm run dev and check it\" --label web",
            "zero send 01a2 \"started bun run dev\"",
            "git commit -m 'fix: npm run dev crashed'",
            "grep -rn \"vite dev\" src",
            "rg 'npm run dev' docs",
            "echo 'run npm run dev to start'",
            "cat > README.md <<'EOF'\nnpm run dev\nbun dev &\nEOF\ngit add README.md",
            "timeout 30 npm run dev",
            "npm run dev & sleep 5; curl -s localhost:5173; kill $!",
            "make 2>&1 | tail -20",
            "cargo test &> out.log",
            "sleep 300 && gh pr checks 42",
            "gh pr checks 42 --watch",
            "ls -la; pwd",
            "npm run dev --help",
            "npm install serve",
            "bun add -d preview",
            "rails db:migrate",
            "python3 script.py",
            "zero heavy -- cargo test &",
            "export PATH=\"$HOME/bin:$PATH\" && cargo test",
            "cat package.json | jq .scripts.dev",
            "bun test server",
            "pnpm --filter server build",
            "nx test server",
            "grep -rn -- \"--watch\" src",
            "kubectl get pods --watch",
            "tmux kill-session -t serve",
            "tmux ls",
            "npm run dev:seed",
            "pnpm start:migrate",
            "npm run dev:db:reset",
        ] {
            assert!(!refused(command), "left alone: {command}");
        }
    }

    #[test]
    fn the_refusal_gives_the_zero_server_command() {
        let why = refusal("cd ../wt && PORT=4000 bun run dev &", "/work/my-app").unwrap();
        assert!(why.contains("zero server start wt --cwd ../wt --port 4000 -- PORT=4000 bun run dev"), "{why}");
        let why = refusal("next dev -p 3001", "/work/site").unwrap();
        assert!(why.contains("zero server start site --port 3001 -- next dev -p 3001"), "{why}");
        let why = refusal("bash -lc 'npm run dev -- --host 0.0.0.0'", "/work/My App").unwrap();
        assert!(why.contains("zero server start my-app -- npm run dev -- --host 0.0.0.0"), "{why}");
        let why = refusal("bash -lc 'cd web && bun run dev'", "/work/site").unwrap();
        assert!(why.contains("zero server start site -- bash -lc 'cd web && bun run dev'"), "{why}");
    }

    #[test]
    fn quoting_keeps_an_argument_one_word_and_leaves_the_rest() {
        assert_eq!(super::quoted("dev"), "dev");
        assert_eq!(super::quoted("PORT=1"), "PORT=1");
        assert_eq!(super::quoted("$PORT"), "$PORT");
        assert_eq!(super::quoted("a b"), "'a b'");
        assert_eq!(super::quoted("it's"), "'it'\\''s'");
        assert_eq!(super::quoted(""), "''");
        assert_eq!(super::quoted("a;b"), "'a;b'");
        assert_eq!(super::quoted("*.ts"), "'*.ts'");
        assert_eq!(super::quoted("--port={port}"), "--port={port}");
    }
}
