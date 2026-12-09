// The user's rules for commands (run_rules.rs): which runs Zero makes without a card, and which always get one. Pure:
// the page and the run card send them whole to `configure`.

export interface RunRule {
  // A command's first words, `bench` or `bin/production console`.
  words: string;
  // The workspace it holds in, by id; none, every workspace.
  workspace?: string | null;
}
export interface RunRules {
  ask: RunRule[];
  run: RunRule[];
}

// What zerod reads as one plain command (run_rules.rs `plain`), by an allowlist: ASCII letters and digits, blanks,
// quotes and `_ - . / : , @ % + =`. Nothing else, so nothing chains, pipes, redirects, expands or escapes.
const PLAIN = /^[A-Za-z0-9 \t'"_\-./:,@%+=]*$/u;
const SUBCOMMAND = /^[A-Za-z0-9_:-]+$/u;
const VERSION = /[0-9.]+$/u;
const TRAILING_SLASHES = /\/+$/u;

// A command's words when it is one plain command, quotes removed, as zerod splits it; null for any other (always a
// card, whatever the rules say). No `=` in the first word (an assignment) and no word starting with `=`.
export function plainWords(command: string): string[] | null {
  if (!PLAIN.test(command)) {
    return null;
  }
  const words: string[] = [];
  let word = "";
  let quote: string | null = null;
  let started = false;
  for (const c of command) {
    if (quote) {
      if (c === quote) {
        quote = null;
      } else {
        word += c;
      }
    } else if (c === "'" || c === '"') {
      quote = c;
      started = true;
    } else if (c === " " || c === "\t") {
      if (started) {
        words.push(word);
        word = "";
      }
      started = false;
    } else {
      word += c;
      started = true;
    }
  }
  if (quote) {
    return null;
  }
  if (started) {
    words.push(word);
  }
  const [first] = words;
  return first !== undefined &&
    !first.includes("=") &&
    !words.some((w) => w.startsWith("="))
    ? words
    : null;
}

// Programs that run other programs or code of their own, copied from run_rules.rs LAUNCHERS: a command that starts
// with one always gets a card, and zerod refuses a rule for it.
const LAUNCHERS = new Set([
  "sh",
  "bash",
  "zsh",
  "dash",
  "ksh",
  "mksh",
  "fish",
  "csh",
  "tcsh",
  "ash",
  "busybox",
  "env",
  "xargs",
  "exec",
  "eval",
  "source",
  ".",
  "command",
  "builtin",
  "nohup",
  "time",
  "timeout",
  "nice",
  "ionice",
  "sudo",
  "doas",
  "su",
  "sg",
  "chroot",
  "caffeinate",
  "script",
  "watch",
  "stdbuf",
  "unbuffer",
  "setsid",
  "flock",
  "arch",
  "xcrun",
  "sandbox-exec",
  "launchctl",
  "open",
  "screen",
  "tmux",
  "expect",
  "parallel",
  "ssh",
  "perl",
  "python",
  "ruby",
  "irb",
  "node",
  "nodejs",
  "deno",
  "bun",
  "php",
  "lua",
  "luajit",
  "tclsh",
  "wish",
  "osascript",
  "swift",
  "awk",
  "gawk",
  "mawk",
  "nawk",
  "npx",
  "bunx",
  "pnpx",
  "uvx",
  "pipx",
  "java",
  "jshell",
  "lldb",
  "gdb",
  "dtrace",
  "-",
  "noglob",
  "nocorrect",
  "repeat",
  "coproc",
  "vim",
  "nvim",
  "emacs",
  "rscript",
  "julia",
  "elixir",
  "pwsh",
  "nix",
  "mise",
  "direnv",
  "op",
  "doppler",
  "aws-vault",
]);
// Git's words that make it run a program (run_rules.rs GIT_RUNS), and its subcommands that run what they're given or
// change its config (GIT_SUBCOMMANDS).
const GIT_RUNS = ["pack", "exec", "pager", "ext-diff", "output", "textconv"];
const GIT_SUBCOMMANDS = new Set([
  "config",
  "bisect",
  "submodule",
  "rebase",
  "filter-branch",
  "difftool",
  "mergetool",
  "credential",
  "daemon",
  "instaweb",
]);
const GIT_ELSEWHERE = [
  "--git-dir",
  "--work-tree",
  "--exec-path",
  "--config-env",
  "--namespace",
];
// A word's last path part, lower case, as zerod compares programs.
const part = (word: string) =>
  word.replace(TRAILING_SLASHES, "").split("/").at(-1)?.toLowerCase() ?? "";

// Whether a plain command runs what Zero can't read (run_rules.rs `launches`): a shell, an interpreter or a launcher
// (`python3.12` as `python`); git sent to another folder or config before its subcommand; or git told to run a
// program or change its config.
export function launches(words: string[]): boolean {
  const program = part(words[0] ?? "");
  if (LAUNCHERS.has(program) || LAUNCHERS.has(program.replace(VERSION, ""))) {
    return true;
  }
  return program === "git" && gitRuns(words.slice(1));
}

function gitRuns(args: string[]) {
  const end = args.findIndex((w) => !w.startsWith("-"));
  const options = end < 0 ? args : args.slice(0, end);
  const moves = (w: string) =>
    w.startsWith("-c") ||
    w.startsWith("-C") ||
    GIT_ELSEWHERE.some((o) => w.startsWith(o));
  const runs = (w: string) =>
    w === "-O" || GIT_RUNS.some((r) => w.toLowerCase().includes(r));
  const subcommand = end < 0 ? "" : args[end].toLowerCase();
  return (
    options.some(moves) || args.some(runs) || GIT_SUBCOMMANDS.has(subcommand)
  );
}

// What "Always run commands starting with …" keeps: the first word, and the second when it reads as a subcommand
// (`bench run`, `git log`), never a flag or a path. Null for a command that isn't plain or that launches others.
export function firstWords(command: string): string | null {
  const words = plainWords(command);
  if (!words || launches(words)) {
    return null;
  }
  const [first, second] = words;
  return second && !second.startsWith("-") && SUBCOMMAND.test(second)
    ? `${first} ${second}`
    : first;
}

// The rules with one more run rule, unless the same one is there.
export function withRunRule(rules: RunRules, rule: RunRule): RunRules {
  const same = (r: RunRule) =>
    r.words === rule.words &&
    (r.workspace ?? null) === (rule.workspace ?? null);
  return rules.run.some(same) ? rules : { ...rules, run: [...rules.run, rule] };
}
