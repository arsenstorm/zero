import { expect, test } from "bun:test";
import type { JSONContent } from "@tiptap/core";
import { docOf, manager, textOf } from "./padDoc";

const A_B_A_X = /^a\n\nb\n\n\| A.*\n\n```\nx\n\n\n\ny_z\n```\n$/su;

const hard = `Intro with snake_case_name and 2 * 3 * 4, a [ref link][r] and <kbd>K</kbd>.

[r]: https://example.com

<details>
<summary>More</summary>
Hidden
</details>

<!-- a note -->

## Steps

* one
* two
    * nested

| Kind | Count |
|:--|--:|
| Pads | 582 |

![The board](</tmp/a path/board.png>)

- [ ] open
- [x] done

\`\`\`ts
const a = 1;
\`\`\`

Last line, _italic_.
`;
const nodes = (text: string) => manager.parse(text).content ?? [];
const eq = (was: JSONContent[], now: JSONContent[]) => (a: number, b: number) =>
  JSON.stringify(was[a]) === JSON.stringify(now[b]);
const write = (text: string, change: (now: JSONContent[]) => JSONContent[]) => {
  const was = nodes(text);
  const now = change(structuredClone(was));
  return textOf(text, was.length, now, eq(was, now));
};
const head = (n: JSONContent) => n.type === "heading";
const para = (text: string): JSONContent => ({
  type: "paragraph",
  content: [{ type: "text", text }],
});

test("nothing changed, nothing rewritten", () => {
  expect(write(hard, (n) => n)).toBe(hard);
});

test("a block changed: every other block keeps its letters", () => {
  const out = write(
    hard,
    (n) => (
      (n[n.findIndex(head)] = {
        type: "heading",
        attrs: { level: 2 },
        content: [{ type: "text", text: "Moves" }],
      }),
      n
    )
  );
  expect(out).toBe(hard.replace("## Steps", "## Moves"));
});

test("a block added at the end, in the middle, at the start; one removed", () => {
  expect(write(hard, (n) => [...n, para("More.")])).toBe(`${hard}\nMore.\n`);
  expect(
    write(hard, (n) => n.flatMap((x) => (head(x) ? [para("More."), x] : [x])))
  ).toBe(hard.replace("## Steps", "More.\n\n## Steps"));
  expect(write(hard, (n) => [para("First."), ...n])).toBe(`First.\n\n${hard}`);
  expect(write(hard, (n) => n.filter((x) => !head(x)))).toBe(
    hard.replace("## Steps\n\n", "")
  );
  expect(write("", () => [para("First.")])).toBe("First.\n");
});

test("what's written: no marks it doesn't need, empty paragraphs left out", () => {
  expect(
    write("a\n", (n) => [
      ...n,
      { type: "paragraph" },
      para("snake_case_name at https://x.dev"),
      { type: "paragraph" },
    ])
  ).toBe("a\n\nsnake_case_name at https://x.dev\n");
  const table = nodes("| A | B |\n| - | - |\n| 1 | 2 |\n");
  expect(
    write("a\n", (n) => [
      ...n,
      para("b"),
      ...table,
      { type: "codeBlock", content: [{ type: "text", text: "x\n\n\n\ny_z" }] },
    ])
  ).toMatch(A_B_A_X);
});

test("HTML is kept to the letter, in a block that is written again too", () => {
  const text =
    "Press <kbd>K</kbd> now.\n\n<details>\n<summary>More</summary>\nHidden\n</details>\n";
  const was = nodes(text);
  expect(manager.serialize({ type: "doc", content: was }).trim()).toBe(
    text.trim()
  );
  expect(write(text, (n) => [para("First."), ...n])).toBe(`First.\n\n${text}`);
});

test("a picture's path with a space reads back as the picture", () => {
  const out = write("![The board](</tmp/a path/board.png>)\n", (n) => [
    ...n,
    para("x"),
  ]);
  const all = manager.serialize({ type: "doc", content: nodes(out) });
  expect(all).toContain("![The board](</tmp/a path/board.png>)");
  expect(JSON.stringify(nodes(all))).toBe(JSON.stringify(nodes(out)));
});

test("a wrapped paragraph reads as one; code keeps its lines", () => {
  expect(JSON.stringify(docOf("one\ntwo\n\n```\na\nb\n```\n").content)).toBe(
    JSON.stringify(docOf("one two\n\n```\na\nb\n```\n").content)
  );
});
