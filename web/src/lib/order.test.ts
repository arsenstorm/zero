import { expect, test } from "bun:test";
import {
  arranged,
  begun,
  byOrder,
  dropAt,
  heldIn,
  makeWay,
  onMachine,
  pairable,
  perMachine,
  taskOrder,
  type View,
  walked,
  withOthers,
} from "./order";
import type { BoardRow } from "./zero";

const row = (
  session: string,
  state: BoardRow["state"],
  at: number,
  more: Partial<BoardRow> = {}
): BoardRow => ({ session, task: session, state, at, asks: [], ...more });
const task = (id: string, parent?: string) => ({
  id,
  provider: "claude" as const,
  cwd: "/x",
  parent,
});
const view = (more: Partial<View> = {}): View => ({
  opened: new Set(),
  machine: null,
  ...more,
});

const rows = [
  row("idle-old", "idle", 1),
  row("needs", "needsYou", 2),
  row("idle-new", "idle", 3),
  row("elsewhere", "needsYou", 4, { workspace: "acme" }),
  row("theirs", "working", 5, { device: "mini" }),
];
const tasks = [
  task("needs"),
  task("w-b", "needs"),
  task("w-a", "needs"),
  task("deep", "w-a"),
];
// The workspace's leads as dragged.
const order = ["needs", "theirs", "idle-new", "idle-old"];
test("this workspace's leads as dragged, every machine's; other workspaces out", () => {
  expect(
    taskOrder({ rows, tasks, workspace: "zero", view: view(), order })
  ).toEqual(["needs", "theirs", "idle-new", "idle-old"]);
});

test("a lead's workers under it when opened; folded, only the ones on the way to the open task", () => {
  const opened = taskOrder({
    rows,
    tasks,
    order,
    workspace: "zero",
    view: view({ opened: new Set(["needs"]) }),
  });
  expect(opened).toEqual([
    "needs",
    "w-a",
    "w-b",
    "theirs",
    "idle-new",
    "idle-old",
  ]);
  expect(
    taskOrder({
      rows,
      tasks,
      order,
      workspace: "zero",
      view: view(),
      path: ["w-b"],
    })
  ).toEqual(["needs", "w-b", "theirs", "idle-new", "idle-old"]);
  expect(
    taskOrder({
      rows,
      tasks,
      order,
      workspace: "zero",
      view: view({ opened: new Set(["needs", "w-a"]) }),
    })
  ).toEqual(["needs", "w-a", "deep", "w-b", "theirs", "idle-new", "idle-old"]);
  expect(
    taskOrder({
      rows,
      tasks,
      order,
      workspace: "zero",
      view: view(),
      path: ["w-a", "deep"],
    })
  ).toEqual(["needs", "w-a", "deep", "theirs", "idle-new", "idle-old"]);
});

test('one machine picked: its leads alone; this one\'s as "here"', () => {
  expect(
    taskOrder({
      rows,
      tasks,
      order,
      workspace: "zero",
      view: view({ machine: "mini" }),
    })
  ).toEqual(["theirs"]);
  expect(
    taskOrder({
      rows,
      tasks,
      order,
      workspace: "zero",
      view: view({ machine: "here" }),
    })
  ).toEqual(["needs", "idle-new", "idle-old"]);
  expect(onMachine(rows[4], null)).toBe(true);
  expect(onMachine(rows[4], "here")).toBe(false);
  expect(onMachine(rows[0], "mini")).toBe(false);
});

test("a drag narrowed to one machine keeps the others' places", () => {
  // a, X, b, Y: this machine's X and Y swapped, a and b stay where they were.
  expect(arranged(["a", "X", "b", "Y"], ["Y", "X"])).toEqual([
    "a",
    "Y",
    "b",
    "X",
  ]);
  // Not narrowed: the leads shown are all of them.
  expect(arranged(["a", "b"], ["b", "a"])).toEqual(["b", "a"]);
  // One the full list hadn't yet (just come): at the end.
  expect(arranged(["a"], ["n", "a"])).toEqual(["n", "a"]);
});

test("stepping goes through the order as it stood when the task opened, not the one opening it changed", () => {
  // b was opened in a, b, c, d; seen, it sank to the end of the live list.
  const kept = begun(null, ["a", "b", "c", "d"], "b");
  expect(walked(kept, ["a", "c", "d", "b"], "b")).toEqual(["a", "b", "c", "d"]);
  // Still open as the list moves: the walk it began is kept, not begun again from the moved list.
  expect(begun(kept, ["a", "c", "d", "b"], "b")).toBe(kept);
  // A task gone since (archived) is out of the walk; one new since is at its end.
  expect(walked(kept, ["e", "a", "d", "b"], "b")).toEqual(["a", "b", "d", "e"]);
  // Another task opened: its own walk, from the live list.
  expect(walked(kept, ["a", "c", "d", "b"], "c")).toEqual(["a", "c", "d", "b"]);
  expect(begun(kept, ["a", "c", "d", "b"], "c")).toEqual({
    order: ["a", "c", "d", "b"],
    at: "c",
  });
  // Not listed yet (the list still loading): nothing begun.
  expect(begun(null, [], "a")).toBeNull();
  expect(walked(null, ["a", "b"], "a")).toEqual(["a", "b"]);
});

