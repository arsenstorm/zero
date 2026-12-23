import { expect, test } from "bun:test";
import { placeAt, railMark, spaceAt, spaceOf, whereTo } from "./places";
import type { BoardRow, Summary } from "./zero";

const task = (id: string, parent?: string): Summary => ({
  id,
  provider: "claude",
  cwd: "/x",
  parent,
});
const row = (session: string, workspace?: string, device?: string) =>
  ({
    session,
    task: session,
    workspace,
    device,
    state: "idle",
    asks: [],
  }) as unknown as BoardRow;
const lists = {
  tasks: [
    task("a1"),
    task("a2"),
    task("b1"),
    task("w1", "b1"),
    task("z1"),
    task("far@mac"),
  ],
  rows: [
    row("a1", "alpha"),
    row("a2", "alpha"),
    row("b1", "beta"),
    row("z1"),
    row("far@mac", "theirs", "mac"),
    row("near@mac", "elsewhere", "mac"),
  ],
  workspaces: [
    { id: "alpha", name: "Alpha" },
    { id: "beta", name: "Beta" },
  ],
  // Its workspaces by their names there: "theirs" is called alpha, as one here.
  macSpaces: { mac: [{ id: "theirs", name: "alpha" }] },
};
const at = (workspace: string, path: string) => ({ workspace, path });

test("a task's workspace: its lead's; another machine's by its workspace's name, else one of its own; none off the board", () => {
  expect(spaceOf("a1", lists)).toBe("alpha");
  expect(spaceOf("w1", lists)).toBe("beta");
  expect(spaceOf("z1", lists)).toBe("zero");
  expect(spaceOf("far@mac", lists)).toBe("alpha");
  // A workspace only it has: one of its own, never Zero's.
  expect(spaceOf("near@mac", lists)).toBe("@elsewhere");
  expect(spaceOf("archived", lists)).toBeNull();
  // Its machine's workspaces not read yet: none known, so the page shown keeps its own.
  expect(spaceOf("far@mac", { ...lists, macSpaces: {} })).toBeNull();
});

test("another workspace: its kept task, else New task; never the task open", () => {
  expect(whereTo("beta", at("alpha", "/t/a1"), { beta: "b1" }, lists)).toEqual({
    task: "b1",
  });
  expect(whereTo("beta", at("alpha", "/t/a1"), {}, lists)).toBe("new");
  expect(whereTo("beta", at("alpha", "/"), {}, lists)).toBe("new");
  expect(
    whereTo("beta", at("alpha", "/pads/p1"), { beta: "b1" }, lists)
  ).toEqual({ task: "b1" });
});

test("back to the first workspace: the task the user was in, a worker too", () => {
  expect(
    whereTo("alpha", at("beta", "/t/b1"), { alpha: "a2", beta: "b1" }, lists)
  ).toEqual({ task: "a2" });
  expect(
    whereTo("beta", at("alpha", "/t/a2"), { alpha: "a2", beta: "w1" }, lists)
  ).toEqual({ task: "w1" });
});

test("a kept task that is archived or moved away is passed over", () => {
  expect(whereTo("beta", at("alpha", "/t/a1"), { beta: "gone" }, lists)).toBe(
    "new"
  );
  // Moved to alpha since: beta doesn't open it.
  expect(whereTo("beta", at("alpha", "/t/a1"), { beta: "a2" }, lists)).toBe(
    "new"
  );
  // The board not read yet: New task, and the kept id is the caller's still.
  const kept = { beta: "b1" };
  expect(whereTo("beta", at("alpha", "/"), kept, { tasks: [], rows: [] })).toBe(
    "new"
  );
  expect(kept).toEqual({ beta: "b1" });
});

