import { plain, uncomment } from "./plain";
import type { Ask, BoardRow, BoardState, Issue } from "./zero";

// What a task's change asks of the user, as ZeroCore's TaskAlerts: one notification per task, replaced by its next and
// closed once it's out of date. Pure: lib/notify.ts shows them.
export type AlertKind = "needsYou" | "trouble" | "finished";
export interface Alert {
  body: string;
  kind: AlertKind;
  session: string;
  title: string;
}

// Which kinds this browser tells of: each on unless turned off here (Settings › Notifications), kept by `read`'s key.
export const kindKey = (kind: AlertKind) => `zero.notifications.${kind}`;
export const wanted = (
  alert: Pick<Alert, "kind">,
  read: (key: string) => string | null
) => read(kindKey(alert.kind)) !== "off";

// An agent's ask that isn't a Zero task's (a terminal's `zero ask`): its notification's tag starts so.
export const ASK = "ask-";

const onYou = (row: BoardRow): Issue[] =>
  (row.issues ?? []).filter((i) => i.state === "you");

// A lead's row as it stands for the user: its own state, or a worker's ask (only the user can answer it) as its own.
// A worker finishing or stuck is its lead's to deal with. Working, idle and paused ask nothing.
function standing(
  row: BoardRow
): { kind: AlertKind; state: BoardState; worker: boolean } | null {
  const own = row.own ?? row.state;
  if (own === "needsYou") {
    return { kind: "needsYou", state: own, worker: false };
  }
  if (row.state === "needsYou") {
    return { kind: "needsYou", state: "needsYou", worker: true };
  }
  switch (own) {
    case "trouble":
    case "blocked":
      return { kind: "trouble", state: own, worker: false };
    case "answered":
      // A reply to a turn Zero started (an event, a worker's report): there to read, nothing to tell.
      return row.quiet ? null : { kind: "finished", state: own, worker: false };
    case "handed":
      return { kind: "needsYou", state: own, worker: false };
    case "done":
    case "waiting":
      return { kind: "finished", state: own, worker: false };
    default:
      return null;
  }
}

// Ends a turn Zero started leaves as they were: back at the one last announced, nothing new to say.
const SETTLED: BoardState[] = ["done", "waiting", "handed"];

const issuesLine = (row: BoardRow) =>
  onYou(row)
    .map((i) => `${i.ticket} ${i.text}`)
    .join("|");

// What a task needing the user asks: its asks, else (with no issue rows to say it) its line.
function askedOf(row: BoardRow, issues: string) {
  if (row.asks.length) {
    return row.asks.map((a) => `${a.id} ${a.title}`).join("|");
  }
  return issues ? "" : (row.now ?? "");
}

// What a task was announced as: its state, and when it needs the user, what it asks.
function announcement(row: BoardRow, state: BoardState) {
  if (state !== "needsYou") {
    return state;
  }
  const issues = issuesLine(row);
  return `${state}:${askedOf(row, issues)}#${issues}`;
}

// What the tasks stand at when the page opens, as if announced: what was news before isn't news again.
export function announced(rows: BoardRow[]): Map<string, string> {
  const said = new Map<string, string>();
  for (const row of rows) {
    const now = standing(row);
    if (now && !now.worker) {
      said.set(row.session, announcement(row, now.state));
    }
  }
  return said;
}

const NAMES: Partial<Record<BoardState, string>> = {
  needsYou: "Needs you",
  trouble: "In trouble",
  blocked: "Blocked",
  handed: "Over to you",
  answered: "Replied",
  waiting: "Waiting",
};

// What a state says beyond its name: the ask, what's needed, the trouble; else the task's line.
function detailOf(row: BoardRow, state: BoardState) {
  if (state === "needsYou") {
    return row.asks[0]?.title ?? row.now;
  }
  if (state === "handed") {
    return row.needs ?? row.now;
  }
  return state === "trouble" ? (row.trouble ?? row.now) : row.now;
}

function body(row: BoardRow, state: BoardState, worker: boolean) {
  if (worker) {
    return `A worker needs you${row.asks[0] ? `: ${row.asks[0].title}` : ""}`;
  }
  const detail = detailOf(row, state);
  if (state === "needsYou" && detail) {
    return detail;
  }
  return (NAMES[state] ?? "Done") + (detail ? `: ${detail}` : "");
}

type Standing = NonNullable<ReturnType<typeof standing>>;

// The issues on the user that weren't before.
const freshIssues = (previous: BoardRow | undefined, row: BoardRow) => {
  const was = previous ? onYou(previous) : [];
  return onYou(row).filter(
    (mine) => !was.some((i) => i.ticket === mine.ticket)
  );
};

