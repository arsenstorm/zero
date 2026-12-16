import { expect, test } from "bun:test";
import { browserMenu } from "./browser-menu";

// An element as browserMenu reads it: what `closest` finds for each selector.
const at = (found: Record<string, object>) => ({
  closest: (selector: string) => found[selector] ?? null,
});
const FIELD =
  "input, textarea, [contenteditable]:not([contenteditable='false'])";
const MEDIA = "a[href], img, video";
const ROW = "[data-row-menu='row']";

const rect = { left: 10, right: 50, top: 10, bottom: 30 };
const words = (text: string) => ({
  isCollapsed: !text,
  rangeCount: 1,
  getRangeAt: () => ({ getClientRects: () => [rect] }),
  toString: () => text,
});

test("the browser's menu on selected words the click is on, ours beside them", () => {
  const plain = at({});
  expect(browserMenu(plain, words("hello"), 20, 20)).toBe(true);
  expect(browserMenu(plain, words("hello"), 80, 20)).toBe(false);
  expect(browserMenu(plain, words("  "), 20, 20)).toBe(false);
  expect(browserMenu(plain, words(""), 20, 20)).toBe(false);
  expect(browserMenu(plain, null, 20, 20)).toBe(false);
});

test("the browser's menu in a text field, not on a checkbox", () => {
  expect(
    browserMenu(at({ [FIELD]: { tagName: "TEXTAREA" } }), null, 0, 0)
  ).toBe(true);
  expect(
    browserMenu(
      at({ [FIELD]: { tagName: "INPUT", type: "search" } }),
      null,
      0,
      0
    )
  ).toBe(true);
  expect(
    browserMenu(
      at({ [FIELD]: { tagName: "INPUT", type: "checkbox" } }),
      null,
      0,
      0
    )
  ).toBe(false);
  expect(browserMenu(at({ [FIELD]: { tagName: "DIV" } }), null, 0, 0)).toBe(
    true
  );
});

test("a link, picture or video is the browser's, unless it is part of a row", () => {
  expect(browserMenu(at({ [MEDIA]: {} }), null, 0, 0)).toBe(true);
  expect(browserMenu(at({ [MEDIA]: {}, [ROW]: {} }), null, 0, 0)).toBe(false);
  expect(browserMenu(at({ [ROW]: {} }), null, 0, 0)).toBe(false);
  // Words selected in a row are still the browser's.
  expect(browserMenu(at({ [ROW]: {} }), words("hi"), 20, 20)).toBe(true);
});
