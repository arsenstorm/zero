// A task's folder for the mock: a git repo's HEAD and its working files, in memory, answering zerod's file ops
// (taskChanges, fileDiff, folder, file, watchFiles, unwatchFiles; PROTOCOL.md) and their `files` event. It holds what
// the views must draw: many files, a long diff, a binary, a renamed file, a huge file, ignored folders. `edit` is the
// fake agent changing a file mid-turn.

import type { ServerWebSocket } from "bun";
import { createTwoFilesPatch, structuredPatch } from "diff";
import { must } from "../src/lib/must";
import { COMMANDS } from "../src/lib/suggest";
import { type Json, textOf } from "./json";
import type { Socket } from "./server";

const TRAILING_SLASH = /\/$/u;
const INPUT_EDIT = /input\); \/\/ 1(?<edit> \(edit \d+\))?\n/u;

// A folder's entry, as zerod lists it.
interface Entry {
  ignored?: boolean;
  kind: "dir" | "file";
  name: string;
  size: number;
  status?: string | null;
}
const FOLDER = "/Users/you/Zero";
const TEXT_CAP = 48 * 1024;
const PATCH_CAP = 96 * 1024;
const CHUNK = 64 * 1024;
const REFUSED = "Not a file a device may read";

const binary = (bytes: number) =>
  new Uint8Array(bytes).map((_, i) => (i * 31) % 256);
const lines = (n: number, line: (i: number) => string) =>
  `${Array.from({ length: n }, (_, i) => line(i)).join("\n")}\n`;

const store = lines(1400, (i) => {
  if (i % 7 === 0) {
    return `export function step${i}(state: State, input: string): State {`;
  }
  return i % 7 === 6 ? "}" : `  state = reduce(state, "${i}", input); // ${i}`;
});
const fixtures = JSON.stringify(
  Array.from({ length: 30_000 }, (_, i) => ({
    id: i,
    name: `row ${i}`,
    tags: ["a", "b"],
    ok: i % 2 === 0,
  })),
  null,
  1
);
const util =
  "export const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));\nexport const sum = (xs: number[]) => xs.reduce((a, b) => a + b, 0);\n";

// HEAD's files, then the working folder's: what the agent changed.
const head = new Map<string, string | Uint8Array>([
  ["README.md", "# Zero\n\nA workspace for coding agents.\n"],
  [".gitignore", "node_modules/\ndist/\n*.log\n"],
  // Secret-looking (src/files/secret.ts): the page lists it, and shows it only on Show.
  [".env", "STRIPE_KEY=sk_test_not_a_real_key\n"],
  ["package.json", `{\n  "name": "zero-web",\n  "private": true\n}\n`],
  ["src/lib/store.ts", store],
  ["src/util.ts", util],
  ["docs/old.md", "# Old notes\n\nNothing here is true any more.\n"],
  ["assets/logo.png", binary(4096)],
  ["data/fixtures.json", fixtures],
  ["crates/zerod/src/main.rs", `fn main() {\n    println!("zerod");\n}\n`],
  ["crates/zerod/Cargo.toml", `[package]\nname = "zerod"\nversion = "0.1.0"\n`],
]);
for (let i = 0; i < 48; i += 1) {
  head.set(
    `src/components/Widget${String(i).padStart(2, "0")}.tsx`,
    `export function Widget${i}() {\n  return <div>${i}</div>;\n}\n`
  );
}
for (let i = 0; i < 12; i += 1) {
  head.set(
    `docs/guide/page-${i}.md`,
    `# Page ${i}\n\n${"Some words. ".repeat(40)}\n`
  );
}

