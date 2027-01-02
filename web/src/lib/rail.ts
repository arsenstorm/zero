// What the outer rail shows, worked out from zerod's state: each account's usage (ZeroCore's UsageShown, the same rules
// as the Mac's rings and Accounts' bars), whether a workspace has a task that needs the user (the rail's dot), and the
// Inbox's answered asks. Pure functions; times in Unix seconds unless said.
import { stamp } from "./words";
import type { Ask, BoardRow, SignIn } from "./zero";

// A share of one of an account's windows (zerod's model.rs UsageWindow), as its CLI last said it.
export interface UsageWindow {
  // The model family it limits ("fable"), when the provider limits that model on its own; none, the whole account.
  model?: string;
  // "5 hours" or "7 days".
  name: string;
  // When its CLI said this figure.
  readAt?: number;
  resetsAt?: number | null;
  // 0 to 1.
  used: number;
}

// An account's usage (model.rs Usage): `limited` until `resetsAt`; `noLimits` for a plan without windows (an API key's).
export interface Usage {
  limited: boolean;
  noLimits?: boolean;
  resetsAt?: number | null;
  windows: UsageWindow[];
}

// signIns' answer whole (server/signins.rs `list`): by sign-in id, its usage, the models its provider refused it, when a
// turn last ended on it, and why one that went without signing in failed (kept ten minutes; `at` in seconds).
export interface Accounts {
  /** Each account, whether a task at another's limit may carry on as it (d34a50f6). An older zerod leaves it out. */
  atLimit?: Record<string, boolean>;
  defaults: Partial<Record<string, string>>;
  /** Each login, when it signs out for good (Unix seconds): no renewal passes it. An older zerod leaves it out. */
  endsAt?: Record<string, number>;
  failed: Record<string, { cli: string; reason: string; at: number }>;
  /** Each agent's CLI, found or not on the PATH zerod starts tasks with (c2a09bef). An older zerod leaves it out. */
  found?: Partial<Record<string, boolean>>;
  /** A Mac's zerod: Claude logins live in the Keychain, which macOS may have been told to refuse. Older: left out. */
  keychain?: boolean;
  /** zerod with its sandbox on: the Claude accounts whose sign-in is in the Keychain, so their tasks can read it,
   *  each with why and what to do; `fallback` when Claude has no account and its tasks run on the user's own. */
  keychainOpen?: {
    signins?: Record<string, KeychainNote>;
    fallback?: KeychainNote;
  };
  lastTurn: Record<string, number>;
  /** A shared account this machine can't take over, and why (lease.rs `NOT_IN_ACCOUNT`). An older zerod leaves it out. */
  lease?: Record<string, string>;
  /** Each account, the machines that have it: this one first, then each linked one. An older zerod leaves it out. */
  machines?: Record<string, string[]>;
  refused: Record<string, string[]>;
  /** A sign-in made again: its pending id to the account it went into (kept ten minutes, as `failed`). */
  replaced: Record<string, string>;
  /** Of those, the accounts signed out (a refused renewal), which Sign in again mends. An older zerod leaves it out. */
  signedOut?: string[];
  signins: SignIn[];
  usage: Record<string, Usage>;
}
export interface KeychainNote {
  cure: string;
  reason: string;
}

// signIns' answer with what an older zerod leaves out filled in empty.
export const accountsOf = (
  answer: Partial<Accounts> | null | undefined
): Accounts => ({
  signins: answer?.signins ?? [],
  defaults: answer?.defaults ?? {},
  usage: answer?.usage ?? {},
  refused: answer?.refused ?? {},
  lastTurn: answer?.lastTurn ?? {},
  failed: answer?.failed ?? {},
  replaced: answer?.replaced ?? {},
  keychainOpen: answer?.keychainOpen,
  found: answer?.found,
  atLimit: answer?.atLimit,
  machines: answer?.machines,
  keychain: answer?.keychain,
  lease: answer?.lease,
  signedOut: answer?.signedOut,
  endsAt: answer?.endsAt,
});

