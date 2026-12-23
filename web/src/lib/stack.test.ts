import { expect, test } from "bun:test";
import { parentOf, slide } from "./stack";

test("back goes up only from a list's own page: the drawer is the root", () => {
  expect(parentOf("/settings/general")).toBe("/settings");
  expect(parentOf("/later/n-1")).toBe("/later");
  expect(parentOf("/pads/p-1")).toBe("/pads");
  expect(parentOf("/loops/daily")).toBe("/loops");
  for (const page of [
    "/",
    "/t/s-1",
    "/settings",
    "/settings/",
    "/archived",
    "/pads",
    "/loops",
    "/inbox",
    "/later",
    "/workspaces/new",
  ]) {
    expect(parentOf(page)).toBeNull();
  }
});

test("a list's row pushes, the page's own back pops, the rest changes at once", () => {
  expect(slide("/settings", "/settings/general", false)).toBe("push");
  expect(slide("/later", "/later/n-1", false)).toBe("push");
  expect(slide("/settings/general", "/settings", true)).toBe("pop");
  // From the drawer, up without the page's button (the native swipe already slid), and sideways.
  expect(slide("/", "/t/s-1", false)).toBe(false);
  expect(slide("/", "/settings/general", false)).toBe(false);
  expect(slide("/settings/general", "/settings", false)).toBe(false);
  expect(slide("/t/s-1", "/t/s-2", false)).toBe(false);
  expect(slide("/settings/general", "/settings/mcp", true)).toBe(false);
});