const work = new Map(head);
work.set(
  "src/lib/store.ts",
  store
    .replace(
      'reduce(state, "3", input); // 3',
      'reduce(state, "3", input.trim()); // 3'
    )
    .replace(
      'reduce(state, "700", input); // 700',
      'reduce(state, "700", input); // 700\n  if (!state.ok) throw new Error("bad state");'
    )
    .replace('  state = reduce(state, "1390", input); // 1390\n', "")
    // A hunk every hundred lines: the diff is longer than the panel, so its scroll can be checked as the agent edits.
    .replace(/input\); \/\/ (?<hundreds>[1-9]|1[0-3])00\n/gu, (line) =>
      line.replace("input)", 'input ?? "")')
    )
);
work.set(
  "src/files/Panel.tsx",
  `import { useState } from "react";\n\nexport function Panel() {\n  const [open, setOpen] = useState(false);\n  return <button onClick={() => setOpen(!open)}>{open ? "Close" : "Open"}</button>;\n}\n`
);
work.delete("docs/old.md");
work.delete("src/util.ts");
work.set(
  "src/lib/util.ts",
  util.replace("Math.max(lo, n)", "Math.max(lo, Number.isNaN(n) ? lo : n)")
);
work.set("assets/logo.png", binary(5120));
// Every row changed: its patch is over the cap, so zerod says tooLarge.
work.set("data/fixtures.json", fixtures.replaceAll('"ok": true', '"ok": 1'));
work.set(
  "crates/zerod/src/main.rs",
  `fn main() {\n    let name = "zerod";\n    println!("{name}");\n}\n`
);
// Ignored: never listed unless asked.
const ignored = new Map<string, string | Uint8Array>([
  ["node_modules/react/index.js", "module.exports = {};\n"],
  ["dist/index.html", "<!doctype html>\n"],
  ["debug.log", "log\n"],
]);
const renamed = new Map([["src/lib/util.ts", "src/util.ts"]]);
// Changed since the turn's start (zerod's snapshot): the two the latest message touched.
const sinceTurn = new Set(["src/files/Panel.tsx", "crates/zerod/src/main.rs"]);

const huge = (a: unknown, b: unknown) =>
  typeof a === "string" &&
  typeof b === "string" &&
  a.length + b.length > 1_000_000;
const isBinary = (v: string | Uint8Array | undefined): v is Uint8Array =>
  v instanceof Uint8Array;
const size = (v: string | Uint8Array) =>
  isBinary(v) ? v.length : new TextEncoder().encode(v).length;

function status(path: string) {
  if (renamed.has(path)) {
    return "renamed";
  }
  if (!head.has(path)) {
    return "added";
  }
  if (!work.has(path)) {
    return "deleted";
  }
  const a = head.get(path),
    b = work.get(path);
  if (isBinary(a) || isBinary(b)) {
    return isBinary(a) && isBinary(b) && a.length === b.length
      ? null
      : "modified";
  }
  return a === b ? null : "modified";
}

function row(path: string) {
  const s = must(status(path), `The change to ${path}`);
  const from = renamed.get(path);
  const a = head.get(from ?? path),
    b = work.get(path);
  if (isBinary(a) || isBinary(b)) {
    return { path, status: s, insertions: 0, deletions: 0, binary: true };
  }
  if (huge(a, b)) {
    // ponytail: jsdiff is quadratic on a file this changed; line by line is enough for the mock's counts.
    const [x, y] = [(a as string).split("\n"), (b as string).split("\n")];
    const n = x.filter((l, i) => l !== y[i]).length;
    return { path, status: s, insertions: n, deletions: n, binary: false };
  }
  const { hunks } = structuredPatch(
    "a",
    "b",
    (a as string | undefined) ?? "",
    (b as string | undefined) ?? "",
    "",
    "",
    { context: 0 }
  );
  let insertions = 0,
    deletions = 0;
  for (const h of hunks) {
    for (const l of h.lines) {
      if (l[0] === "+") {
        insertions += 1;
      } else if (l[0] === "-") {
        deletions += 1;
      }
    }
  }
  return {
    path,
    status: s,
    ...(from && { from }),
    insertions,
    deletions,
    binary: false,
  };
}

// A renamed file's old path is part of its row, not a row of its own.
const changed = () =>
  [...new Set([...head.keys(), ...work.keys()])]
    .filter((p) => status(p) && ![...renamed.values()].includes(p))
    .sort();

// A path relative to the task's folder; refused as zerod refuses it (out of the folder, .git, a leading /).
function inside(path: unknown): string {
  const p = String(path ?? "");
  if (
    p.startsWith("/") ||
    p
      .split("/")
      .some((part) => part === ".." || part === ".git" || part === ".ssh")
  ) {
    throw new Error(REFUSED);
  }
  return p.replace(TRAILING_SLASH, "");
}

