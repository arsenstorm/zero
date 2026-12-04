const SPACE = /\s/u;

// The composer's "/" and "@" suggestions, as the Mac's (ComposeField.trigger, Composer.suggest and accept): which word
// is being completed, what it offers, and the words once one is taken.

export interface Suggestion {
  detail?: string;
  insert: string;
  kind: "command" | "file" | "loop";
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

// Claude Code's own slash commands (the Mac's ClaudeCommands.builtIns): what "/" offers where zerod's `commands` can't
// answer (a zerod before it, a new task with no session yet).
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
// whose name or description has it, then the task's files that match (8 at most), as the Mac's.
export function suggestions(
  word: Word,
  loops: { name: string; description: string }[],
  commands = COMMANDS,
  files?: Files | null
): Suggestion[] {
  const q = word.query.toLowerCase();
  if (word.symbol === "@") {
    const named: Suggestion[] = loops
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
    return files
      ? [
          ...named,
          ...matchFiles(q, files).map(
            (path): Suggestion => ({ kind: "file", insert: `@${path}` })
          ),
        ]
      : named;
  }
  const name = (s: Suggestion) => s.insert.slice(1).toLowerCase();
  return [
    ...commands.filter((s) => name(s).startsWith(q)),
    ...commands.filter((s) => !name(s).startsWith(q) && name(s).includes(q)),
  ].slice(0, 8);
}

// zerod's `commands`, in its order (built-ins, then the user's, the project's, the plugins'), as rows.
export const commandsOf = (
  list: { name: string; description?: string | null }[]
): Suggestion[] =>
  list.map((c) => ({
    kind: "command",
    insert: `/${c.name}`,
    detail: c.description ?? undefined,
  }));

// A task's files, lowered once when they come so a keystroke only compares (20,000 under 8 ms).
export interface Files {
  lower: string[];
  names: string[];
  paths: string[];
  shortest: string[];
}
export function filesOf(paths: string[]): Files {
  const lower = paths.map((p) => p.toLowerCase());
  return {
    paths,
    lower,
    names: lower.map((p) => p.slice(p.lastIndexOf("/") + 1)),
    shortest: [...paths].sort((a, b) => a.length - b.length).slice(0, 8),
  };
}

const inOrder = (needle: string, hay: string) => {
  let at = 0;
  for (const c of needle) {
    at = hay.indexOf(c, at) + 1;
    if (!at) {
      return false;
    }
  }
  return true;
};

// Where a path ranks for the query, as the Mac's ProjectFiles.match: the name starting with it, then the name containing
// it, then the path containing it, then its letters in order; none, -1.
function rankOf(q: string, name: string, path: string) {
  if (name.startsWith(q)) {
    return 0;
  }
  if (name.includes(q)) {
    return 1;
  }
  if (path.includes(q)) {
    return 2;
  }
  return inOrder(q, path) ? 3 : -1;
}

// The best `limit` paths by rank, shorter first within a rank. Kept as the list is read, never the whole list sorted.
export function matchFiles(q: string, files: Files, limit = 8): string[] {
  if (!q) {
    return files.shortest.slice(0, limit);
  }
  // Each kept as [score, path]: the rank, then the length (no path is a million characters).
  const best: [number, string][] = [];
  const { lower, names, paths } = files;
  for (let i = 0; i < paths.length; i += 1) {
    const rank = rankOf(q, names[i], lower[i]);
    const score = rank * 1_000_000 + paths[i].length;
    if (rank < 0 || (best.length === limit && score >= best[limit - 1][0])) {
      continue;
    }
    if (best.length === limit) {
      best.pop();
    }
    let at = best.length;
    while (at > 0 && best[at - 1][0] > score) {
      at -= 1;
    }
    best.splice(at, 0, [score, paths[i]]);
  }
  return best.map((b) => b[1]);
}

// "/" and "@" for a task, from zerod (`commands`, `files`), read ahead as its box takes the focus: once per task, again
// on a focus 30 s on (the Mac's ProjectFiles cache). A zerod without them, or one that refuses, leaves today's lists.
// When it was read, and whether files were asked then.
export interface Sources {
  asked: boolean;
  at: number;
  commands: Suggestion[] | null;
  files: Files | null;
}
const STALE = 30_000;
type Read = (session: string) => Promise<unknown>;
export function sourcesReader(
  ask: { commands: Read; files: Read },
  changed: () => void,
  now = Date.now
) {
  const held = new Map<string, Sources>();
  const read = (op: keyof typeof ask, session: string) =>
    ask[op](session).catch(() => null);
  return {
    get: (session: string | undefined) =>
      session ? held.get(session) : undefined,
    // `files` only when "@" offers them (the setting).
    async ahead(session: string | undefined, files: boolean) {
      if (!session) {
        return;
      }
      const had = held.get(session);
      if (had && now() - had.at < STALE && (had.asked || !files)) {
        return;
      }
      const at = now();
      // Held at once, so a second focus while this reads asks nothing.
      held.set(session, {
        commands: null,
        files: null,
        ...had,
        at,
        asked: files,
      });
      const [commands, paths] = await Promise.all([
        read("commands", session),
        files ? read("files", session) : null,
      ]);
      held.set(session, {
        at,
        asked: files,
        commands: Array.isArray(commands) ? commandsOf(commands) : null,
        files: Array.isArray(paths) ? filesOf(paths) : null,
      });
      changed();
    },
  };
}

// Files after "@" (the Mac's suggestFiles): off unless turned on, kept in this browser.
const FILES_KEY = "zero.suggestFiles";
export const suggestsFiles = () =>
  typeof localStorage !== "undefined" &&
  localStorage.getItem(FILES_KEY) === "on";
export function setSuggestsFiles(on: boolean) {
  if (on) {
    localStorage.setItem(FILES_KEY, "on");
  } else {
    localStorage.removeItem(FILES_KEY);
  }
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
