import { expect, test } from "bun:test";
import { parentOf, slide } from "./stack";

test("back goes up the app's hierarchy", () => {
  expect(parentOf("/")).toBeNull();
  expect(parentOf("/t/s-1")).toBe("/");
  expect(parentOf("/settings")).toBe("/");
  expect(parentOf("/settings/")).toBe("/");
  expect(parentOf("/settings/general")).toBe("/settings");
  expect(parentOf("/later")).toBe("/");
  expect(parentOf("/later/n-1")).toBe("/later");
  expect(parentOf("/pads/p-1")).toBe("/pads");
  expect(parentOf("/loops/daily")).toBe("/loops");
  for (const page of ["/archived", "/pads", "/loops", "/inbox", "/board"]) {
    expect(parentOf(page)).toBe("/");
  }
  expect(parentOf("/workspaces/new")).toBe("/");
});

test("a row opened pushes, the page's own back pops, the rest changes at once", () => {
  expect(slide("/", "/t/s-1", false)).toBe("push");
  expect(slide("/settings", "/settings/general", false)).toBe("push");
  expect(slide("/", "/settings/general", false)).toBe("push");
  expect(slide("/t/s-1", "/", true)).toBe("pop");
  expect(slide("/settings/general", "/settings", true)).toBe("pop");
  // Up, but not by the page's button (the native swipe already slid), and sideways.
  expect(slide("/t/s-1", "/", false)).toBe(false);
  expect(slide("/t/s-1", "/t/s-2", false)).toBe(false);
  expect(slide("/settings/general", "/settings/mcp", true)).toBe(false);
});