const watchers = new Map<ServerWebSocket<Socket>, Set<string>>();

// What "/" offers past the built-ins (zerod's files.rs `commands`): one of each source, a long description cut to its
// first sentence, and a project skill linking out of the folder, which comes by name alone.
const commands = [
  ...COMMANDS.map((c) => ({
    name: c.insert.slice(1),
    description: c.detail,
    source: "builtin",
  })),
  {
    name: "commit",
    description: "Write a one-line commit message",
    source: "user",
  },
  {
    name: "review-pr",
    description:
      "Review a pull request for correctness bugs, broken project rules and the cleanups the diff invites",
    source: "user",
  },
  {
    name: "deploy",
    description: "Ship the console to production",
    source: "project",
  },
  { name: "linked-skill", source: "project" },
  {
    name: "ponytail:ponytail",
    description: "Build the least that works",
    source: "plugin",
  },
];
// `mockFiles` (count): that many more paths after "@", deep folders and long names among them; 0 for the folder's own.
let manyFiles: string[] = [];
const manyAt = (i: number) =>
  i % 50 === 0
    ? `packages/very/deep/folder/that/goes/on/and/on/module-${i}/src/components/a-file-with-a-rather-long-name-${i}.tsx`
    : `packages/pkg-${i % 97}/src/${["lib", "components", "routes", "tests"][i % 4]}/file-${i}.ts`;

export const fileOps: Record<
  string,
  (ws: ServerWebSocket<Socket>, r: Json) => unknown
> = {
  commands: () => commands,
  // git's view: tracked and new, none ignored, 20,000 at most.
  files: () => [...work.keys(), ...manyFiles].slice(0, 20_000),
  // curl -d '{"op":"mockFiles","count":20000}' 127.0.0.1:<mock port>/op; reload the page (the page reads once a task).
  mockFiles: (_ws, r) => {
    manyFiles = Array.from({ length: Number(r.count ?? 20_000) }, (_, i) =>
      manyAt(i)
    );
    return manyFiles.length;
  },
  taskChanges: () => ({
    repo: true,
    folder: FOLDER,
    head: "60f0089",
    files: changed().map(row),
    turn: {
      item: "u-turn",
      files: changed()
        .filter((p) => sinceTurn.has(p))
        .map(row),
    },
  }),
  fileDiff: (_ws, r) => {
    const path = inside(r.path);
    const s = status(path);
    if (!s) {
      throw new Error("That file has no change.");
    }
    const from = renamed.get(path);
    const a = head.get(from ?? path),
      b = work.get(path);
    const base = { path, ...(from && { from }), status: s };
    if (isBinary(a) || isBinary(b)) {
      return { ...base, binary: true };
    }
    const oldText = (a as string | undefined) ?? "",
      newText = (b as string | undefined) ?? "";
    if (size(oldText) <= TEXT_CAP && size(newText) <= TEXT_CAP) {
      return { ...base, oldText, newText };
    }
    if (huge(oldText, newText)) {
      return { ...base, tooLarge: true };
    }
    const patch = createTwoFilesPatch(
      `a/${from ?? path}`,
      `b/${path}`,
      oldText,
      newText,
      "",
      "",
      { context: 3 }
    );
    return size(patch) <= PATCH_CAP
      ? { ...base, patch }
      : { ...base, tooLarge: true };
  },
  folder: (_ws, r) => {
    const path = inside(r.path);
    const prefix = path ? `${path}/` : "";
    const all = new Map<string, Entry>();
    const add = (file: string, value: string | Uint8Array, hidden: boolean) => {
      if (!file.startsWith(prefix)) {
        return;
      }
      const [name, ...rest] = file.slice(prefix.length).split("/");
      const kind = rest.length ? "dir" : "file";
      const entry: Entry = all.get(name) ?? {
        name,
        kind,
        size: 0,
        ...(hidden && { ignored: true }),
      };
      entry.size += kind === "file" ? size(value) : 0;
      if (kind === "file" && status(file)) {
        entry.status = status(file);
      }
      all.set(name, entry);
    };
    for (const [file, value] of work) {
      add(file, value, false);
    }
    if (r.ignored) {
      for (const [file, value] of ignored) {
        add(file, value, true);
      }
    }
    if (path && !all.size && !work.has(path)) {
      throw new Error("No such folder.");
    }
    // Folders first, then by name.
    const entries = [...all.values()].sort((x, y) => {
      if (x.kind === y.kind) {
        return x.name.localeCompare(y.name, undefined, { sensitivity: "base" });
      }
      return x.kind === "dir" ? -1 : 1;
    });
    const at = Number(r.at ?? 0);
    return {
      path,
      entries: entries.slice(at, at + 1000),
      ...(entries.length > at + 1000 && { more: at + 1000 }),
    };
  },
  file: (_ws, r) => {
    const path = inside(r.path);
    const value = work.get(path) ?? ignored.get(path);
    if (value === undefined) {
      throw new Error("No such file.");
    }
    if (isBinary(value)) {
      return { path, size: value.length, at: 0, binary: true };
    }
    const bytes = new TextEncoder().encode(value);
    const at = Number(r.at ?? 0);
    let to = Math.min(bytes.length, at + CHUNK);
    if (to < bytes.length) {
      to = bytes.lastIndexOf(10, to - 1) + 1 || to;
    }
    return {
      path,
      size: bytes.length,
      at,
      text: new TextDecoder().decode(bytes.slice(at, to)),
      ...(to < bytes.length && { more: to }),
    };
  },
  watchFiles: (ws, r) => {
    watchers.set(ws, (watchers.get(ws) ?? new Set()).add(textOf(r, "session")));
    return null;
  },
  unwatchFiles: (ws, r) => {
    watchers.get(ws)?.delete(textOf(r, "session"));
    return null;
  },
};