// A login's end (a Claude /login, a Codex ChatGPT sign-in; a key or a setup-token has none): "ended" once zerod says it's
// signed out or its `endsAt` has passed, "soon" in its last 3 days, else "ok"; its line gives the date in the user's
// own words ("Signs out on 30 Jan"). Null for a sign-in under way, or an end zerod doesn't know.
export const SOON = 3 * 86_400;
const logins = new Set(["claudeHome", "codexHome"]);
export function loginEnd(
  accounts: Accounts,
  signin: SignIn,
  now: number,
  locale?: string
): { state: "ok" | "soon" | "ended"; line: string } | null {
  if (signin.pending || !logins.has(signin.kind)) {
    return null;
  }
  const at = accounts.endsAt?.[signin.id];
  const day = (to: number) => {
    const date = new Date(to * 1000);
    return date.toLocaleDateString(locale, {
      day: "numeric",
      month: "short",
      ...(date.getFullYear() === new Date(now * 1000).getFullYear()
        ? {}
        : { year: "numeric" }),
    });
  };
  if (accounts.signedOut?.includes(signin.id) || (at && at <= now)) {
    return {
      state: "ended",
      line: at && at <= now ? `Signed out on ${day(at)}` : "Signed out",
    };
  }
  if (!at) {
    return null;
  }
  return {
    state: at - now <= SOON ? "soon" : "ok",
    line: `Signs out on ${day(at)}`,
  };
}

// The logins signed out: said over the accounts and by the rail's dot until each is signed in again.
export const signedOutLogins = (accounts: Accounts, now: number) =>
  accounts.signins.filter((s) => loginEnd(accounts, s, now)?.state === "ended");

// Where an account is, under its name: nothing when only here, else the linked machines that have it too.
export function machinesLine(names: string[] | undefined) {
  const others = names?.slice(1) ?? [];
  if (others.length === 0) {
    return null;
  }
  if (others.length === 1) {
    return `Also on ${others[0]}`;
  }
  return others.length === 2
    ? `Also on ${others[0]} and ${others[1]}`
    : `Also on ${others.length} other machines`;
}

// How full, for its colour: grey below 70%, orange from 70%, red from 90%.
export type Level = "normal" | "high" | "critical";
export const level = (share: number): Level => {
  if (share >= 0.9) {
    return "critical";
  }
  return share >= 0.7 ? "high" : "normal";
};

// A window's share while it hasn't reset (at most all of it), none once it has.
export const windowUsed = (window: UsageWindow, now: number) =>
  (window.resetsAt ?? Number.POSITIVE_INFINITY) > now
    ? Math.min(1, window.used)
    : 0;

// An account's fullest window: the one that stops it first; level, the week.
export function fullest(usage: Usage, now: number): UsageWindow | undefined {
  let best: UsageWindow | undefined;
  for (const w of usage.windows) {
    if (best) {
      const [x, y] = [windowUsed(best, now), windowUsed(w, now)];
      if (y > x || (y === x && best.name !== "7 days" && w.name === "7 days")) {
        best = w;
      }
    } else {
      best = w;
    }
  }
  return best;
}

// At its limit until its reset (one not known: until a read says otherwise).
export const limited = (usage: Usage, now: number) =>
  usage.limited && (usage.resetsAt ?? Number.POSITIVE_INFINITY) > now;

// An account's fullest window's share; all of it while it's at its limit, whatever the figures say.
export function used(usage: Usage, now: number) {
  if (limited(usage, now)) {
    return 1;
  }
  const window = fullest(usage, now);
  return window ? windowUsed(window, now) : 0;
}

// How old its figures are, said once over half an hour: its oldest window's read.
export function stale(usage: Usage, now: number): string | null {
  const reads = usage.windows
    .map((w) => w.readAt)
    .filter((r): r is number => r !== null && r !== undefined);
  if (!reads.length) {
    return null;
  }
  const read = Math.min(...reads);
  if (now - read <= 30 * 60) {
    return null;
  }
  const minutes = Math.floor((now - read) / 60);
  if (minutes < 60) {
    return `Checked ${minutes} min ago`;
  }
  return minutes < 48 * 60
    ? `Checked ${Math.floor(minutes / 60)} h ago`
    : `Checked ${Math.floor(minutes / 1440)} days ago`;
}

// When a window resets, at a glance (the Mac's UsageMeter.resets): how long until within a day, else its day and time.
export function resets(at: number, now: number) {
  const minutes = Math.floor(Math.max(0, at - now) / 60);
  if (minutes < 60) {
    return `Resets in ${Math.max(1, minutes)}m`;
  }
  if (minutes < 24 * 60) {
    return `Resets in ${Math.floor(minutes / 60)}h ${minutes % 60}m`;
  }
  return `Resets ${new Date(at * 1000).toLocaleString(undefined, { weekday: "short", hour: "2-digit", minute: "2-digit" })}`;
}

// An account at its limit, in words with when it ends; null when it isn't.
export function atLimitLine(usage: Usage | undefined, now: number) {
  if (!(usage && limited(usage, now))) {
    return null;
  }
  return usage.resetsAt
    ? `At its limit until ${stamp(usage.resetsAt * 1000, now * 1000)}`
    : "At its limit";
}

