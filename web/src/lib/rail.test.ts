import { expect, test } from "bun:test";
import {
  type Accounts,
  accountsOf,
  answered,
  byCli,
  dropAt,
  fullest,
  level,
  limited,
  loginEnd,
  machinesLine,
  makesWay,
  middle,
  movedTo,
  needsYouIn,
  resets,
  shown,
  signedOutLogins,
  stale,
  type Usage,
  used,
} from "./rail";
import type { Ask, BoardRow } from "./zero";

const RESETS = /^Resets \S+/u;

const now = 1_000_000;
const usage = (
  fiveHours: number,
  week: number,
  more: Partial<Usage> = {}
): Usage => ({
  limited: false,
  windows: [
    {
      name: "5 hours",
      used: fiveHours,
      resetsAt: now + 3600,
      readAt: now - 60,
    },
    { name: "7 days", used: week, resetsAt: now + 86_400, readAt: now - 60 },
  ],
  ...more,
});

test("a meter's colour: grey, orange from 70%, red from 90%", () => {
  expect([0.69, 0.7, 0.89, 0.9, 1].map(level)).toEqual([
    "normal",
    "high",
    "high",
    "critical",
    "critical",
  ]);
});

test("an account's use is its fullest window, the week on a tie, all of it at a limit", () => {
  expect(used(usage(0.4, 0.85), now)).toBe(0.85);
  expect(fullest(usage(0.5, 0.5), now)?.name).toBe("7 days");
  // A window past its reset counts as unused.
  expect(
    used(
      {
        limited: false,
        windows: [{ name: "5 hours", used: 0.9, resetsAt: now - 1 }],
      },
      now
    )
  ).toBe(0);
  expect(
    used(usage(0.2, 0.3, { limited: true, resetsAt: now + 60 }), now)
  ).toBe(1);
  // A limit whose reset has passed holds no longer.
  expect(limited({ limited: true, resetsAt: now - 1, windows: [] }, now)).toBe(
    false
  );
  expect(limited({ limited: true, windows: [] }, now)).toBe(true);
});

test("old figures say how old", () => {
  expect(stale(usage(0, 0), now)).toBeNull();
  const old = (minutes: number): Usage => ({
    limited: false,
    windows: [{ name: "7 days", used: 0, readAt: now - minutes * 60 }],
  });
  expect(stale(old(45), now)).toBe("Checked 45 min ago");
  expect(stale(old(180), now)).toBe("Checked 3 h ago");
  expect(stale(old(3 * 1440), now)).toBe("Checked 3 days ago");
});

test("the accounts shown: the last used first, then the most used, those at a limit last", () => {
  const accounts: Accounts = accountsOf({
    signins: [
      { id: "full", cli: "claude", kind: "claudeHome", label: "full" },
      { id: "busy", cli: "claude", kind: "claudeHome", label: "busy" },
      { id: "recent", cli: "codex", kind: "codexHome", label: "recent" },
      { id: "key", cli: "opencode", kind: "apiKey", label: "key" },
      { id: "unread", cli: "claude", kind: "token", label: "unread" },
    ],
    usage: {
      full: usage(1, 0.5, { limited: true, resetsAt: now + 600 }),
      busy: usage(0.2, 0.92),
      recent: usage(0.1, 0.1),
      key: { limited: false, windows: [], noLimits: true },
      unread: { limited: false, windows: [] },
    },
    lastTurn: { recent: now - 10, full: now },
  });
  expect(shown(accounts, now).map((r) => r.signin.id)).toEqual([
    "recent",
    "busy",
    "key",
    "full",
  ]);
  expect(
    byCli(shown(accounts, now)).map((g) => g.map((r) => r.signin.id))
  ).toEqual([["recent"], ["busy", "full"], ["key"]]);
});

test("an older zerod's answer, without usage, reads as none", () => {
  expect(accountsOf({ signins: [], defaults: {} })).toEqual({
    signins: [],
    defaults: {},
    usage: {},
    refused: {},
    lastTurn: {},
    failed: {},
    replaced: {},
  });
});

test("a workspace's dot: a task in it, or one of its workers, needs the user", () => {
  const row = (
    session: string,
    workspace: string | undefined,
    state: BoardRow["state"],
    own?: BoardRow["state"]
  ): BoardRow => ({
    session,
    task: session,
    workspace,
    state,
    own,
    asks: [],
  });
  const rows = [
    row("a", "acme", "working"),
    row("b", "acme", "needsYou", "working"),
    row("c", undefined, "needsYou"),
    row("d", "home", "done"),
  ];
  expect(needsYouIn(rows, "acme")).toBe(true);
  expect(needsYouIn(rows, "zero")).toBe(true);
  expect(needsYouIn(rows, "home")).toBe(false);
});

test("the answered asks, newest answer first", () => {
  const ask = (
    id: string,
    state: Ask["state"],
    createdAt: string,
    answeredAt?: string
  ): Ask => ({
    id,
    kind: "choice",
    title: id,
    body: "",
    options: [],
    state,
    createdAt,
    answeredAt,
    agent: { name: "zerod-x" },
  });
  const asks = [
    ask("open", "waiting", "2026-12-01T10:00:00Z"),
    ask("early", "answered", "2026-12-01T08:00:00Z", "2026-12-01T09:00:00Z"),
    ask("late", "answered", "2026-12-01T07:00:00Z", "2026-12-01T11:00:00Z"),
    ask("lapsed", "expired", "2026-12-01T10:30:00Z"),
    ask("taking", "pending", "2026-12-01T12:00:00Z"),
    // zerod's own status notes ("Working", "Offline") come answered: the user never answered them.
    {
      ...ask(
        "status",
        "answered",
        "2026-12-01T12:30:00Z",
        "2026-12-01T12:30:00Z"
      ),
      kind: "note",
    },
  ];
  expect(answered(asks).map((a) => a.id)).toEqual(["late", "lapsed", "early"]);
});