// Whether a task is back at what it was last announced as (`said`), so there's nothing to tell.
function alreadySaid(
  row: BoardRow,
  now: Standing,
  words: string,
  fresh: Issue[],
  said: string | undefined
) {
  if (now.worker) {
    return false;
  }
  if (
    (SETTLED.includes(now.state) || now.state === "needsYou") &&
    said === words
  ) {
    return true;
  }
  // Its issues alone again, all announced already: nothing new.
  const issues = issuesLine(row);
  return (
    now.state === "needsYou" &&
    !row.asks.length &&
    !!issues &&
    !fresh.length &&
    !!said?.endsWith(`#${issues}`)
  );
}

function alertOf(row: BoardRow, now: Standing, fresh: Issue[]): Alert {
  const issue = fresh[0] ?? onYou(row)[0];
  const news =
    now.state === "needsYou" && !now.worker && issue
      ? `${issue.ticket}: ${issue.text}`
      : null;
  return {
    session: row.session,
    kind: now.kind,
    title: brief(row.task),
    body: brief(news ?? body(row, now.state, now.worker)),
  };
}

// From one board to the next: the tasks whose standing changed to one that asks something of the user, and those
// whose notification is out of date. `said` keeps what each task was last announced as, across boards.
export function changes(
  old: BoardRow[],
  rows: BoardRow[],
  said: Map<string, string>
) {
  const alerts: Alert[] = [];
  const cleared: string[] = [];
  for (const row of rows) {
    const previous = old.find((r) => r.session === row.session);
    const now = standing(row);
    const before = previous ? standing(previous) : null;
    const fresh = freshIssues(previous, row);
    if (
      now?.state === before?.state &&
      now?.worker === before?.worker &&
      !fresh.length
    ) {
      continue;
    }
    if (before) {
      cleared.push(row.session);
    }
    if (!now) {
      continue;
    }
    const words = announcement(row, now.state);
    if (alreadySaid(row, now, words, fresh, said.get(row.session))) {
      continue;
    }
    said.set(row.session, words);
    alerts.push(alertOf(row, now, fresh));
  }
  for (const row of old) {
    if (!rows.some((r) => r.session === row.session) && standing(row)) {
      cleared.push(row.session);
    }
  }
  return { alerts, cleared };
}

// An ask for the user that no Zero task asked (a terminal's `zero ask`), as the Mac's AppDelegate `arrived`: a task's
// is told with its task (its row's needsYou), and notes and messages only tell. A task's ask names it by `agent.ref`,
// else its agent's name `zerod-<id>`.
export function ownAsk(ask: Ask, isTask: (id: string) => boolean) {
  if (
    ask.state !== "waiting" ||
    ask.kind === "note" ||
    ask.kind === "message"
  ) {
    return false;
  }
  const task =
    ask.agent.ref ??
    (ask.agent.name.startsWith("zerod-") ? ask.agent.name.slice(6) : null);
  return !(task && isTask(task));
}

function askWhat(ask: Ask) {
  if (ask.kind === "run") {
    return `Wants to run: ${ask.command ?? ask.title}`;
  }
  return ask.kind === "approve"
    ? `Wants your approval: ${ask.title}`
    : ask.title;
}

export function askAlert(ask: Ask): Alert {
  const what = askWhat(ask);
  return {
    session: ASK + ask.id,
    kind: "needsYou",
    title: brief(ask.agent.label ?? ask.agent.name),
    body: brief(what),
  };
}

/** What Zero for Mac's notification carries (its `data`): an ask's id and options, for its buttons and its Reply; else
 *  the task's id, for its Reply. */
export const noteData = (alert: Alert, ask?: Ask) =>
  ask ? { ask: ask.id, options: ask.options } : { session: alert.session };

// A task waiting on the user, a worker's ask counted as its lead's.
export const needsYou = (row: BoardRow) => standing(row)?.state === "needsYou";
// The tab title's count.
export const needingYou = (rows: BoardRow[]) => rows.filter(needsYou).length;

// Markdown as a notification shows it: its words without the marks, its lines run together, and short.
export function brief(text: string, limit = 200) {
  const lines = uncomment(text)
    .split("\n")
    .map((line) => line.trim())
    .filter(
      (line) => line && !line.startsWith("```") && !line.startsWith("~~~")
    )
    .map((line) => plain(line).trim())
    .filter(Boolean);
  const joined = lines.join(" · ").replace(/\s+/gu, " ");
  return joined.length > limit
    ? `${joined.slice(0, limit - 1).trim()}…`
    : joined;
}
