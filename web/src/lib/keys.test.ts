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

test("Option with a digit names a workspace by its place; no other key held", () => {
  expect(workspaceDigit(key("¡", "Digit1", { altKey: true }))).toBe(0);
  expect(workspaceDigit(key("ª", "Digit9", { altKey: true }))).toBe(8);
  expect(workspaceDigit(key("1", "Digit1"))).toBeNull();
  expect(
    workspaceDigit(key("⁄", "Digit1", { altKey: true, shiftKey: true }))
  ).toBeNull();
  expect(
    workspaceDigit(key("1", "Digit1", { altKey: true, metaKey: true }))
  ).toBeNull();
  expect(workspaceDigit(key("º", "Digit0", { altKey: true }))).toBeNull();
  // In a field the key types its character, on every layout.
  expect(workspaceDigit(key("[", "Digit5", { altKey: true }), true)).toBeNull();
  expect(workspaceDigit(key("¡", "Digit1", { altKey: true }), true)).toBeNull();
  expect(workspaceDigit(key("[", "Digit5", { altKey: true }))).toBe(4);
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
  expect(
    carriesFocus({ kind: "choice", state: "waiting", onThisMachine: true })
  ).toBe(false);
  expect(carriesFocus({ kind: "run", state: "waiting" })).toBe(false);
  expect(carriesFocus({ kind: "choice", state: "waiting" })).toBe(true);
  expect(carriesFocus({ kind: "run", state: "running" })).toBe(true);
  expect(carriesFocus({ kind: "run", state: "answered" })).toBe(true);
});

// Which Allows this page may give (zerod decides; this is what the card draws): the machine's own page, or a browser
// paired with it before the ask. One that joined through the account has no pairing time.
test("an Allow kept for the machine is this page's when it was paired before the ask", async () => {
  const { answersHere } = await import("./zero");
  const ask = { createdAt: "2026-12-04T10:00:00Z" };
  const at = Date.parse(ask.createdAt) / 1000;
  const off = (
    s: Parameters<typeof answersHere>[1],
    a: { createdAt?: string } = ask
  ) => answersHere(a, s, false);
  expect(off({ relayed: false })).toBe(true);
  expect(off({ relayed: true, pairedAt: at - 60 })).toBe(true);
  expect(off({ relayed: true, pairedAt: at })).toBe(false);
  expect(off({ relayed: true, pairedAt: at + 60 })).toBe(false);
  expect(off({ relayed: true, pairedAt: null })).toBe(false);
  expect(off({ relayed: true })).toBe(false);
  expect(off({ relayed: true, pairedAt: 1 }, {})).toBe(false);
});

// With parity (lib/parity.ts) the console answers what the machine's page answers: any page, whenever it paired.
test("with parity, every page answers an ask kept for the machine", async () => {
  const { answersHere } = await import("./zero");
  const ask = { createdAt: "2026-12-04T10:00:00Z" };
  const at = Date.parse(ask.createdAt) / 1000;
  for (const s of [
    { relayed: false },
    { relayed: true, pairedAt: at + 60 },
    { relayed: true, pairedAt: null },
    { relayed: true },
  ]) {
    expect(answersHere(ask, s, true)).toBe(true);
  }
  expect(answersHere({}, { relayed: true }, true)).toBe(true);
});
