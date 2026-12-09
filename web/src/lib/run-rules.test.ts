import { expect, test } from "bun:test";
import { firstWords, plainWords, withRunRule } from "./run-rules";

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
    "echo 'open",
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