// An account's usage in words, a line each (the Mac's UsageAccount.details): its limit, its windows, how old they are.
export function usageDetails(usage: Usage, now: number) {
  if (usage.noLimits) {
    return "This plan has no usage limits.";
  }
  const clock = (at: number) => stamp(at * 1000, now * 1000);
  return [
    ...[atLimitLine(usage, now)].filter((s) => s !== null),
    ...["5 hours", "7 days"].flatMap((name) => {
      const w = usage.windows.find((x) => x.name === name);
      if (!w) {
        return [];
      }
      const live =
        w.resetsAt && w.resetsAt > now ? ` · resets ${clock(w.resetsAt)}` : "";
      return [
        `${name === "7 days" ? "Week" : "5 h"} · ${Math.round(windowUsed(w, now) * 100)}% used${live}`,
      ];
    }),
    ...[stale(usage, now)].filter((s) => s !== null),
  ].join("\n");
}

// Every account with something to show (figures, a limit, or a plan without limits): the most recently used first, then
// the most used; those at a limit last.
export function shown(
  accounts: Accounts,
  now: number
): { signin: SignIn; usage: Usage }[] {
  const rows = accounts.signins.flatMap((signin) => {
    const usage = accounts.usage[signin.id];
    return usage &&
      (usage.windows.length || limited(usage, now) || usage.noLimits)
      ? [{ signin, usage }]
      : [];
  });
  return rows.sort((a, b) => {
    const [fullA, fullB] = [used(a.usage, now) >= 1, used(b.usage, now) >= 1];
    if (fullA !== fullB) {
      return fullA ? 1 : -1;
    }
    const [x, y] = [
      accounts.lastTurn[a.signin.id] ?? Number.NEGATIVE_INFINITY,
      accounts.lastTurn[b.signin.id] ?? Number.NEGATIVE_INFINITY,
    ];
    return x === y ? used(b.usage, now) - used(a.usage, now) : y - x;
  });
}

// A rail tile dragged (the Mac's Rail): `step` px from one tile to the next. Where it would land now, past each tile
// whose middle it has crossed; how far another tile makes way meanwhile; and the order once it is let go.
export const STEP = 38;
export const dropAt = (from: number, dy: number, count: number, step = STEP) =>
  Math.min(Math.max(from + Math.round(dy / step), 0), count - 1);
export const makesWay = (i: number, from: number, to: number, step = STEP) => {
  if (from < to && i > from && i <= to) {
    return -step;
  }
  return to < from && i >= to && i < from ? step : 0;
};
export function movedTo<T>(ids: T[], from: number, to: number): T[] {
  const out = [...ids];
  out.splice(to, 0, ...out.splice(from, 1));
  return out;
}

// A long name cut in its middle, its start and end kept (the Mac's usage card): the end tells two accounts apart.
export const middle = (text: string, most = 26) =>
  text.length <= most
    ? text
    : `${text.slice(0, Math.ceil((most - 1) / 2))}…${text.slice(-Math.floor((most - 1) / 2))}`;

// Shown accounts by agent: the agents in the order their first account comes.
export function byCli<T extends { signin: SignIn }>(rows: T[]): T[][] {
  const groups = new Map<string, T[]>();
  for (const row of rows) {
    groups.set(row.signin.cli, [...(groups.get(row.signin.cli) ?? []), row]);
  }
  return [...groups.values()];
}

// A workspace's dot on the rail: a task in it needs the user, its own or a worker's (Bar.swift needsYouDot).
export const needsYouIn = (rows: BoardRow[], workspace: string) =>
  rows.some(
    (r) =>
      (r.workspace ?? "zero") === workspace &&
      (r.state === "needsYou" || r.own === "needsYou")
  );

// The Inbox's answered asks, newest answer first. zerod keeps an answered ask a day (inbox.rs `window`), and each
// agent's latest; the inbox's events carry them. Never a note or a message: zerod's own status notes ("Working",
// "Offline") come answered, and nothing waited on the user there.
export const answered = (asks: Ask[]) =>
  asks
    .filter(
      (a) =>
        a.kind !== "note" &&
        a.kind !== "message" &&
        (a.state === "answered" ||
          a.state === "declined" ||
          a.state === "expired")
    )
    .sort(
      (a, b) =>
        Date.parse(b.answeredAt ?? b.createdAt ?? "") -
        Date.parse(a.answeredAt ?? a.createdAt ?? "")
    );
