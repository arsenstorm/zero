import { expect, test } from "bun:test";
import { firstWords, launches, plainWords, withRunRule } from "./run-rules";

test("a rule's first words: the command's first, and a subcommand after it", () => {
  expect(firstWords("bench run spec/a_spec.rb")).toBe("bench run");
  expect(firstWords("git log --oneline")).toBe("git log");
  expect(firstWords("cat notes.md")).toBe("cat");
  expect(firstWords("ls -la")).toBe("ls");
  expect(firstWords("'git' \"status\"")).toBe("git status");
});

test("only a plain command has words, as zerod reads it", () => {
  expect(plainWords("git commit -m 'a b'")).toEqual([
    "git",
    "commit",
    "-m",
    "a b",
  ]);
  for (const not of [
    "ls; rm x",
    "a && b",
    "a | b",
    "echo $HOME",
    "echo `x`",
    "a > b",
    "a\nb",
    "a \\ b",
    "(a)",
    "FOO=1 make",
    "PATH+=/x make",
    "echo =ls",
    "echo 'open",
    "ls *.md",
    "ls ~/notes",
    "echo #x",
    "rm !(a)",
    "echo ünïcode",
    "a\tb\u00a0c",
    "",
  ]) {
    expect(plainWords(not)).toBeNull();
    expect(firstWords(not)).toBeNull();
  }
});

test("a run rule is added once", () => {
  const rules = { ask: [], run: [{ words: "bench", workspace: "zero" }] };
  expect(withRunRule(rules, { words: "bench", workspace: "zero" })).toBe(rules);
  expect(withRunRule(rules, { words: "bench" }).run).toHaveLength(2);
});

test("only letters, digits, blanks, quotes and _ - . / : , @ % + = are plain", () => {
  expect(
    plainWords("git log --format=%h,%an user@host:path/a_b-c.d +1")
  ).toEqual(["git", "log", "--format=%h,%an", "user@host:path/a_b-c.d", "+1"]);
});

test("a shell, an interpreter or a launcher is never offered as a rule", () => {
  for (const command of [
    "sh build.sh",
    "bash -lc make",
    "zsh x",
    "env make",
    "xargs rm",
    "sudo make install",
    "python3 tool.py",
    "python3.12 -m pip",
    "/usr/bin/python foo",
    "node index.js",
    "ruby x.rb",
    "perl -e 1",
    "osascript -e x",
    "npx vite",
    "git -C /elsewhere log",
    "git -c core.pager=less log",
    "git --git-dir=/x status",
  ]) {
    expect(launches(plainWords(command) ?? [])).toBe(true);
    expect(firstWords(command)).toBeNull();
  }
  expect(firstWords("git log -C x")).toBe("git log");
  expect(firstWords("bin/rspec spec/a_spec.rb")).toBe("bin/rspec");
});

test("zerod's newer launchers, and git told to run a program or change its config, are never offered", () => {
  for (const command of [
    "- make",
    "noglob rm a",
    "nocorrect ls",
    "repeat 3 ls",
    "coproc ls",
    "vim notes.md",
    "nvim notes.md",
    "emacs x",
    "Rscript a.R",
    "julia a.jl",
    "elixir a.exs",
    "pwsh -c x",
    "nix run x",
    "mise exec x",
    "direnv exec . x",
    "op run -- x",
    "doppler run x",
    "aws-vault exec prod",
    "git log --ext-diff",
    "git diff --output=/tmp/x",
    "git grep -O x",
    "git log --textconv",
    "git upload-pack .",
    "git --exec-path=/x log",
    "git --no-pager log",
    "git config core.pager less",
    "git bisect run make",
    "git submodule foreach x",
    "git rebase --exec make main",
    "git filter-branch x",
    "git difftool",
    "git mergetool",
    "git credential fill",
    "git daemon",
    "git instaweb",
  ]) {
    expect([command, launches(plainWords(command) ?? [])]).toEqual([
      command,
      true,
    ]);
    expect(firstWords(command)).toBeNull();
  }
});

test("a build tool is still offered: the reviewer never allows it, the user's rule runs it", () => {
  expect(firstWords("make test")).toBe("make test");
  expect(firstWords("cargo test -p zerod")).toBe("cargo test");
  expect(firstWords("npm run build")).toBe("npm run");
  expect(firstWords("docker compose up")).toBe("docker compose");
  expect(firstWords("git log --oneline")).toBe("git log");
  expect(firstWords("git status")).toBe("git status");
});
