import { expect, test } from "bun:test";
import type { Machine } from "./network";
import { taskOrder, type View } from "./order";
import type { BoardRow } from "./zero";

const row = (session: string, state: BoardRow["state"], at: number, more: Partial<BoardRow> = {}): BoardRow => ({ session, task: session, state, at, asks: [], ...more });
const task = (id: string, parent?: string) => ({ id, provider: "claude" as const, cwd: "/x", parent });
const view = (more: Partial<View> = {}): View => ({ sort: "state", opened: new Set(), folded: new Set(), ...more });

const rows = [
  row("idle-old", "idle", 1),
  row("needs", "needsYou", 2),
  row("idle-new", "idle", 3),
  row("elsewhere", "needsYou", 4, { workspace: "acme" }),
  row("theirs", "working", 5, { device: "mini" }),
];
const tasks = [task("needs"), task("w-b", "needs"), task("w-a", "needs"), task("deep", "w-a")];
const mini: Machine = { key: "mini", name: "Mini", away: false, since: null, limitedUntil: null, places: [{ workspace: "", name: null, leads: [rows[4]] }] };

test("this workspace's leads by urgency, newest first within one; other workspaces out", () => {
  expect(taskOrder({ rows, tasks, others: [], workspace: "zero", view: view() })).toEqual(["needs", "idle-new", "idle-old"]);
});

test("by name when sorted so", () => {
  expect(taskOrder({ rows, tasks, others: [], workspace: "zero", view: view({ sort: "name" }) })).toEqual(["idle-new", "idle-old", "needs"]);
});

test("a lead's workers under it when opened or holding the open task; a worker's worker never", () => {
  const opened = taskOrder({ rows, tasks, others: [], workspace: "zero", view: view({ opened: new Set(["needs"]) }) });
  expect(opened).toEqual(["needs", "w-a", "w-b", "idle-new", "idle-old"]);
  expect(taskOrder({ rows, tasks, others: [], workspace: "zero", view: view(), holding: "needs" })).toEqual(opened);
});

test("another machine's after this one's; a folded machine's out", () => {
  expect(taskOrder({ rows, tasks, others: [mini], workspace: "zero", view: view() })).toEqual(["needs", "idle-new", "idle-old", "theirs"]);
  expect(taskOrder({ rows, tasks, others: [mini], workspace: "zero", view: view({ folded: new Set(["here"]) }) })).toEqual(["theirs"]);
  expect(taskOrder({ rows, tasks, others: [mini], workspace: "zero", view: view({ folded: new Set(["mini"]) }) })).toEqual(["needs", "idle-new", "idle-old"]);
});
