import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { ops, tell } from "../../mock/server";

const TS_FILE = /\.tsx?$/u;
const TEST_TSX = /\.test\.tsx?$/u;
const CLOSING_BRACE_LINE = /\n {0,2}\}[,;]?\n/u;

// `make web` runs the pages on the mock alone: every op a page sends must be one the mock answers. The ops are read from
// the source, as literals where they are sent. A helper that takes the op as a variable is listed below, with how its
// callers name it; a new one fails the last test until it is listed.
const src = join(import.meta.dir, "..");
const files = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.isDirectory()) {
      return files(join(dir, e.name));
    }
    return TS_FILE.test(e.name) && !TEST_TSX.test(e.name)
      ? [join(dir, e.name)]
      : [];
  });
const sources = files(src).map((file) => ({
  file: file.slice(src.length + 1),
  text: readFileSync(file, "utf8"),
}));

// Where a variable is sent as the op, and how that file's callers of the helper name it.
const helpers: Record<string, RegExp> = {
  // The page's link as a caller (lib/add-machine.ts names each op it sends).
  "components/add-machine.tsx": /\.call\(\s*"(?<op>\w+)"/gu,
  "components/storage-settings.tsx": /\buseWalk(?:<[^>]*>)?\(\s*"(?<op>\w+)"/gu,
  "components/tasks-menu.tsx": /\bact\(\s*"(?<op>\w+)"/gu,
  "components/task-menu-parts.tsx": /\bact\(\s*"[^"]*",\s*"(?<op>\w+)"/gu,
  "lib/account.ts": /\bmac(?:<[^(]*?>)?\(\s*"(?<op>\w+)"/gu,
  "lib/zero.ts": /\bconnections\(\s*"(?<op>\w+)"/gu,
};
const sent = /\b(?:call|request)\(\s*"(?<op>\w+)"/gu;
const variable = /\b(?:call|request)\(\s*(?!")(?<op>[A-Za-z_]\w*)\s*[,)]/gu;

const named = (pattern: RegExp, text: string) =>
  [...text.matchAll(pattern)].map((m) => m[1]);

test("the mock answers every op the pages send", () => {
  const asked = new Set(
    sources.flatMap(({ file, text }) => [
      ...named(sent, text),
      ...(helpers[file] ? named(helpers[file], text) : []),
    ])
  );
  // `auth` is the socket's first message, which the mock checks before any op.
  asked.delete("auth");
  expect(asked.size).toBeGreaterThan(100);
  expect([...asked].filter((op) => !ops[op]).sort()).toEqual([]);
});

test("the mock's pad and later know every tool the pages use", () => {
  const mock = readFileSync(
    join(import.meta.dir, "../../mock/server.ts"),
    "utf8"
  );
  const cases = (from: string) => {
    const body = mock.slice(mock.indexOf(from));
    return new Set(
      named(
        /case "(?<op>\w+)"/gu,
        body.slice(0, body.search(CLOSING_BRACE_LINE))
      )
    );
  };
  for (const [tool, from] of [
    ["pad", "function padTool("],
    ["later", "  later: (_ws, r) =>"],
  ] as const) {
    const used = new Set(
      sources.flatMap(({ text }) =>
        named(
          new RegExp(`\\b(?:zero|this)\\.${tool}\\(\\s*"(\\w+)"`, "gu"),
          text
        )
      )
    );
    expect(used.size).toBeGreaterThan(3);
    expect([...used].filter((t) => !cases(from).has(t)).sort()).toEqual([]);
  }
});

test("each file that sends an op from a variable is listed with how its callers name it", () => {
  const places = sources
    .filter(({ text }) => named(variable, text).length)
    .map(({ file }) => file);
  expect(places.filter((file) => !helpers[file]).sort()).toEqual([]);
});

// As zerod's quiet subscriber (connection.rs): a task not opened comes as its summary, once per change beyond its seq;
// opened (`recent`), whole; left, a summary again. hello says so; an archived change comes whole either way.
test("the mock's quiet subscriber sends summaries of tasks not opened", () => {
  const heard: Record<string, unknown>[] = [];
  const ws = {
    data: { subscribed: false },
    send: (line: string) => heard.push(JSON.parse(line)),
  } as never;
  expect(ops.hello(null, {})).toMatchObject({
    events: ["browsers", "summary"],
  });
  ops.subscribe(ws, { summaries: true });
  heard.length = 0;
  const [first] = ops.list(null, {}) as { id: string }[];
  const s = (ops.recent(null, { session: first.id }) as { conversation: never })
    .conversation as { id: string; seq: number; title?: string };
  const item = { type: "status", status: "working" } as never;
  tell(ws, s as never, item);
  tell(ws, { ...s, seq: s.seq + 1 } as never, item);
  tell(ws, { ...s, title: "Renamed" } as never, item);
  expect(heard.map((m) => m.event)).toEqual(["summary", "summary"]);
  ops.recent(ws, { session: s.id });
  tell(ws, s as never, item);
  ops.leave(ws, { session: s.id });
  tell(ws, s as never, { type: "archived" } as never);
  expect(heard.map((m) => m.event)).toEqual([
    "summary",
    "summary",
    "change",
    "change",
  ]);
  ops.mockSummaries(null, { on: false });
  expect(ops.hello(null, {})).toMatchObject({ events: ["browsers"] });
  ops.mockSummaries(null, { on: true });
});
