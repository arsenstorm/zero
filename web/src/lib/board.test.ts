import { expect, test } from "bun:test";
import { foundIn, goesWith, shownState, taskGone } from "./board";
import { firstLine } from "./plain";
import type { BoardRow } from "./zero";

const row = (over: Partial<BoardRow>): BoardRow => ({
  session: "s",
  task: "A task",
  state: "idle",
  asks: [],
  ...over,
});

test("a task not running shows Offline where it would work or wait", () => {
  expect(
    shownState(row({ state: "needsYou", own: "working", online: false }))
  ).toBe("offline");
  expect(shownState(row({ state: "done", online: false }))).toBe("done");
  expect(
    shownState(row({ state: "needsYou", own: "working", online: true }))
  ).toBe("working");
});

test("a title's first line, marked when more follow", () => {
  expect(firstLine("Fix it\n\nThe details")).toBe("Fix it…");
  expect(firstLine("Fix it")).toBe("Fix it");
});

test("putting a task away leaves the page open unless it is that task's or its worker's", () => {
  const tasks = [
    { id: "lead", provider: "claude", cwd: "/" },
    { id: "worker", provider: "claude", cwd: "/", parent: "lead" },
    { id: "deep", provider: "claude", cwd: "/", parent: "worker" },
    { id: "other", provider: "claude", cwd: "/" },
  ];
  expect(goesWith("/t/lead", "lead", tasks)).toBe(true);
  expect(goesWith("/t/worker", "lead", tasks)).toBe(true);
  expect(goesWith("/t/deep", "lead", tasks)).toBe(true);
  expect(goesWith("/t/other", "lead", tasks)).toBe(false);
  expect(goesWith("/t/lead", "worker", tasks)).toBe(false);
  expect(goesWith("/later", "lead", tasks)).toBe(false);
  expect(goesWith("/", "lead", tasks)).toBe(false);
});

test("archived tasks are found by the words typed, the spaces around them left out", () => {
  const all = [{ task: "Deploy the site" }, { task: "Fix the login" }];
  expect(foundIn(all, "deploy")).toEqual([all[0]]);
  expect(foundIn(all, "deploy ")).toEqual([all[0]]);
  expect(foundIn(all, "  ")).toEqual(all);
});

test("a task zerod no longer has is told from a read that failed", () => {
  expect(taskGone("No session 01a2405efcce0013")).toBe(true);
  expect(taskGone("No such task")).toBe(true);
  expect(taskGone("it was archived.")).toBe(true);
  expect(taskGone("Zero closed the connection")).toBe(false);
  expect(taskGone("Not connected to Zero")).toBe(false);
});
