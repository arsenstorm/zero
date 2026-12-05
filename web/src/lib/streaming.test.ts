import { expect, test } from "bun:test";
import { blockStarts, streaming } from "./streaming";

const before = "The files:\n\n";

test("a table is held back until the line under its head is whole", () => {
  for (const part of [
    "| File",
    "| File | Lines |",
    "| File | Lines |\n",
    "| File | Lines |\n| --- |",
    "| File | Lines |\n| --- | :",
  ]) {
    expect(streaming(before + part)).toBe("The files:");
  }
  expect(streaming(`${before}| File | Lines |\n| --- | --- |\n| a.rs`)).toBe(
    `${before}| File | Lines |\n| --- | --- |\n| a.rs`
  );
});

test("a table that opens the reply is held back too", () => {
  expect(streaming("| File | Lines |")).toBe("");
});

test("a | in a code block or within a paragraph is left alone", () => {
  expect(streaming("```sh\n\n| grep x")).toBe("```sh\n\n| grep x");
  expect(streaming("a | b")).toBe("a | b");
});

test("the marks before a held table are still closed", () => {
  expect(streaming("**Files\n\n| File")).toBe("**Files**");
});

test("an answer splits into blocks only where each draws as it would in the whole", () => {
  const split = (text: string) =>
    blockStarts(text).map((s, n, all) => text.slice(s, all[n + 1]));
  expect(split("One.\n\nTwo.\n\n## Three")).toEqual([
    "One.\n\n",
    "Two.\n\n",
    "## Three",
  ]);
  // A loose list stays one block, and a list item's own paragraph with it.
  expect(split("- a\n\n- b\n\n  more of b\n\nAfter.")).toEqual([
    "- a\n\n- b\n\n  more of b\n\n",
    "After.",
  ]);
  // A blank line inside a fence is the code's.
  expect(split("```ts\nconst a = 1;\n\nconst b = 2;\n```\n\nDone.")).toEqual([
    "```ts\nconst a = 1;\n\nconst b = 2;\n```\n\n",
    "Done.",
  ]);
  expect(split("1. one\n\n2. two")).toEqual(["1. one\n\n2. two"]);
});
