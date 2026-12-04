import type { BoardState, Issue, IssueState } from "./zero";

// zerod's IssueState order (model.rs): on the user first, then over to them, at work, waiting, parked, done.
const ORDER: IssueState[] = [
  "you",
  "over",
  "working",
  "waiting",
  "parked",
  "done",
];

// An issue's state as the sidebar's (ZeroCore's Issue.boardState).
export const boardState = (state: IssueState): BoardState =>
  (
    ({
      you: "needsYou",
      over: "handed",
      working: "working",
      waiting: "waiting",
      parked: "paused",
      done: "done",
    }) as const
  )[state] ?? "done";

// In zerod's order; in each state, the longest in it first.
export const sorted = (issues: Issue[]) =>
  [...issues].sort(
    (a, b) =>
      ORDER.indexOf(a.state) - ORDER.indexOf(b.state) || a.since - b.since
  );

// The rows in the order they were shown: a new one at the end, one gone left out. Nothing moves under the pointer.
export function kept(issues: Issue[], shown: string[]) {
  const known = issues
    .filter((i) => shown.includes(i.ticket))
    .sort((a, b) => shown.indexOf(a.ticket) - shown.indexOf(b.ticket));
  return [...known, ...sorted(issues.filter((i) => !shown.includes(i.ticket)))];
}

// How many in each state, in the board's order; states with none left out.
export const counts = (issues: Issue[]) =>
  ORDER.map((state) => ({
    state,
    count: issues.filter((i) => i.state === state).length,
  })).filter((c) => c.count);

// Its time in its state: "14m", "3h", "2d".
export function age(since: number, now: number) {
  const minutes = Math.max(0, Math.floor((now - since) / 60_000));
  if (minutes < 60) {
    return `${minutes}m`;
  }
  return minutes < 48 * 60
    ? `${Math.floor(minutes / 60)}h`
    : `${Math.floor(minutes / 1440)}d`;
}
