import { expect, test } from "bun:test";
import {
  COMMANDS,
  commandsOf,
  filesOf,
  matchFiles,
  sourcesReader,
  suggestions,
  take,
  wordAt,
} from "./suggest";

test("the word at the caret is completed only when it starts with / or @", () => {
  expect(wordAt("hi /com", 7)).toEqual({
    symbol: "/",
    query: "com",
    start: 3,
    end: 7,
  });
  expect(wordAt("@rev", 2)).toEqual({
    symbol: "@",
    query: "r",
    start: 0,
    end: 4,
  });
  expect(wordAt("a/b", 3)).toBeNull();
  expect(wordAt("hi ", 3)).toBeNull();
  expect(wordAt("/x", 1, 2)).toBeNull();
  expect(wordAt("/", 1)).toEqual({ symbol: "/", query: "", start: 0, end: 1 });
});

test("/ lists commands starting with the words first, then those containing them, 8 at most", () => {
  const got = suggestions(
    { symbol: "/", query: "co", start: 0, end: 3 },
    []
  ).map((s) => s.insert);
  expect(got).toEqual(["/compact", "/config", "/context", "/cost"]);
  expect(
    suggestions({ symbol: "/", query: "ex", start: 0, end: 3 }, []).map(
      (s) => s.insert
    )
  ).toEqual(["/export", "/context"]);
  expect(
    suggestions({ symbol: "/", query: "", start: 0, end: 1 }, [])
  ).toHaveLength(8);
});

test("@ lists loops by name or description", () => {
  const loops = [
    { name: "review", description: "Read the diff" },
    { name: "ship-check", description: "" },
  ];
  expect(
    suggestions({ symbol: "@", query: "", start: 0, end: 1 }, loops).map(
      (s) => s.detail
    )
  ).toEqual(["Read the diff", "Loop"]);
  expect(
    suggestions({ symbol: "@", query: "DIFF", start: 0, end: 5 }, loops).map(
      (s) => s.insert
    )
  ).toEqual(["@review"]);
});

test("taking one replaces the whole word, a space after it unless one follows", () => {
  expect(
    take(
      "run /co now",
      { symbol: "/", query: "co", start: 4, end: 7 },
      "/compact"
    )
  ).toEqual({ text: "run /compact now", caret: 13 });
  expect(
    take("/a|rs", { symbol: "/", query: "a", start: 0, end: 5 }, "/agents")
  ).toEqual({ text: "/agents ", caret: 8 });
});

test("/ lists zerod's commands in its order when it answers", () => {
  const commands = commandsOf([
    { name: "clear", description: "Clear the conversation" },
    { name: "commit", description: "Write a commit", source: "user" },
    { name: "ponytail:audit", description: null, source: "plugin" },
  ] as { name: string; description?: string | null }[]);
  const got = suggestions(
    { symbol: "/", query: "c", start: 0, end: 2 },
    [],
    commands
  );
  expect(got.map((s) => [s.insert, s.detail])).toEqual([
    ["/clear", "Clear the conversation"],
    ["/commit", "Write a commit"],
  ]);
  expect(
    suggestions({ symbol: "/", query: "aud", start: 0, end: 4 }, [], commands)
  ).toEqual([
    { kind: "command", insert: "/ponytail:audit", detail: undefined },
  ]);
});

test("@ lists loops, then files as the Mac ranks them, 8 at most", () => {
  const files = filesOf([
    "src/lib/suggest.ts",
    "docs/suggestions.md",
    "src/components/suggestions.tsx",
    "web/src/suggest/index.ts",
    "README.md",
    "s/u/g.ts",
  ]);
  const word = { symbol: "@" as const, query: "sug", start: 0, end: 4 };
  const got = suggestions(
    word,
    [{ name: "sugar", description: "" }],
    COMMANDS,
    files
  );
  expect(got.map((s) => s.insert)).toEqual([
    "@sugar",
    "@src/lib/suggest.ts",
    "@docs/suggestions.md",
    "@src/components/suggestions.tsx",
    "@web/src/suggest/index.ts",
    "@s/u/g.ts",
  ]);
  expect(got[1].kind).toBe("file");
  expect(matchFiles("", files)).toEqual([
    "s/u/g.ts",
    "README.md",
    "src/lib/suggest.ts",
    "docs/suggestions.md",
    "web/src/suggest/index.ts",
    "src/components/suggestions.tsx",
  ]);
  const many = filesOf(Array.from({ length: 30 }, (_, i) => `a/file-${i}.ts`));
  expect(matchFiles("file", many)).toHaveLength(8);
  expect(matchFiles("file", many)[0]).toBe("a/file-0.ts");
});

test("a keystroke over 20,000 paths is matched well within 25 ms", () => {
  const files = filesOf(
    Array.from(
      { length: 20_000 },
      (_, i) => `packages/pkg-${i % 97}/src/lib/deep/folder/file-${i}.ts`
    )
  );
  for (const q of ["f", "fi", "file-1", "pkgsrc", "zz"]) {
    matchFiles(q, files);
  }
  const times = [
    "p",
    "pk",
    "pkg",
    "f",
    "fi",
    "fil",
    "file",
    "file-19",
    "lbf",
  ].map((q) => {
    // The best of five, and a bound far over the 2 ms it takes: a busy runner slows some runs, code that got slow all.
    const runs = Array.from({ length: 5 }, () => {
      const at = performance.now();
      matchFiles(q, files);
      return performance.now() - at;
    });
    return Math.min(...runs);
  });
  expect(Math.max(...times)).toBeLessThan(25);
});

test("the sources are read once per task, again 30 s on, and a zerod without them leaves today's lists", async () => {
  let clock = 0;
  const asked: string[] = [];
  let seen = 0;
  let answers: Record<string, unknown> = {
    commands: [{ name: "commit", source: "user" }],
    files: ["a.ts"],
  };
  const ask = (op: string) => () => {
    asked.push(op);
    return op in answers
      ? Promise.resolve(answers[op])
      : Promise.reject(new Error(`Unknown op ${op}`));
  };
  const reader = sourcesReader(
    { commands: ask("commands"), files: ask("files") },
    () => {
      seen += 1;
    },
    () => clock
  );
  await reader.ahead(undefined, true);
  expect(asked).toEqual([]);
  const twice = Promise.all([
    reader.ahead("t1", false),
    reader.ahead("t1", false),
  ]);
  await twice;
  expect(asked).toEqual(["commands"]);
  expect(reader.get("t1")?.commands?.[0].insert).toBe("/commit");
  expect(reader.get("t1")?.files).toBeNull();
  // Files turned on: read at the next focus.
  await reader.ahead("t1", true);
  expect(asked).toEqual(["commands", "commands", "files"]);
  expect(reader.get("t1")?.files?.paths).toEqual(["a.ts"]);
  await reader.ahead("t1", true);
  expect(asked).toHaveLength(3);
  clock = 30_000;
  await reader.ahead("t1", true);
  expect(asked).toHaveLength(5);
  // An old zerod: nothing held, today's lists stay.
  answers = {};
  await reader.ahead("t2", true);
  expect(reader.get("t2")).toMatchObject({ commands: null, files: null });
  expect(seen).toBe(4);
});
