import { expect, test } from "bun:test";
import { runningBy } from "./agents";
import type { BoardRow, Summary } from "./zero";

const row = (session: string, state: BoardRow["state"], more: Partial<BoardRow> = {}): BoardRow => ({ session, task: session, state, asks: [], ...more });

test("working tasks, leads and workers, by their agent", () => {
  const tasks: Summary[] = [
    { id: "a", provider: "claude", cwd: "/" },
    { id: "w", provider: "codex", cwd: "/", parent: "a" },
  ];
  const rows = [
    // The lead's own state counts, not its team's.
    row("a", "working", { own: "idle", team: [{ session: "w", state: "working" }] }),
    row("b", "working", { provider: "opencode" }),
    row("c", "idle", { provider: "claude" }),
  ];
  expect([...runningBy(rows, tasks)]).toEqual([
    ["codex", ["w"]],
    ["opencode", ["b"]],
  ]);
});
