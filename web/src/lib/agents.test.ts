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
  const models = [{ id: "m" }];
  // Nothing read yet, or nothing set up: none.
  expect(startable({ models: {} })).toEqual([]);
  expect(
    startable({ accounts: { signins: [] }, models: { claude: models } })
  ).toEqual([]);
  // One, then two, in Zero's order whatever order they were read in.
  expect(
    startable({
      accounts: { signins: [account("claude")] },
      models: { claude: models },
    })
  ).toEqual(["claude"]);
  expect(
    startable({
      accounts: { signins: [account("opencode"), account("claude")] },
      models: { opencode: models, claude: models },
    })
  ).toEqual(["claude", "opencode"]);
  // Codex, signed in and found, is offered again (it runs under the profile).
  expect(
    startable({
      accounts: { signins: [account("codex"), account("claude")] },
      models: { codex: models, claude: models },
    })
  ).toEqual(["claude", "codex"]);
  // A CLI without an account (or one still being signed in), and an account without a CLI: neither.
  expect(
    startable({
      accounts: { signins: [account("claude"), account("codex", true)] },
      models: { claude: models, codex: models },
    })
  ).toEqual(["claude"]);
  expect(
    startable({
      accounts: { signins: [account("claude"), account("codex")] },
      models: { claude: models, codex: [] },
    })
  ).toEqual(["claude"]);
});

test("zerod's word on the CLIs it found is taken over the models' guess; an older zerod's guess stays", () => {
  const account = (cli: string) => ({
    id: cli,
    cli,
    kind: "token",
    label: cli,
  });
  const signins = [account("claude"), account("codex"), account("opencode")];
  const models = [{ id: "m" }];
  // Codex ran here once (its models are cached) and its CLI is gone; OpenCode is installed and never listed models.
  const state = { models: { claude: models, codex: models, opencode: [] } };
  expect(
    startable({
      ...state,
      accounts: {
        signins,
        found: { claude: true, codex: false, opencode: true },
      },
    })
  ).toEqual(["claude", "opencode"]);
  // A CLI zerod doesn't name is not found; an account is still needed.
  expect(startable({ ...state, accounts: { signins, found: {} } })).toEqual([]);
  expect(
    startable({
      ...state,
      accounts: {
        signins: [account("claude")],
        found: { claude: true, opencode: true },
      },
    })
  ).toEqual(["claude"]);
  // No `found`: the guess.
  expect(startable({ ...state, accounts: { signins } })).toEqual([
    "claude",
    "codex",
  ]);
});
