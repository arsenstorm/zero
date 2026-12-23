import { expect, test } from "bun:test";
import {
  choicesOf,
  firstChoice,
  nextMine,
  ready,
  rewindable,
  summary,
  yours,
} from "./rewind";
import type { Item } from "./zero";

const kept = {
  messages: 3,
  snapshot: true,
  files: 2,
  changes: [
    { path: "a.ts", insertions: 4, deletions: 1 },
    { path: "b.ts", insertions: 0, deletions: 2 },
  ],
};
const lost = { messages: 1, snapshot: false };

test("what a rewind says it does, for each choice", () => {
  expect(summary(kept, "both")).toEqual({
    messages: "3 messages go",
    files: "2 files go back",
    list: true,
  });
  expect(summary(kept, "conversation")).toEqual({
    messages: "3 messages go",
    files: "Files stay",
    list: false,
  });
  expect(summary(kept, "files")).toEqual({
    messages: "The conversation stays",
    files: "2 files go back",
    list: true,
  });
  expect(summary({ ...kept, files: 0, changes: [] }, "both").files).toBe(
    "No files changed since"
  );
  expect(summary(lost, "conversation")).toEqual({
    messages: "1 message go",
    files: "Zero didn't keep the files for this message",
    list: false,
  });
});

test("without the folder kept, only the conversation; never while it works", () => {
  expect(choicesOf(lost).map((c) => c.id)).toEqual(["conversation"]);
  expect(choicesOf(kept).length).toBe(3);
  expect(firstChoice(kept)).toBe("both");
  expect(firstChoice(lost)).toBe("conversation");
  expect(ready(kept, "both", false, false)).toBe(true);
  expect(ready(lost, "files", false, false)).toBe(false);
  expect(ready(kept, "both", false, true)).toBe(false);
  expect(ready(kept, "both", true, false)).toBe(false);
  expect(ready(null, "conversation", false, false)).toBe(false);
});

test("your messages: not a worker's or Zero's", () => {
  const item = (id: string, type: "user" | "agent", text = "hi"): Item =>
    ({
      id,
      kind:
        type === "user" ? { type, text } : { type, text, finalAnswer: true },
      status: "done",
    }) as Item;
  const items = [
    item("u1", "user"),
    item("a1", "agent"),
    item("w1", "user", "<!-- from: worker -->\nDone"),
    item("u2", "user"),
    item("a2", "agent"),
  ];
  expect(yours(items).map((i) => i.id)).toEqual(["u1", "u2"]);
});

test("a rewind reaches your answer to an ask, not a worker's report", () => {
  const item = (id: string, text = "hi"): Item =>
    ({ id, kind: { type: "user", text }, status: "done" }) as Item;
  const items = [
    item("u1"),
    item(
      "z1",
      '<!-- from: zero -->\nThe user answered your ask b ("Ship it?"): Start now'
    ),
    item("w1", "<!-- from: worker -->\nDone"),
    item("u2"),
  ];
  expect(rewindable(items).map((i) => i.id)).toEqual(["u1", "z1", "u2"]);
  expect(yours(items).map((i) => i.id)).toEqual(["u1", "u2"]);
});

test("a reply's Rewind to here goes back to your next message after it, and has none at the end", () => {
  const item = (id: string, type: string, text = "hi"): Item =>
    ({ id, kind: { type, text }, status: "done" }) as Item;
  const items = [
    item("u1", "user"),
    item("a1", "agent"),
    item("w1", "user", "<!-- from: worker -->\nDone"),
    item("u2", "user"),
    item("a2", "agent"),
  ];
  expect(nextMine(items, "a1")).toBe("u2");
  expect(nextMine(items, "a2")).toBeUndefined();
  expect(nextMine(items, "gone")).toBeUndefined();
});
