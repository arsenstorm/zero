import { expect, test } from "bun:test";
import { fenced, PARITY } from "./parity";

// Lands off: the page acts as today until zerod's side is installed.
test("parity lands off", () => {
  expect(PARITY).toBe(false);
});

// Off, the page keeps its relay-only limits through the relay; on, it keeps none; on the machine, never any.
test("a relay-only limit holds only through the relay with parity off", () => {
  expect(fenced(true, false)).toBe(true);
  expect(fenced(true, true)).toBe(false);
  expect(fenced(false, false)).toBe(false);
  expect(fenced(false, true)).toBe(false);
  expect(fenced(undefined, false)).toBe(false);
  expect(fenced(undefined, true)).toBe(false);
});
