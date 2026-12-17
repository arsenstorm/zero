import { expect, test } from "bun:test";
import {
  arranged,
  begun,
  byOrder,
  dropAt,
  heldAt,
  holdOf,
  makeWay,
  onMachine,
  pageMoved,
  pairable,
  perMachine,
  taskOrder,
  type View,
  walked,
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
  sort: "state",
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
test("this workspace's leads by urgency, newest first within one, every machine's; other workspaces out", () => {
  expect(taskOrder({ rows, tasks, workspace: "zero", view: view() })).toEqual([
    "needs",
    "theirs",
    "idle-new",
    "idle-old",
  ]);
});

test("by name when sorted so", () => {
  expect(
    taskOrder({
      rows,
      tasks,
      workspace: "zero",
      view: view({ sort: "name" }),
    })
  ).toEqual(["idle-new", "idle-old", "needs", "theirs"]);
});

test("a lead's workers under it when opened; folded, only the ones on the way to the open task", () => {
  const opened = taskOrder({
    rows,
    tasks,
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
      workspace: "zero",
      view: view(),
      path: ["w-b"],
    })
  ).toEqual(["needs", "w-b", "theirs", "idle-new", "idle-old"]);
  expect(
    taskOrder({
      rows,
      tasks,
      workspace: "zero",
      view: view({ opened: new Set(["needs", "w-a"]) }),
    })
  ).toEqual(["needs", "w-a", "deep", "w-b", "theirs", "idle-new", "idle-old"]);
  expect(
    taskOrder({
      rows,
      tasks,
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
      workspace: "zero",
      view: view({ machine: "mini" }),
    })
  ).toEqual(["theirs"]);
  expect(
    taskOrder({
      rows,
      tasks,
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

test("states rank as zerod's board orders them; names as the Finder's", () => {
  const all = (
    [
      "offline",
      "idle",
      "done",
      "read",
      "paused",
      "waiting",
      "answered",
      "handed",
      "inTerminal",
      "working",
      "blocked",
      "trouble",
      "needsYou",
    ] as const
  ).map((s) => row(s, s, 1));
  expect(all.sort(byOrder("state")).map((r) => r.state)).toEqual([
    "needsYou",
    "trouble",
    "blocked",
    "working",
    "inTerminal",
    "handed",
    "answered",
    "waiting",
    "paused",
    "read",
    "done",
    "idle",
    "offline",
  ]);
  expect(
    ["Task 10", "Task 2", "task 1"]
      .map((t) => row(t, "idle", 1))
      .sort(byOrder("name"))
      .map((r) => r.task)
  ).toEqual(["task 1", "Task 2", "Task 10"]);
});

test("the open task's row holds the place it had when it opened", () => {
  const list = (ids: string[]) => ids.map((session) => ({ session }));
  // b opened second in the list; read, it sorted to the end: held second.
  const held = holdOf(null, ["a", "b", "c", "d"], "b");
  expect(held).toEqual({ id: "b", index: 1 });
  expect(
    heldAt(list(["a", "c", "d", "b"]), held).map((r) => r.session)
  ).toEqual(["a", "b", "c", "d"]);
  // Still open (or a worker of its opened): the same hold. The list shorter than its place: at the end.
  expect(holdOf(held, ["a", "c", "d", "b"], "b")).toBe(held);
  expect(heldAt(list(["b"]), held).map((r) => r.session)).toEqual(["b"]);
  // Another task opens: the first takes its own place, the new one is held where it is.
  expect(holdOf(held, ["a", "c", "d", "b"], "d")).toEqual({
    id: "d",
    index: 2,
  });
  // No task open, or one not in this list: nothing held, the list as sorted.
  expect(holdOf(held, ["a"], null)).toBeNull();
  expect(holdOf(null, ["a"], "z")).toBeNull();
  expect(heldAt(list(["a", "b"]), null).map((r) => r.session)).toEqual([
    "a",
    "b",
  ]);
});

test("the task open as the page loads isn't held: its row takes its place as the rows come in", () => {
  // Reloaded on "late": only it is in at first (another machine's rows come later), so its first place isn't its place.
  const order = (listed: BoardRow[]) =>
    taskOrder({
      rows: listed,
      tasks: [],
      workspace: "zero",
      view: view(),
      lead: "late",
    });
  expect(order([row("late", "read", 1)])).toEqual(["late"]);
  expect(order([row("late", "read", 1), row("new", "needsYou", 5)])).toEqual([
    "new",
    "late",
  ]);
});

test("the steps list the held row where the sidebar shows it", () => {
  // Opened by a click (a navigation in the page), not by the load.
  pageMoved();
  const two = [row("first", "answered", 2), row("second", "answered", 1)];
  expect(
    taskOrder({
      rows: two,
      tasks: [],
      workspace: "zero",
      view: view(),
      lead: "second",
    })
  ).toEqual(["first", "second"]);
  const read = [
    row("first", "answered", 2),
    row("second", "read", 1),
    row("third", "waiting", 3),
  ];
  expect(
    taskOrder({
      rows: read,
      tasks: [],
      workspace: "zero",
      view: view(),
      lead: "second",
    })
  ).toEqual(["first", "second", "third"]);
  expect(
    taskOrder({
      rows: read,
      tasks: [],
      workspace: "zero",
      view: view(),
      lead: "third",
    })
  ).toEqual(["first", "third", "second"]);
});

test("Manual: as dragged, those never dragged on top and newest first, whatever their state", () => {
  const all = [
    row("01a", "needsYou", 1),
    row("01b", "idle", 2),
    row("01c", "working", 3),
    row("01d", "idle", 4),
  ];
  expect(
    all.sort(byOrder("manual", ["01c", "01a"])).map((r) => r.session)
  ).toEqual(["01d", "01b", "01c", "01a"]);
  expect(
    taskOrder({
      rows: all,
      tasks: [],
      workspace: "zero",
      view: view({ sort: "manual" }),
      order: ["01b", "01a"],
    })
  ).toEqual(["01d", "01c", "01b", "01a"]);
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