test("when a window resets: minutes, then hours and minutes, then its day", () => {
  expect(resets(1000 + 20, 1000)).toBe("Resets in 1m");
  expect(resets(1000 + 44 * 60, 1000)).toBe("Resets in 44m");
  expect(resets(1000 + (4 * 60 + 44) * 60, 1000)).toBe("Resets in 4h 44m");
  expect(resets(1000 + 3 * 86_400, 1000)).toMatch(RESETS);
});

test("a long name is cut in its middle, its start and end kept", () => {
  expect(middle("work@example.com")).toBe("work@example.com");
  expect(middle("a-very-long-account-name@example.com")).toBe(
    "a-very-long-a…@example.com"
  );
  expect(middle("a-very-long-account-name@example.com")).toHaveLength(26);
  expect(middle("abcdefghij", 5)).toBe("ab…ij");
});

test("a dragged tile lands past each tile whose middle it crossed; those between make way", () => {
  // Third of five, 38 px a step.
  expect(dropAt(2, 0, 5)).toBe(2);
  expect(dropAt(2, 18, 5)).toBe(2);
  expect(dropAt(2, 20, 5)).toBe(3);
  expect(dropAt(2, -60, 5)).toBe(0);
  expect(dropAt(2, 500, 5)).toBe(4);
  expect(dropAt(2, -500, 5)).toBe(0);
  // Dragged down from 1 to 3: tiles 2 and 3 move up a step, the rest stay.
  expect([0, 1, 2, 3, 4].map((i) => makesWay(i, 1, 3))).toEqual([
    0, 0, -38, -38, 0,
  ]);
  expect([0, 1, 2, 3, 4].map((i) => makesWay(i, 3, 1))).toEqual([
    0, 38, 38, 0, 0,
  ]);
  expect(movedTo(["a", "b", "c", "d"], 1, 3)).toEqual(["a", "c", "d", "b"]);
  expect(movedTo(["a", "b", "c", "d"], 3, 0)).toEqual(["d", "a", "b", "c"]);
  expect(movedTo(["a", "b"], 1, 1)).toEqual(["a", "b"]);
});

test("machinesLine: nothing when only here; here and the linked machines that have it", () => {
  expect(machinesLine(undefined)).toBeNull();
  expect(machinesLine(["MacBook"])).toBeNull();
  expect(machinesLine(["MacBook", "Studio"])).toBe("Also on Studio");
  expect(machinesLine(["MacBook", "Studio", "M1"])).toBe(
    "Also on Studio and M1"
  );
  expect(machinesLine(["a", "b", "c", "d"])).toBe("Also on 3 other machines");
});

// Noon UTC, so the day is the same in every time zone a check runs in.
const jan = (day: number) => Date.UTC(2027, 0, day, 12) / 1000;
const login = {
  id: "c1",
  cli: "claude",
  kind: "claudeHome",
  label: "a@b",
} as const;

test("a login's end: its date, its last 3 days, and once past or refused, signed out", () => {
  const ends = (endsAt?: number, signedOut?: string[]) =>
    accountsOf({
      signins: [login],
      endsAt: endsAt ? { c1: endsAt } : undefined,
      signedOut,
    });
  expect(loginEnd(ends(jan(30)), login, jan(2), "en-GB")).toEqual({
    state: "ok",
    line: "Signs out on 30 Jan",
  });
  expect(loginEnd(ends(jan(30)), login, jan(27) - 1, "en-GB")?.state).toBe(
    "ok"
  );
  expect(loginEnd(ends(jan(30)), login, jan(27), "en-GB")?.state).toBe("soon");
  expect(loginEnd(ends(jan(1)), login, jan(2), "en-GB")).toEqual({
    state: "ended",
    line: "Signed out on 1 Jan",
  });
  expect(loginEnd(ends(undefined, ["c1"]), login, jan(2), "en-GB")).toEqual({
    state: "ended",
    line: "Signed out",
  });
  // Another year's date says its year; an end zerod doesn't know, a key, and a sign-in under way say nothing.
  expect(
    loginEnd(ends(Date.UTC(2028, 0, 30, 12) / 1000), login, jan(2), "en-GB")
      ?.line
  ).toBe("Signs out on 30 Jan 2028");
  expect(loginEnd(ends(), login, jan(2))).toBeNull();
  expect(
    loginEnd(ends(jan(1)), { ...login, kind: "apiKey" }, jan(2))
  ).toBeNull();
  expect(
    loginEnd(ends(jan(1)), { ...login, pending: true }, jan(2))
  ).toBeNull();
  expect(signedOutLogins(ends(jan(1)), jan(2)).map((s) => s.id)).toEqual([
    "c1",
  ]);
  expect(signedOutLogins(ends(jan(30)), jan(2))).toEqual([]);
});