test("the workspace shown: nowhere from its own task or New task; from a page of none, its kept place", () => {
  expect(
    whereTo("alpha", at("alpha", "/t/a1"), { alpha: "a2" }, lists)
  ).toBeNull();
  expect(whereTo("alpha", at("alpha", "/"), { alpha: "a2" }, lists)).toBeNull();
  expect(whereTo("alpha", at("alpha", "/new"), {}, lists)).toBeNull();
  expect(
    whereTo("alpha", at("alpha", "/inbox"), { alpha: "a2" }, lists)
  ).toEqual({ task: "a2" });
  expect(whereTo("alpha", at("alpha", "/settings/general"), {}, lists)).toBe(
    "new"
  );
  // Another machine's task is in the workspace of its own's name here: nowhere from it; from one in Zero's, the kept.
  expect(
    whereTo("alpha", at("alpha", "/t/far@mac"), { alpha: "a1" }, lists)
  ).toBeNull();
  expect(
    whereTo("alpha", at("alpha", "/t/near@mac"), { alpha: "a1" }, lists)
  ).toEqual({ task: "a1" });
});

test("what a page does to the kept place: a task takes it, New task clears it, a phone's list leaves it", () => {
  expect(placeAt("/t/a1", false)).toEqual({ task: "a1" });
  expect(placeAt("/", false)).toBe("new");
  expect(placeAt("/new", true)).toBe("new");
  expect(placeAt("/", true)).toBeNull();
  expect(placeAt("/inbox", false)).toBeNull();
  expect(placeAt("/pads/p1", false)).toBeNull();
});

test("on a phone: a task in alpha, the list, beta, the list, alpha again opens that task", () => {
  const kept: Record<string, string> = {};
  const visit = (workspace: string, path: string) => {
    const place = placeAt(path, true);
    if (place === "new") {
      delete kept[workspace];
    } else if (place) {
      kept[workspace] = place.task;
    }
  };
  visit("alpha", "/t/a1");
  visit("alpha", "/");
  expect(whereTo("beta", at("alpha", "/"), kept, lists)).toBe("new");
  visit("beta", "/");
  expect(whereTo("alpha", at("beta", "/"), kept, lists)).toEqual({
    task: "a1",
  });
});

test("a workspace picked before the last pick's page comes: measured from the page on its way", () => {
  // In alpha at a1, ⌃2 to beta's New task, then ⌃1 at once: beta's New task is on its way (its entry marked beta)
  // while alpha is still shown. alpha is picked again: back to a1, not nowhere.
  const here = at(spaceAt("/", "beta", lists, "alpha"), "/");
  expect(whereTo("alpha", here, { alpha: "a1" }, lists)).toEqual({
    task: "a1",
  });
  // On its way to beta's task: the task's own workspace, whatever its entry or the one shown says.
  expect(spaceAt("/t/b1", "alpha", lists, "alpha")).toBe("beta");
  // Nothing on its way: the workspace shown.
  expect(spaceAt("/inbox", undefined, lists, "alpha")).toBe("alpha");
});

test("another machine's task open as the router gives its path (@ as %40): read as its id", async () => {
  const { taskIn } = await import("./task-path");
  expect(taskIn("/t/far%40mac")).toBe("far@mac");
  expect(taskIn("/t/far@mac")).toBe("far@mac");
  expect(taskIn("/t/a1/files")).toBe("a1");
  // Its own workspace from that path: nowhere to go, it's shown.
  expect(
    whereTo("alpha", at("alpha", "/t/far%40mac"), { alpha: "a1" }, lists)
  ).toBeNull();
  expect(placeAt("/t/far%40mac", false)).toEqual({ task: "far@mac" });
});

test("the rail marks the Inbox, Scratchpads and Loops, shared by every workspace, over the workspace shown", () => {
  expect(railMark("/inbox", "zero")).toBe("inbox");
  expect(railMark("/pads", "zero")).toBe("pads");
  expect(railMark("/pads/abc", "zero")).toBe("pads");
  expect(railMark("/loops", "zero")).toBe("loops");
  expect(railMark("/loops/nightly", "zero")).toBe("loops");
  expect(railMark("/padsx", "zero")).toBe("workspace:zero");
  expect(railMark("/settings/agents", "zero")).toBe("agents");
  expect(railMark("/settings/general", "zero")).toBe("settings");
  expect(railMark("/workspaces/new", "zero")).toBe("new");
  expect(railMark("/later", "billing")).toBe("workspace:billing");
});
