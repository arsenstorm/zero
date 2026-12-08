import { expect, test } from "bun:test";
import {
  carriesFocus,
  chordKeys,
  keys,
  pressed,
  shortcutKeys,
  workspaceDigit,
} from "./keys";

const key = (
  name: string,
  code: string,
  held: Partial<
    Record<"metaKey" | "ctrlKey" | "shiftKey" | "altKey", boolean>
  > = {}
) => ({
  key: name,
  code,
  metaKey: false,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  ...held,
});

test("a chord matches its own keys only, ⌘ on a Mac and Ctrl elsewhere", () => {
  expect(
    pressed(key("b", "KeyB", { metaKey: true }), keys.sidebar.chord, true)
  ).toBe(true);
  expect(
    pressed(key("b", "KeyB", { ctrlKey: true }), keys.sidebar.chord, true)
  ).toBe(false);
  expect(
    pressed(key("b", "KeyB", { ctrlKey: true }), keys.sidebar.chord, false)
  ).toBe(true);
  expect(
    pressed(
      key("B", "KeyB", { metaKey: true, shiftKey: true }),
      keys.sidebar.chord,
      true
    )
  ).toBe(false);
  expect(pressed(key("Enter", "Enter"), keys.send.chord, true)).toBe(true);
  expect(
    pressed(key("Enter", "Enter", { shiftKey: true }), keys.send.chord, true)
  ).toBe(false);
  expect(
    pressed(key("Enter", "Enter", { metaKey: true }), keys.send.chord, true)
  ).toBe(false);
  expect(
    pressed(key("Enter", "Enter", { metaKey: true }), keys.sendNow.chord, true)
  ).toBe(true);
});

test("Control with a digit names a workspace by its place; no other key held", () => {
  expect(workspaceDigit(key("1", "Digit1", { ctrlKey: true }))).toBe(0);
  expect(workspaceDigit(key("9", "Digit9", { ctrlKey: true }))).toBe(8);
  expect(workspaceDigit(key("1", "Digit1"))).toBeNull();
  // ⌥ no longer switches: it types a character on every layout.
  expect(workspaceDigit(key("¡", "Digit1", { altKey: true }))).toBeNull();
  expect(
    workspaceDigit(key("!", "Digit1", { ctrlKey: true, shiftKey: true }))
  ).toBeNull();
  expect(
    workspaceDigit(key("1", "Digit1", { ctrlKey: true, metaKey: true }))
  ).toBeNull();
  expect(workspaceDigit(key("0", "Digit0", { ctrlKey: true }))).toBeNull();
});

test("keys are written as the platform writes them", () => {
  expect(chordKeys({ key: "x", mod: true, shift: true }, true)).toEqual([
    "⌘",
    "⇧",
    "X",
  ]);
  expect(chordKeys({ code: "Digit2", mod: true, alt: true }, false)).toEqual([
    "Ctrl",
    "Alt",
    "2",
  ]);
  expect(shortcutKeys(keys.sendNow, false)).toEqual(["Ctrl", "Enter"]);
  expect(shortcutKeys(keys.rewind, true)).toEqual(["Esc", "Esc"]);
});

test("nothing that approves takes a carried focus; a choice and a run's Stop do", () => {
  expect(carriesFocus({ choices: [{ id: "allow", label: "Allow" }] })).toBe(
    false
  );
  expect(
    carriesFocus({ kind: "choice", state: "waiting", mcp: { name: "docs" } })
  ).toBe(false);
  expect(carriesFocus({ kind: "run", state: "waiting" })).toBe(false);
  expect(carriesFocus({ kind: "choice", state: "waiting" })).toBe(true);
  expect(carriesFocus({ kind: "run", state: "running" })).toBe(true);
  expect(carriesFocus({ kind: "run", state: "answered" })).toBe(true);
});
