import { expect, test } from "bun:test";
import { shownOf, shownText } from "./shown";

const list = { rows: [1], tasks: [2], workspaces: [3] };

test("what the page showed is kept within its bound: the open task goes first, then all of it", () => {
  const small = { ...list, conversations: { a: "x" }, earlier: { a: 2 } };
  expect(shownOf(shownText(small))).toEqual(small);
  const long = {
    ...list,
    conversations: { a: "x".repeat(1_000_000) },
    earlier: { a: 2 },
  };
  expect(shownOf(shownText(long))).toEqual({
    ...list,
    conversations: {},
    earlier: {},
  });
  expect(
    shownText({
      ...list,
      rows: ["x".repeat(1_000_000)],
      conversations: {},
      earlier: {},
    })
  ).toBeNull();
});

test("only the list's shape is read back", () => {
  expect(shownOf(null)).toBeNull();
  expect(shownOf("not json")).toBeNull();
  expect(shownOf(JSON.stringify({ rows: [] }))).toBeNull();
});

test("other machines' workspaces are kept with the list, so their tasks draw in the right workspace at once", () => {
  const kept = {
    ...list,
    conversations: {},
    earlier: {},
    macSpaces: { k: [4] },
  };
  expect(shownOf(shownText(kept))?.macSpaces).toEqual({ k: [4] });
});
