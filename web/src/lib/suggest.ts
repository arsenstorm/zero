const SPACE = /\s/u;

// The composer's "/" and "@" suggestions, as the Mac's (ComposeField.trigger, Composer.suggest and accept): which word
// is being completed, what it offers, and the words once one is taken.

export interface Suggestion {
  detail?: string;
  insert: string;
  kind: "command" | "loop";
}

// The word at the caret when it starts with "/" or "@": `query` is what is typed before the caret, which the list
// matches; `start` and `end` hold the whole word, past the caret too, as a pick replaces all of it.
export interface Word {
  end: number;
  query: string;
  start: number;
  symbol: "/" | "@";
}

export function wordAt(
  text: string,
  caret: number,
  caretEnd = caret
): Word | null {
  if (caretEnd !== caret) {
    return null;
  }
  let start = caret;
  while (start > 0 && !SPACE.test(text[start - 1])) {
    start -= 1;
  }
  const symbol = text[start];
  if (start === caret || (symbol !== "/" && symbol !== "@")) {
    return null;
  }
  let end = caret;
  while (end < text.length && !SPACE.test(text[end])) {
    end += 1;
  }
  return { symbol, query: text.slice(start + 1, caret), start, end };
}

// Claude Code's own slash commands (the Mac's ClaudeCommands.builtIns). The CLI's skills and custom commands need an
// op zerod doesn't have yet.
export const COMMANDS: Suggestion[] = Object.entries({
  "add-dir": "Add a working directory",
  agents: "Manage subagents",
  clear: "Clear the conversation",
  compact: "Summarise the conversation to free context",
  config: "Open settings",
  context: "Show context use",
  cost: "Show usage and cost",
  doctor: "Check the installation",
  effort: "Set reasoning effort",
  export: "Export the conversation",
  help: "List commands",
  hooks: "Manage hooks",
  init: "Write a CLAUDE.md",
  login: "Sign in",
  logout: "Sign out",
  mcp: "Manage MCP servers",
  memory: "Edit memory files",
  model: "Switch model",
  permissions: "Manage permissions",
  plugin: "Manage plugins",
  resume: "Resume an earlier session",
  review: "Review a pull request",
  rewind: "Rewind the conversation",
  status: "Show status",
}).map(([name, detail]) => ({ kind: "command", insert: `/${name}`, detail }));

// What the word offers. "/": commands starting with the query, then those containing it, 8 at most. "@": every loop
// whose name or description has it.
export function suggestions(
  word: Word,
  loops: { name: string; description: string }[],
  commands = COMMANDS
): Suggestion[] {
  const q = word.query.toLowerCase();
  if (word.symbol === "@") {
    return loops
      .filter(
        (l) =>
          !q ||
          l.name.toLowerCase().includes(q) ||
          l.description.toLowerCase().includes(q)
      )
      .map((l) => ({
        kind: "loop",
        insert: `@${l.name}`,
        detail: l.description || "Loop",
      }));
  }
  const name = (s: Suggestion) => s.insert.slice(1).toLowerCase();
  return [
    ...commands.filter((s) => name(s).startsWith(q)),
    ...commands.filter((s) => !name(s).startsWith(q) && name(s).includes(q)),
  ].slice(0, 8);
}

// The whole word replaced by the pick, a space after it unless one follows already; the caret after that space.
export function take(text: string, word: Word, insert: string) {
  const spaced = word.end < text.length && SPACE.test(text[word.end]);
  const put = insert + (spaced ? "" : " ");
  return {
    text: text.slice(0, word.start) + put + text.slice(word.end),
    caret: word.start + put.length + (spaced ? 1 : 0),
  };
}
