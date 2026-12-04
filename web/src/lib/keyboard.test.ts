import { expect, test } from "bun:test";
import { focusFell, pageKey } from "./keyboard";

// A target inside what `inside` matches, on a page showing what `shown` matches.
const target = (inside: string[]) => ({
  closest: (selector: string) =>
    selector.split(", ").some((s) => inside.includes(s)) ? {} : null,
});
const page = (shown: string[]) => ({
  querySelector: (selector: string) =>
    selector.split(", ").some((s) => shown.includes(s)) ? {} : null,
});

test("a key on the page itself is the page's", () => {
  expect(pageKey(target([]), page([]))).toBe(true);
});

test("a key typed into a field is the field's", () => {
  for (const field of ["input", "textarea", "select", "[contenteditable]"]) {
    expect(pageKey(target([field]), page([]))).toBe(false);
  }
});

test("a key under a dialog or a menu never acts on the page behind it", () => {
  for (const cover of ["[role=dialog]", "[role=alertdialog]", "[role=menu]"]) {
    expect(pageKey(target([]), page([cover]))).toBe(false);
  }
});

test("the focus fell off the page when the body has it and nothing is open over the page", () => {
  const body = {};
  const doc = (active: unknown, shown: string[]) => ({
    body,
    activeElement: active,
    ...page(shown),
  });
  expect(focusFell(doc(body, []))).toBe(true);
  expect(focusFell(doc({}, []))).toBe(false);
  expect(focusFell(doc(body, ["[role=dialog]"]))).toBe(false);
});
