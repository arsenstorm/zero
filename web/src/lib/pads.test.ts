import { expect, test } from "bun:test";
import { loopMentions, padAddresses, padHref, sectionsOf, slugOf, tickAt } from "./pads";

test("slugs as pads.rs makes them", () => {
  expect(slugOf("The plan: v2!")).toBe("the-plan-v2");
  expect(slugOf("Été 2026")).toBe("été-2026");
  const found = sectionsOf("# Plan\n```\n# not one\n```\n## Plan\n### Plan ###\n#nope\n## Next");
  expect(found.map((s) => s.slug)).toEqual(["plan", "plan-1", "plan-2", "next"]);
  expect(found.map((s) => [s.level, s.line])).toEqual([[1, 1], [2, 5], [3, 6], [2, 8]]);
});

test("a pad link becomes the page's address", () => {
  expect(padHref("zero://pad/8f3k2a")).toBe("/pads/8f3k2a");
  expect(padHref("zero://pad/8f3k2a#the-plan")).toBe("/pads/8f3k2a#the-plan");
  expect(padHref("https://example.com")).toBe("https://example.com");
});

test("a click ticks or clears the box on its line, and only there", () => {
  const text = "# T\n\n- [ ] a\n  1. [X] b\n> * [ ] c\n- [ ]not one\nplain [ ]";
  expect(tickAt(text, 3)).toBe("# T\n\n- [x] a\n  1. [X] b\n> * [ ] c\n- [ ]not one\nplain [ ]");
  expect(tickAt(text, 4)).toBe("# T\n\n- [ ] a\n  1. [ ] b\n> * [ ] c\n- [ ]not one\nplain [ ]");
  expect(tickAt(text, 5)).toBe("# T\n\n- [ ] a\n  1. [X] b\n> * [x] c\n- [ ]not one\nplain [ ]");
  expect(tickAt(text, 7)).toBeNull();
  expect(tickAt(text, 99)).toBeNull();
});

test("a bare pad address is a link, without its trailing full stop; one in a link or code stays", () => {
  const text = (value: string) => ({ type: "text", value });
  const tree = {
    type: "root",
    children: [
      { type: "paragraph", children: [text("See zero://pad/ab12#plan. And zero://pad/cd34")] },
      { type: "paragraph", children: [{ type: "link", url: "x", children: [text("zero://pad/ef56")] }, { type: "inlineCode", value: "zero://pad/gh78" }] },
    ],
  };
  padAddresses()(tree);
  expect(tree.children[0].children).toEqual([
    text("See "),
    { type: "link", url: "zero://pad/ab12#plan", children: [text("zero://pad/ab12#plan")] },
    text(". And "),
    { type: "link", url: "zero://pad/cd34", children: [text("zero://pad/cd34")] },
  ]);
  expect(tree.children[1].children[0]).toEqual({ type: "link", url: "x", children: [text("zero://pad/ef56")] });
});

test("an @name is marked for a loop's token; one in an address, a word or code isn't", () => {
  const text = (value: string) => ({ type: "text", value });
  const tree = { type: "root", children: [{ type: "paragraph", children: [text("Ask @triage, not me@x.com or @-x; "), { type: "inlineCode", value: "@triage" }] }] };
  loopMentions()(tree);
  expect(tree.children[0].children as unknown[]).toEqual([
    text("Ask "),
    { type: "text", value: "@triage", data: { hName: "span", hProperties: { dataLoop: "triage" } } },
    text(", not me@x.com or @-x; "),
    { type: "inlineCode", value: "@triage" },
  ]);
});
