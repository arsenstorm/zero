// What a sidebar row says of its task beyond its name: why its icon shows what it shows.

import { shownState } from "./board";
import { taskTo } from "./task-url";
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

// Needing the user: the task's own ask, else the issue row on them, else a worker's ask.
function askedWhy(
  asks: Waiting[],
  workers: Set<string>,
  issue: () => string | null
) {
  const mine = asks.find((a) => !workers.has(a.id));
  if (mine) {
    return `Ask: ${named(mine)}`;
  }
  return issue() || (asks[0] ? `A worker's ask: ${named(asks[0])}` : null);
}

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
    const asked = askedWhy(asks, workers, () => rows("you", "on you"));
    if (asked) {
      return asked;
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
  if (member) {
    return shownState({ ...lead, own: member.state });
  }
  if (task?.status === "working" || task?.status === "starting") {
    return "working";
  }
  // Failed: in trouble, as the Mac's TaskRow.state(of:) has it.
  if (task?.status === "failed") {
    return "trouble";
  }
  return task?.status === "offline" ? "offline" : "idle";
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

/**
 * The cards waiting on the user under a lead, at any depth (zerod's board: each worker's `asks` holds its own and its
 * workers'), whatever made them: the oldest's id and the worker it docks on, and how many workers have one. The row's
 * `asks` come oldest first (the inbox's order). A card's worker is the deepest that lists it: an ancestor's list holds
 * its workers' too, and the team comes lead's workers first, theirs after (board.rs `team`). Null when none waits.
 */
export function workersCalling(lead: BoardRow) {
  const team = lead.team ?? [];
  const owner = (id: string) =>
    team
      .filter((m) => m.asks?.some((a) => a.id === id))
      .reduce<Pick<Member, "session" | "asks">>(
        (a, b) => ((b.asks?.length ?? 0) <= (a.asks?.length ?? 0) ? b : a),
        { session: "", asks: lead.asks }
      ).session;
  const cards = lead.asks.map((a) => a.id).filter(owner);
  if (!cards.length) {
    return null;
  }
  const workers = new Set(cards.map(owner)).size;
  return {
    ask: cards[0],
    worker: owner(cards[0]),
    workers,
    // The Mac's words (TaskRow.calling).
    words: `${workers} worker${workers === 1 ? " needs" : "s need"} you`,
  };
}

/**
 * Where a lead's row opens: with a card waiting under it, that card (its worker's page, where it docks, else the
 * Inbox on it); else the lead's own page. A lead whose own state is Needs you opens its own page. `id`: the task it
 * opens, if a page.
 */
export function leadOpens(lead: BoardRow, tasks: Pick<Summary, "id">[]) {
  const called = shownState(lead) === "needsYou" ? null : workersCalling(lead);
  const id = called ? called.worker : lead.session;
  return {
    called,
    id,
    to:
      !called || tasks.some((t) => t.id === id)
        ? taskTo(id)
        : ({ to: "/inbox", search: { ask: called.ask } } as const),
  };
}
