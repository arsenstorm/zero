import { expect, test } from "bun:test";
import { block, codeBlock, type Edit, link, newline, prefix, shortcut, wrap } from "./format";

// The text after an edit, with its selection marked « and ».
const after = (text: string, e: Edit | null) => {
  if (!e) return null;
  const out = text.slice(0, e.from) + e.insert + text.slice(e.to);
  return `${out.slice(0, e.select[0])}«${out.slice(e.select[0], e.select[1])}»${out.slice(e.select[1])}`;
};
// A selection marked « and » in the text.
const at = (marked: string) => {
  const start = marked.indexOf("«");
  const end = marked.indexOf("»") - 1;
  return { text: marked.replace("«", "").replace("»", ""), start, end };
};
const run = (marked: string, edit: (s: ReturnType<typeof at>) => Edit | null) => {
  const s = at(marked);
  return after(s.text, edit(s));
};

test("a wrap goes on, and a second press takes it off", () => {
  expect(run("a «word» b", (s) => wrap("**", s))).toBe("a **«word»** b");
  expect(run("a **«word»** b", (s) => wrap("**", s))).toBe("a «word» b");
  expect(run("a «» b", (s) => wrap("`", s))).toBe("a `«»` b");
});

test("a prefix replaces another on every line, and comes off when all have it", () => {
  expect(run("one\n«two\nthree»\nfour", (s) => prefix(() => "- ", s))).toBe("one\n- two\n- three«»\nfour");
  expect(run("- [ ] a\n## b«»", (s) => prefix(() => "# ", s))).toBe("- [ ] a\n# b«»");
  expect(run("«- a\n- b»", (s) => prefix(() => "- ", s))).toBe("a\nb«»");
  expect(run("«a\nb»", (s) => prefix((i) => `${i + 1}. `, s))).toBe("1. a\n2. b«»");
  expect(run("a\n«b\n»c", (s) => prefix(() => "> ", s))).toBe("a\n> b«»\nc");
});

test("a link selects its address, or its words when there were none", () => {
  expect(run("see «docs» now", link)).toBe("see [docs](«https://») now");
  expect(run("see «» now", link)).toBe("see [«text»](https://) now");
});

test("a code block around the lines, a block after the caret's line", () => {
  expect(run("a\nb«»\nc", codeBlock)).toBe("a\n```\n«b»\n```\nc");
  expect(run("a«»\nb", (s) => block("---", s))).toBe("a\n\n---\n\n«»b");
  expect(run("a«»", (s) => block("---", s))).toBe("a\n\n---\n\n«»");
});

test("Return continues a list, and ends it on an empty item", () => {
  expect(run("- a«»", newline)).toBe("- a\n- «»");
  expect(run("  9) a«»", newline)).toBe("  9) a\n  10) «»");
  expect(run("* [x] done«»", newline)).toBe("* [x] done\n* [ ] «»");
  expect(run("x\n- «»", newline)).toBe("x\n«»");
  expect(run("- [ ] «»", newline)).toBe("«»");
  expect(run("plain«»", newline)).toBeNull();
  expect(run("- «a»", newline)).toBeNull();
});

test("the Mac's shortcuts, by ⌘ on a Mac and Ctrl elsewhere", () => {
  const key = (key: string, code: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "shiftKey" | "altKey", boolean>>) => ({ key, code, metaKey: false, ctrlKey: false, shiftKey: false, altKey: false, ...mods });
  const s = at("«x»");
  expect(shortcut(key("b", "KeyB", { metaKey: true }), true)?.(s).insert).toBe("**x**");
  expect(shortcut(key("b", "KeyB", { ctrlKey: true }), true)).toBeNull();
  expect(shortcut(key("b", "KeyB", { ctrlKey: true }), false)?.(s).insert).toBe("**x**");
  expect(shortcut(key("X", "KeyX", { metaKey: true, shiftKey: true }), true)?.(s).insert).toBe("~~x~~");
  expect(shortcut(key("¡", "Digit2", { metaKey: true, altKey: true }), true)?.(s).insert).toBe("## x");
  expect(shortcut(key("*", "Digit8", { metaKey: true, shiftKey: true }), true)?.(s).insert).toBe("- x");
  expect(shortcut(key("c", "KeyC", { metaKey: true }), true)).toBeNull();
});
