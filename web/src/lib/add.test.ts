import { expect, test } from "bun:test";
import { findPads, insertAt, mentionOf, padLink } from "./add";

test("a path as the agent reads it, a pad as its link", () => {
  expect(mentionOf("src/app.ts")).toBe("@src/app.ts");
  expect(mentionOf("docs/My notes.md")).toBe('"docs/My notes.md"');
  expect(
    padLink({
      id: "p1",
      title: "Plan",
      folder: "",
      link: "zero://pad/p1",
      updated: 1,
      workspace: "zero",
    })
  ).toBe("[Plan](zero://pad/p1)");
});

test("pads found by every word, latest first", () => {
  const pad = (id: string, title: string, folder: string, updated: number) => ({
    id,
    title,
    folder,
    link: `zero://pad/${id}`,
    updated,
    workspace: "zero",
  });
  const pads = [
    pad("a", "Launch plan", "Work", 1),
    pad("b", "Groceries", "Home", 3),
    pad("c", "Plan B", "Home", 2),
  ];
  expect(findPads(pads, "").map((p) => p.id)).toEqual(["b", "c", "a"]);
  expect(findPads(pads, "plan").map((p) => p.id)).toEqual(["c", "a"]);
  expect(findPads(pads, "plan home").map((p) => p.id)).toEqual(["c"]);
});

test("words in at the caret, spaced from the words beside them", () => {
  expect(insertAt("", 0, 0, "@a.ts")).toEqual({ text: "@a.ts", caret: 5 });
  expect(insertAt("look at", 7, 7, "@a.ts")).toEqual({
    text: "look at @a.ts",
    caret: 13,
  });
  expect(insertAt("look at please", 8, 8, "@a.ts")).toEqual({
    text: "look at @a.ts please",
    caret: 14,
  });
  expect(insertAt("see X now", 4, 5, "@a.ts")).toEqual({
    text: "see @a.ts now",
    caret: 9,
  });
});
