import type { Accounts } from "./rail";
import type { BoardRow, Provider, Summary } from "./zero";

// The Agents page's Running now: the tasks working this moment, leads and workers, by agent. By agent, not by account:
// the board's rows don't say which account a task runs as (only its opened conversation does).
export function runningBy(rows: BoardRow[], tasks: Summary[]): Map<Provider, string[]> {
  const agent = new Map<string, Provider | undefined>(tasks.map((t) => [t.id, t.provider]));
  const by = new Map<Provider, string[]>();
  for (const row of rows)
    for (const { session, state } of [{ session: row.session, state: row.own ?? row.state }, ...(row.team ?? [])]) {
      const cli = agent.get(session) ?? (session === row.session ? row.provider : undefined);
      if (state === "working" && cli) by.set(cli, [...(by.get(cli) ?? []), session]);
    }
  return by;
}

// Every agent Zero knows, in the one order its lists use.
export const agents: Provider[] = ["claude", "codex", "opencode"];

// The agents this machine can really start a task with, in that order: its CLI found AND an account of it signed in.
// The one answer for every place that offers another agent (a task's selector, "Continue with …"). Unknown until both
// are read: none.
// ponytail: zerod reports no installed CLIs, so "found" is read from the agent's models: Codex's come from the cache
// its CLI writes, OpenCode's from the CLI itself, Claude Code's from `claude`; none listed, not found. Upgrade: have
// zerod's signIns answer name the CLIs it found, and read that here.
export function startable(state: { accounts?: Pick<Accounts, "signins">; models: Partial<Record<Provider, unknown[]>> }): Provider[] {
  return agents.filter((p) => !!state.models[p]?.length && !!state.accounts?.signins.some((s) => s.cli === p && !s.pending));
}