test("as dragged, those never dragged on top and newest first, whatever their state", () => {
  const all = [
    row("01a", "needsYou", 1),
    row("01b", "idle", 2),
    row("01c", "working", 3),
    row("01d", "idle", 4),
  ];
  expect(all.sort(byOrder(["01c", "01a"])).map((r) => r.session)).toEqual([
    "01d",
    "01b",
    "01c",
    "01a",
  ]);
  expect(
    taskOrder({
      rows: all,
      tasks: [],
      workspace: "zero",
      view: view(),
      order: ["01b", "01a"],
    })
  ).toEqual(["01d", "01c", "01b", "01a"]);
});

test("a task archived leaves its gap, closed by the rows below, the open one too; opening another moves nothing", () => {
  const listed = (ids: string[], open: string) =>
    taskOrder({
      rows: ids.map((id) => row(id, id === open ? "read" : "needsYou", 1)),
      tasks: [],
      workspace: "zero",
      view: view(),
      order: ["a", "b", "c", "d", "e"],
    });
  expect(listed(["a", "b", "c", "d", "e"], "d")).toEqual([
    "a",
    "b",
    "c",
    "d",
    "e",
  ]);
  // b archived while d is open: d moves up with the rest.
  expect(listed(["a", "c", "d", "e"], "d")).toEqual(["a", "c", "d", "e"]);
  // Another task opened: nothing moves.
  expect(listed(["a", "c", "d", "e"], "e")).toEqual(["a", "c", "d", "e"]);
  expect(listed(["a", "c", "d", "e"], "a")).toEqual(["a", "c", "d", "e"]);
});

test("a drag lands past each lead whose middle it crossed, and those between make way", () => {
  const heights = [30, 90, 30, 30];
  expect(dropAt(heights, 0, 14)).toBe(0);
  expect(dropAt(heights, 0, 46)).toBe(1);
  expect(dropAt(heights, 0, 106)).toBe(2);
  expect(dropAt(heights, 3, -16)).toBe(2);
  expect(dropAt(heights, 3, -500)).toBe(0);
  expect(dropAt(heights, 0, 500)).toBe(3);
  expect([0, 1, 2, 3].map((i) => makeWay(i, 0, 2, 30))).toEqual([
    0, -30, -30, 0,
  ]);
  expect([0, 1, 2, 3].map((i) => makeWay(i, 3, 1, 30))).toEqual([0, 30, 30, 0]);
});

test("a list of tasks goes to zerod one machine's at a time", () => {
  expect(
    perMachine([
      { session: "a" },
      { session: "b", device: "far" },
      { session: "c", device: null },
      { session: "d", device: "far" },
      { session: "e", device: "other" },
    ])
  ).toEqual([["a", "c"], ["b", "d"], ["e"]]);
  expect(perMachine([])).toEqual([]);
});

test("a task is introduced to one of its machine's or this one's, never to a third machine's", () => {
  const listed = [
    { session: "here" },
    { session: "far1", device: "far" },
    { session: "far2", device: "far" },
    { session: "other", device: "other" },
  ];
  const introducible = (one: { session: string; device?: string }) =>
    pairable(listed, one).map((r) => r.session);
  expect(introducible({ session: "here" })).toEqual(["far1", "far2", "other"]);
  expect(introducible({ session: "far1", device: "far" })).toEqual([
    "here",
    "far2",
  ]);
});

test("a lead's workers as dragged under it, at any depth; one new since at the end", () => {
  const steps = (dragged: string[]) =>
    taskOrder({
      rows: rows.filter((r) => r.session === "needs"),
      tasks: [...tasks, task("w-c", "needs"), task("deeper", "w-a")],
      workspace: "zero",
      view: view({ opened: new Set(["needs", "w-a"]) }),
      order: dragged,
    });
  expect(steps([])).toEqual(["needs", "w-a", "deep", "deeper", "w-b", "w-c"]);
  expect(steps(["w-b", "w-a", "needs", "deeper", "deep"])).toEqual([
    "needs",
    "w-b",
    "w-a",
    "deeper",
    "deep",
    "w-c",
  ]);
});

test("a drag keeps the order of the tasks it didn't move: leads and each lead's workers share one list", () => {
  const kept = ["a", "b", "w-2", "w-1", "x-1"];
  expect(withOthers(["b", "a"], kept)).toEqual(["b", "a", "w-2", "w-1", "x-1"]);
  expect(withOthers(["w-1", "w-3", "w-2"], kept)).toEqual([
    "w-1",
    "w-3",
    "w-2",
    "a",
    "b",
    "x-1",
  ]);
  expect(withOthers(["w-1"])).toEqual(["w-1"]);
});

test("a row dragged while its task is open: stepping goes by the new order", () => {
  const kept = begun(null, ["a", "b", "c"], "b", "a,b,c");
  expect(begun(kept, ["b", "a", "c"], "b", "a,b,c")).toBe(kept);
  expect(begun(kept, ["b", "a", "c"], "b", "b,a,c")).toEqual({
    order: ["b", "a", "c"],
    at: "b",
    dragged: "b,a,c",
  });
});

test("a worker's drag stops at its lead's first and last worker", () => {
  const heights = [36, 72, 36];
  expect(heldIn(heights, 1, -20)).toBe(-20);
  expect(heldIn(heights, 1, -200)).toBe(-36);
  expect(heldIn(heights, 0, 500)).toBe(108);
  // At either end it lands there.
  expect(dropAt(heights, 2, heldIn(heights, 2, -900))).toBe(0);
  expect(dropAt(heights, 0, heldIn(heights, 0, 900))).toBe(2);
});
