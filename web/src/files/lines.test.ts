import { expect, test } from "bun:test";
import { quote, selected } from "./lines";

const patch =
  "--- a/x.ts\n+++ b/x.ts\n@@ -10,4 +10,5 @@\n keep\n-gone\n+came\n+also\n same\n";

test("a patch's lines by side and number", () => {
  expect(selected({ patch }, { start: 10, end: 12, side: "additions" })).toBe(
    "keep\ncame\nalso"
  );
  expect(selected({ patch }, { start: 11, end: 11, side: "deletions" })).toBe(
    "gone"
  );
});

test("two texts and a file by line number, a range given backwards too", () => {
  expect(
    selected(
      { old: "a\nb\n", new: "a\nc\nd\n" },
      { start: 3, end: 2, side: "additions" }
    )
  ).toBe("c\nd");
  expect(
    selected(
      { old: "a\nb\n", new: "x\n" },
      { start: 2, end: 2, side: "deletions" }
    )
  ).toBe("b");
  expect(selected({ text: "one\ntwo\nthree" }, { start: 2, end: 3 })).toBe(
    "two\nthree"
  );
});

test("a quote names the file and lines, and its fence outlasts the text's backticks", () => {
  expect(quote("src/a.ts", { start: 4, end: 4 }, "let a = 1;")).toBe(
    "`src/a.ts` line 4:\n```\nlet a = 1;\n```"
  );
  expect(quote("a.md", { start: 1, end: 2 }, "```js\nx\n```", true)).toBe(
    "`a.md` lines 1–2 (removed):\n````\n```js\nx\n```\n````"
  );
});
