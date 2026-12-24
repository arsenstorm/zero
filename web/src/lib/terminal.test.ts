import { expect, test } from "bun:test";
import { arrow, BAR, base64, ctrl, endedWhy, unbase64 } from "./terminal";

test("Ctrl and a key send its control byte; other keys go as they are", () => {
  expect(ctrl("c")).toBe("\x03");
  expect(ctrl("C")).toBe("\x03");
  expect(ctrl("d")).toBe("\x04");
  expect(ctrl("[")).toBe("\x1b");
  expect(ctrl(" ")).toBe("\x00");
  expect(ctrl("?")).toBe("\x7f");
  expect(ctrl("1")).toBeNull();
  expect(ctrl("ab")).toBeNull();
});

test("arrows follow the program's cursor mode", () => {
  expect(arrow("up", false)).toBe("\x1b[A");
  expect(arrow("left", false)).toBe("\x1b[D");
  expect(arrow("down", true)).toBe("\x1bOB");
});

test("the key bar has what a phone's keyboard lacks", () => {
  expect(BAR.map((k) => k.label)).toEqual([
    "Esc",
    "Tab",
    "Ctrl",
    "←",
    "↑",
    "↓",
    "→",
    "|",
    "~",
    "/",
    "-",
  ]);
});

test("bytes go base64 and back unchanged, large ones too", () => {
  const bytes = Uint8Array.from({ length: 100_000 }, (_, n) => (n * 7) % 256);
  expect(unbase64(base64(bytes))).toEqual(bytes);
});

test("an ending is said in words", () => {
  expect(endedWhy("exited", 0)).toBe("The shell exited.");
  expect(endedWhy("exited", 2)).toBe("The shell exited (2).");
  expect(endedWhy("access")).toContain("taken back");
  expect(endedWhy("restart")).toBe(
    "The terminal ended: Zero restarted as a new build. Open it again."
  );
});
