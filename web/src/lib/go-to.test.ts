import { expect, test } from "bun:test";
import { everyTask, find, places, type Target } from "./go-to";
import type { View } from "./order";
import type { BoardRow } from "./zero";

const row = (
  session: string,
  state: BoardRow["state"],
  more: Partial<BoardRow> = {}
): BoardRow => ({ session, task: session, state, asks: [], ...more });
const task = (id: string, parent?: string) => ({
  id,
  provider: "claude" as const,
  cwd: "/x",
  parent,
});
const view: View = { opened: new Set(), machine: "here" };
const leads = [
  row("idle", "idle"),
  row("needs", "needsYou"),
  row("elsewhere", "working", { workspace: "acme" }),
  row("theirs", "working", { device: "mini" }),
];

test("every task: the workspace shown, then the others; every machine; workers under their leads, none closed", () => {
  expect(
    everyTask({
      leads,
      tasks: [task("needs"), task("w", "needs"), task("ww", "w")],
      workspace: "zero",
      workspaces: [
        { id: "acme", name: "Acme" },
        { id: "zero", name: "Zero", tasks: ["needs", "theirs", "idle"] },
      ],
      view,
    })
  ).toEqual(["needs", "w", "theirs", "idle", "elsewhere"]);
});

const targets: Target[] = [
  { id: "a", kind: "task", title: "Fix the inbox badge" },
  { id: "b", kind: "task", title: "Ship it" },
  ...places,
];

test("nothing typed: all of it, tasks first", () => {
  expect(find(targets, " ")).toEqual(targets);
});

test("typed: as Settings' search matches, tasks before places, the best first", () => {
  const ids = (q: string) => find(targets, q).map((t) => t.id);
  expect(ids("inbox")).toEqual(["a", "/inbox"]);
  expect(ids("set gen")).toEqual(["/settings/general"]);
  expect(ids("scr")).toEqual(["/pads"]);
  expect(ids("zzz")).toEqual([]);
});
