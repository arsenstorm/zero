const TRAILING_NEWLINE = /\n$/u;
const DIFF_GIT = /^diff --git /mu;
const OLD_FILE_A = /^--- a\//mu;
const NEW_FILE_B = /^\+\+\+ b\//mu;
const OLD_FILE_LINE = /^--- /mu;
const NEW_FILE_LINE = /^\+\+\+ /mu;
const ADDED_LINE = /^\+(?!\+\+ )/u;
const REMOVED_LINE = /^-(?!-- )/u;

// A change as an agent's step or approval carries it, made into what the diff view draws. The CLIs say it three ways:
// Codex a unified diff's hunks (`@@ …`) for an update and the whole text for an add or a delete; Claude and ACP agents
// the text taken out and put in, as `-` and `+` lines with no hunk header.
export interface Change {
  path: string;
  kind: string;
  diff: string;
}
export type DiffInput =
  | { patch: string }
  | {
      old: { name: string; contents: string };
      new: { name: string; contents: string };
      snippet: boolean;
    };

export function diffInput({ path, kind, diff }: Change): DiffInput {
  const lines = diff.replace(TRAILING_NEWLINE, "").split("\n");
  if (lines.some((l) => l.startsWith("@@"))) {
    return { patch: headed(diff, path) };
  }
  const file = (contents: string) => ({ name: path, contents });
  if (kind === "add" || kind === "create") {
    return { old: file(""), new: file(diff), snippet: false };
  }
  if (kind === "delete") {
    return { old: file(diff), new: file(""), snippet: false };
  }
  if (diff && lines.every((l) => l.startsWith("-") || l.startsWith("+"))) {
    const side = (mark: string) =>
      lines
        .filter((l) => l.startsWith(mark))
        .map((l) => `${l.slice(1)}\n`)
        .join("");
    return { old: file(side("-")), new: file(side("+")), snippet: true };
  }
  return { old: file(""), new: file(diff), snippet: true };
}

// A patch as the diff view reads it: git's `a/` and `b/` are taken as a file's two names (a rename) unless a
// `diff --git` line says they're prefixes.
export function headed(patch: string, path: string): string {
  const text = patch.endsWith("\n") ? patch : `${patch}\n`;
  if (DIFF_GIT.test(text)) {
    return text;
  }
  if (OLD_FILE_A.test(text) && NEW_FILE_B.test(text)) {
    return `diff --git a/${path} b/${path}\n${text}`;
  }
  if (OLD_FILE_LINE.test(text) && NEW_FILE_LINE.test(text)) {
    return text;
  }
  return `--- ${path}\n+++ ${path}\n${text}`;
}

// The lines a change adds and removes, for its row: a patch's own marks; a file added whole, every line.
export function counts({ kind, diff }: Change) {
  if (!diff) {
    return { added: 0, removed: 0 };
  }
  const lines = diff.replace(TRAILING_NEWLINE, "").split("\n");
  const marked = (mark: RegExp) => lines.filter((l) => mark.test(l)).length;
  if (
    (kind === "add" || kind === "create") &&
    !lines.some((l) => l.startsWith("@@"))
  ) {
    return { added: lines.length, removed: 0 };
  }
  return { added: marked(ADDED_LINE), removed: marked(REMOVED_LINE) };
}
