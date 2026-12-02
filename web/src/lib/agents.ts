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
