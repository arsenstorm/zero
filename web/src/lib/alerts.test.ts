import { expect, test } from "bun:test";
import {
  announced,
  askAlert,
  brief,
  changes,
  kindKey,
  needingYou,
  noteData,
  ownAsk,
  wanted,
} from "./alerts";
import type { Ask, BoardRow } from "./zero";

const row = (
  session: string,
  state: BoardRow["state"],
  more: Partial<BoardRow> = {}
): BoardRow => ({ session, task: `Task ${session}`, state, asks: [], ...more });

test("a task coming to need the user, finish or get stuck is told; work and idle are not", () => {
  const old = [
    row("a", "working"),
    row("b", "working"),
    row("c", "working"),
    row("d", "idle"),
  ];
  const now = [
    row("a", "needsYou", { asks: [{ id: "q1", title: "Ship it?" }] }),
    row("b", "done", { now: "Merged" }),
    row("c", "trouble", { trouble: "Looks stuck" }),
    row("d", "working"),
  ];
  const { alerts, cleared } = changes(old, now, new Map());
  expect(alerts.map((a) => [a.session, a.kind, a.body])).toEqual([
    ["a", "needsYou", "Ship it?"],
    ["b", "finished", "Done: Merged"],
    ["c", "trouble", "In trouble: Looks stuck"],
  ]);
  expect(cleared).toEqual([]);
});

test("moved on, or gone from the board, its notification is cleared", () => {
  const old = [row("a", "needsYou"), row("b", "done")];
  const { alerts, cleared } = changes(old, [row("a", "working")], new Map());
  expect(alerts).toEqual([]);
  expect(cleared).toEqual(["a", "b"]);
});

test("what stood when the page opened, and a reply to a turn Zero started, are not news", () => {
  const first = [row("a", "done", { now: "Merged" })];
  const said = announced(first);
  // A moment's work on an event, then back to done: nothing new.
  expect(changes([row("a", "working")], first, said).alerts).toEqual([]);
  expect(
    changes(
      [row("q", "working")],
      [row("q", "answered", { quiet: true })],
      said
    ).alerts
  ).toEqual([]);
});

test("a worker's ask is its lead's, and counts in the title", () => {
  const lead = row("l", "needsYou", {
    own: "working",
    asks: [{ id: "w1", title: "Allow rm?" }],
  });
  const { alerts } = changes([row("l", "working")], [lead], new Map());
  expect(alerts.map((a) => a.body)).toEqual(["A worker needs you: Allow rm?"]);
  expect(needingYou([lead, row("x", "done")])).toBe(1);
});

test("markdown is read plain and short", () => {
  expect(
    brief("## Done\n- **Merged** [PR](https://x)\n```\ncode\n```\n`ok`")
  ).toBe("Done · Merged PR · code · ok");
  expect(brief("a".repeat(300)).length).toBe(200);
});

test("an ask is told as its own only when no Zero task asked it, and never a note", () => {
  const ask = (name: string, more: Partial<Ask> = {}): Ask =>
    ({
      id: "a",
      kind: "choice",
      title: "Go?",
      body: "",
      options: [],
      state: "waiting",
      agent: { name },
      ...more,
    }) as Ask;
  const tasks = (id: string) => id === "t1";
  expect(ownAsk(ask("terminal-1"), tasks)).toBe(true);
  expect(ownAsk(ask("zerod-t1"), tasks)).toBe(false);
  expect(
    ownAsk(ask("zerod-x", { agent: { name: "zerod-x", ref: "t1" } }), tasks)
  ).toBe(false);
  expect(ownAsk(ask("terminal-1", { kind: "note" }), tasks)).toBe(false);
  expect(ownAsk(ask("terminal-1", { state: "answered" }), tasks)).toBe(false);
});

test("Zero for Mac's notification carries an ask's id and options, else the task's id", () => {
  const ask = {
    id: "q1",
    kind: "choice",
    title: "Ship it?",
    body: "",
    options: ["Ship", "Wait"],
    state: "waiting",
    agent: { name: "terminal-1" },
  } as Ask;
  expect(noteData(askAlert(ask), ask)).toEqual({
    ask: "q1",
    options: ["Ship", "Wait"],
  });
  const [alert] = changes(
    [row("a", "working")],
    [row("a", "needsYou", { asks: [{ id: "q2", title: "Go?" }] })],
    new Map()
  ).alerts;
  expect(alert && noteData(alert)).toEqual({ session: "a" });
});

test("each kind is told unless turned off in this browser, a worker's and a terminal's ask as needing the user", () => {
  const old = ["a", "b", "c", "d", "e", "f", "g"].map((s) => row(s, "working"));
  const now = [
    row("a", "needsYou", { asks: [{ id: "q1", title: "Ship it?" }] }),
    row("b", "handed", { needs: "Review the PR" }),
    row("c", "done"),
    row("d", "waiting"),
    row("e", "answered"),
    row("f", "trouble"),
    row("g", "blocked"),
  ];
  const { alerts } = changes(old, now, new Map());
  const worker = changes(
    [row("w", "working")],
    [row("w", "needsYou", { own: "working" })],
    new Map()
  ).alerts;
  const terminal = askAlert({
    id: "t",
    kind: "choice",
    title: "Go?",
    body: "",
    options: [],
    state: "waiting",
    agent: { name: "terminal-1" },
  } as Ask);
  const all = [...alerts, ...worker, terminal];
  const told = (off: string[]) =>
    all
      .filter((a) => wanted(a, (k) => (off.includes(k) ? "off" : null)))
      .map((a) => a.session);
  expect(told([])).toEqual(["a", "b", "c", "d", "e", "f", "g", "w", "ask-t"]);
  expect(told([kindKey("finished")])).toEqual([
    "a",
    "b",
    "f",
    "g",
    "w",
    "ask-t",
  ]);
  expect(told([kindKey("needsYou")])).toEqual(["c", "d", "e", "f", "g"]);
  expect(told([kindKey("trouble")])).toEqual([
    "a",
    "b",
    "c",
    "d",
    "e",
    "w",
    "ask-t",
  ]);
  expect(
    told([kindKey("needsYou"), kindKey("finished"), kindKey("trouble")])
  ).toEqual([]);
});
