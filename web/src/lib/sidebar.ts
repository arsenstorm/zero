// What a sidebar row says of its task beyond its name: why its icon shows what it shows.

import { shownState } from "./board";
import {
  type BoardRow,
  type BoardState,
  type Member,
  type Summary,
  stateTitle,
  type Waiting,
} from "./zero";

// An ask as a list names it: a run by its command.
const named = (ask: Waiting) =>
  ask.kind === "run" && ask.command ? ask.command : ask.title;

/**
 * Why a row is in the state its icon shows, for the icon's tip (the Mac's BoardRow.why): the ask or the issue's row
 * that needs the user, what is over to them, or what went wrong; else the state's name. `member`: a worker's own row
 * on its lead's, without its lead's issues.
 */
export function why(row: BoardRow, member?: Member): string {
  const own = member ? member.state : (row.own ?? row.state);
  const asks = member ? (member.asks ?? []) : row.asks;
  const workers = new Set(
    member ? [] : (row.team ?? []).flatMap((m) => m.asks ?? []).map((a) => a.id)
  );
  const rows = (state: string, phrase: string) => {
    const on = member
      ? []
      : (row.issues ?? []).filter((i) => i.state === state);
    return on.length
      ? `${on[0].ticket}: ${on[0].text}${on.length > 1 ? ` · ${on.length} rows ${phrase}` : ""}`
      : null;
  };
  if (own === "needsYou") {
    const mine = asks.find((a) => !workers.has(a.id));
    if (mine) {
      return `Ask: ${named(mine)}`;
    }
    const issue = rows("you", "on you");
    if (issue) {
      return issue;
    }
    if (asks[0]) {
      return `A worker's ask: ${named(asks[0])}`;
    }
  }
  if (own === "handed") {
    const over =
      rows("over", "over to you") ?? (member ? member.needs : row.needs);
    if (over) {
      return over;
    }
  }
  if (own === "trouble" && !member && row.trouble) {
    return row.trouble;
  }
  return stateTitle(member ? workerState(row, member) : shownState(row));
}

/**
 * A worker's state on its row: its own from its lead's team, Offline when the lead isn't running and it was at work
 * (the lead's `online` counts for its workers, Bar.swift `shown`). Not in the team yet: what its task says it does.
 */
export function workerState(
  lead: BoardRow,
  member: Member | undefined,
  task?: Pick<Summary, "status">
): BoardState {
  if (!member) {
    return task?.status === "working" || task?.status === "starting"
      ? "working"
      : task?.status === "offline"
        ? "offline"
        : "idle";
  }
  return shownState({ ...lead, own: member.state });
}

/**
 * How the leads' list moves from one layout to the next (Sidebar's useGlide): rows new to it arrive, rows that moved
 * glide by their change of top, rows gone leave from where they were. `before` and `now`: each row's top by its id.
 */
export function glidePlan(
  before: Map<string, number>,
  now: Map<string, number>
) {
  const arrive: string[] = [];
  const move: [string, number][] = [];
  for (const [id, top] of now) {
    const from = before.get(id);
    if (from === undefined) {
      arrive.push(id);
    } else if (from !== top) {
      move.push([id, from - top]);
    }
  }
  return {
    arrive,
    move,
    leave: [...before.keys()].filter((id) => !now.has(id)),
  };
}
