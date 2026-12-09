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
  expect(firstWords("git --no-pager log -C x")).toBe("git");
  expect(firstWords("git log -C x")).toBe("git log");
  expect(firstWords("bin/rspec spec/a_spec.rb")).toBe("bin/rspec");
});
