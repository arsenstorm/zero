import { expect, test } from "bun:test";
import { runningBy, startable } from "./agents";
import type { BoardRow, Summary } from "./zero";

const row = (
  session: string,
  state: BoardRow["state"],
  more: Partial<BoardRow> = {}
): BoardRow => ({ session, task: session, state, asks: [], ...more });

test("working tasks, leads and workers, by their agent", () => {
  const tasks: Summary[] = [
    { id: "a", provider: "claude", cwd: "/" },
    { id: "w", provider: "codex", cwd: "/", parent: "a" },
  ];
  const rows = [
    // The lead's own state counts, not its team's.
    row("a", "working", {
      own: "idle",
      team: [{ session: "w", state: "working" }],
    }),
    row("b", "working", { provider: "opencode" }),
    row("c", "idle", { provider: "claude" }),
  ];
  expect([...runningBy(rows, tasks)]).toEqual([
    ["codex", ["w"]],
    ["opencode", ["b"]],
  ]);
});

test("an agent can be started only with its CLI found and an account signed in", () => {
  const account = (cli: string, pending?: boolean) => ({
    id: cli,
    cli,
    kind: "token",
    label: cli,
    pending,
  });
  const found = { claude: true, codex: true, opencode: true };
  // Nothing read yet, or nothing set up: none.
  expect(startable({})).toEqual([]);
  expect(startable({ accounts: { signins: [], found } })).toEqual([]);
  // One, then two, in Zero's order whatever order they were read in.
  expect(
    startable({ accounts: { signins: [account("claude")], found } })
  ).toEqual(["claude"]);
  expect(
    startable({
      accounts: { signins: [account("opencode"), account("claude")], found },
    })
  ).toEqual(["claude", "opencode"]);
  // A CLI without an account (or one still being signed in): no.
  expect(
    startable({
      accounts: { signins: [account("claude"), account("codex", true)], found },
    })
  ).toEqual(["claude"]);
});

test("only a CLI zerod found counts, with an account of it", () => {
  const account = (cli: string) => ({
    id: cli,
    cli,
    kind: "token",
    label: cli,
  });
  const signins = [account("claude"), account("codex"), account("opencode")];
  // Codex's CLI is gone; OpenCode is installed.
  expect(
    startable({
      accounts: {
        signins,
        found: { claude: true, codex: false, opencode: true },
      },
    })
  ).toEqual(["claude", "opencode"]);
  // A CLI zerod doesn't name is not found, and an older zerod's answer, with no `found`, names none.
  expect(startable({ accounts: { signins, found: {} } })).toEqual([]);
  expect(startable({ accounts: { signins } })).toEqual([]);
  // An account is still needed.
  expect(
    startable({
      accounts: {
        signins: [account("claude")],
        found: { claude: true, opencode: true },
      },
    })
  ).toEqual(["claude"]);
});
