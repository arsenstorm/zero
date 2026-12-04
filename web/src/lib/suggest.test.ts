import { expect, test } from "bun:test";
import { suggestions, take, wordAt } from "./suggest";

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