// The fake agent edits two files mid-turn (one a line near store.ts's top, which must not move the open diff's
// scroll), and the task's watchers hear of it, as zerod's debounced event says it.
let edits = 0;
export function edit(
  session: string,
  send: (ws: ServerWebSocket<Socket>, message: Json) => void
) {
  edits += 1;
  const storeFile = work.get("src/lib/store.ts") as string;
  work.set(
    "src/lib/store.ts",
    storeFile.replace(INPUT_EDIT, `input); // 1 (edit ${edits})\n`)
  );
  work.set(
    "src/files/Panel.tsx",
    `${work.get("src/files/Panel.tsx")}// edit ${edits}\n`
  );
  sinceTurn.add("src/lib/store.ts");
  const paths = ["src/lib/store.ts", "src/files/Panel.tsx"];
  for (const [ws, sessions] of watchers) {
    if (ws.readyState !== 1) {
      watchers.delete(ws);
    } else if (sessions.has(session)) {
      send(ws, { event: "files", session, paths });
    }
  }
}

// A step's or an approval's changes as the CLIs say them: Claude's edit (the lines taken out and put in), Codex's
// hunks, and a new file's whole text.
export const sampleChanges = [
  {
    path: "/Users/you/Zero/src/settings/Theme.tsx",
    kind: "update",
    diff: '-  const [dark, setDark] = useState(false);\n-  return <Toggle on={dark} onChange={setDark} />;\n+  const [theme, setTheme] = useState<"light" | "dark" | "system">("system");\n+  return <Select value={theme} options={["light", "dark", "system"]} onChange={setTheme} />;\n',
  },
  {
    path: "src/styles/tokens.css",
    kind: "update",
    diff: "@@ -12,6 +12,10 @@ :root {\n   --page: #fff;\n   --ink: #111;\n   --line: #e5e5e5;\n+}\n+@media (prefers-color-scheme: dark) {\n+  :root { --page: #1c1c1c; --ink: #eee; }\n+  :root { --line: #333; }\n }\n",
  },
  {
    path: "src/settings/theme.test.ts",
    kind: "add",
    diff: 'import { expect, test } from "bun:test";\n\ntest("system is the default", () => {\n  expect(defaultTheme()).toBe("system");\n});\n',
  },
];
