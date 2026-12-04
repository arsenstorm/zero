import { expect, test } from "bun:test";
import { type At, type Key, keyGoes } from "./typing";

const key = (key: string, held: Partial<Key> = {}): Key => ({ key, meta: false, ctrl: false, alt: false, composing: false, ...held });
const at = (over: Partial<At> = {}): At => ({ field: false, control: false, cover: false, steps: true, picks: 0, ...over });

test("a character typed with nothing editable focused goes to the composer", () => {
  for (const k of ["a", "Z", "é", "/", "@", "?", "0", "7"]) expect(keyGoes(key(k), at())).toBe("composer");
  // With a button, a link or a card's heading focused too: a letter means nothing to them.
  expect(keyGoes(key("a"), at({ control: true }))).toBe("composer");
  // ⌥ with a letter types what the layout gives; a dead key and an input method's first key start in the composer.
  expect(keyGoes(key("ø", { alt: true }), at())).toBe("composer");
  expect(keyGoes(key("Dead"), at())).toBe("composer");
  expect(keyGoes(key("Process"), at())).toBe("composer");
});

test("a field, an open dialog, menu or list, and a composition keep their keys", () => {
  expect(keyGoes(key("a"), at({ field: true }))).toBe("nothing");
  expect(keyGoes(key("a"), at({ cover: true }))).toBe("nothing");
  expect(keyGoes(key("a", { composing: true }), at())).toBe("nothing");
  expect(keyGoes(key("v", { meta: true }), at({ field: true }))).toBe("nothing");
});

test("keys that are not words are never taken", () => {
  for (const k of ["Enter", "Tab", "Escape", "ArrowUp", "ArrowDown", "Backspace", "F5", "Shift", "Meta"]) expect(keyGoes(key(k), at())).toBe("nothing");
  expect(keyGoes(key("c", { meta: true }), at())).toBe("nothing");
  expect(keyGoes(key("a", { ctrl: true }), at())).toBe("nothing");
  expect(keyGoes(key(".", { meta: true }), at())).toBe("nothing");
});

test("a paste with nothing focused lands in the composer", () => {
  expect(keyGoes(key("v", { meta: true }), at())).toBe("composer");
  expect(keyGoes(key("V", { ctrl: true }), at({ control: true }))).toBe("composer");
  expect(keyGoes(key("v", { meta: true, ctrl: true }), at())).toBe("nothing");
});

test("Space types with nothing focused, and presses a focused button", () => {
  expect(keyGoes(key(" "), at())).toBe("composer");
  expect(keyGoes(key(" "), at({ control: true }))).toBe("nothing");
});

test("the page's single keys keep theirs: J and K on a task, 1 to 9 on a docked choice", () => {
  expect(keyGoes(key("j"), at())).toBe("shortcut");
  expect(keyGoes(key("k"), at())).toBe("shortcut");
  // Not where no tasks are stepped through (New task), nor as capitals or with ⌥: those are words.
  expect(keyGoes(key("j"), at({ steps: false }))).toBe("composer");
  expect(keyGoes(key("J"), at())).toBe("composer");
  expect(keyGoes(key("∆", { alt: true }), at())).toBe("composer");
  expect(keyGoes(key("2"), at({ picks: 3 }))).toBe("shortcut");
  expect(keyGoes(key("4"), at({ picks: 3 }))).toBe("composer");
});

test("no key reaches a run: its card offers no numbered answer, so a digit is a word", () => {
  expect(keyGoes(key("1"), at({ picks: 0 }))).toBe("composer");
  expect(keyGoes(key("Enter"), at({ control: true }))).toBe("nothing");
  expect(keyGoes(key(" "), at({ control: true }))).toBe("nothing");
});
