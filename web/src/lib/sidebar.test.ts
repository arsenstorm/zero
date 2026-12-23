import { expect, test } from "bun:test";
import {
  glidePlan,
  leadOpens,
  why,
  workerState,
  workersCalling,
} from "./sidebar";
import type { BoardRow } from "./zero";

const row = (more: Partial<BoardRow>): BoardRow => ({
  session: "s",
  task: "A task",
  state: "idle",
  asks: [],
  ...more,
});
const issue = (ticket: string, state: "you" | "over", text: string) => ({
  ticket,
  state,
  text,
  since: 0,
});

test("the icon's tip says why: the ask, the issue's row, what is over to the user, the trouble", () => {
  expect(
    why(row({ state: "needsYou", asks: [{ id: "a", title: "Merge it?" }] }))
  ).toBe("Ask: Merge it?");
  expect(
    why(
      row({
        state: "needsYou",
        asks: [{ id: "r", title: "Run", kind: "run", command: "make test" }],
      })
    )
  ).toBe("Ask: make test");
  // Its own ask before a worker's; a worker's alone says whose.
  const team = [
    {
      session: "w",
      state: "needsYou" as const,
      asks: [{ id: "w1", title: "Which branch?" }],
    },
  ];
  expect(
    why(
      row({
        state: "needsYou",
        own: "needsYou",
        asks: [
          { id: "w1", title: "Which branch?" },
          { id: "a", title: "Merge it?" },
        ],
        team,
      })
    )
  ).toBe("Ask: Merge it?");
  expect(
    why(
      row({
        state: "needsYou",
        own: "needsYou",
        asks: [{ id: "w1", title: "Which branch?" }],
        team,
      })
    )
  ).toBe("A worker's ask: Which branch?");
  expect(
    why(
      row({
        state: "needsYou",
        issues: [
          issue("U-1", "you", "merge on your go"),
          issue("U-2", "you", "x"),
          issue("U-3", "over", "y"),
        ],
      })
    )
  ).toBe("U-1: merge on your go · 2 rows on you");
  expect(
    why(
      row({
        state: "handed",
        issues: [issue("U-3", "over", "deploy it")],
        needs: "Read it",
      })
    )
  ).toBe("U-3: deploy it");
  expect(why(row({ state: "handed", needs: "Read it before the tag" }))).toBe(
    "Read it before the tag"
  );
  expect(
    why(row({ state: "trouble", trouble: "No output for 20 minutes" }))
  ).toBe("No output for 20 minutes");
});

test("else the state's name: the lead's own, Offline when it isn't running; a worker's its own", () => {
  // The team's state is a worker's; the icon is the lead's own.
  expect(why(row({ state: "needsYou", own: "working" }))).toBe("Working");
  expect(why(row({ state: "working", online: false }))).toBe("Offline");
  expect(why(row({ state: "needsYou" }))).toBe("Needs you");
  const lead = row({
    state: "needsYou",
    own: "idle",
    issues: [issue("U-1", "you", "the lead's")],
  });
  expect(
    why(lead, {
      session: "w",
      state: "needsYou",
      asks: [{ id: "w1", title: "Which branch?" }],
    })
  ).toBe("Ask: Which branch?");
  expect(why(lead, { session: "w", state: "needsYou" })).toBe("Needs you");
  expect(
    why(lead, { session: "w", state: "handed", needs: "Check the copy" })
  ).toBe("Check the copy");
});

test("a worker's state: its own, Offline with a lead that isn't running, its task's word before the team lists it", () => {
  const lead = row({ state: "working", online: false });
  expect(workerState(lead, { session: "w", state: "working" })).toBe("offline");
  expect(workerState(lead, { session: "w", state: "done" })).toBe("done");
  expect(
    workerState(row({ state: "working" }), { session: "w", state: "waiting" })
  ).toBe("waiting");
  expect(workerState(lead, undefined, { status: "starting" })).toBe("working");
  expect(workerState(lead, undefined, { status: "idle" })).toBe("idle");
  expect(workerState(lead, undefined, { status: "failed" })).toBe("trouble");
  expect(why(lead, { session: "w", state: "working" })).toBe("Offline");
});

test("the list's glide: new rows arrive, moved rows glide by their change, gone rows leave", () => {
  const before = new Map([
    ["a", 0],
    ["b", 31],
    ["c", 62],
  ]);
  expect(
    glidePlan(
      before,
      new Map([
        ["a", 0],
        ["c", 31],
        ["d", 62],
      ])
    )
  ).toEqual({ arrive: ["d"], move: [["c", 31]], leave: ["b"] });
  expect(glidePlan(before, before)).toEqual({
    arrive: [],
    move: [],
    leave: [],
  });
});

test("a card under a lead at any depth: the oldest opens, on its worker's page, else the Inbox", () => {
  const lead = row({
    state: "needsYou",
    own: "working",
    // Oldest first, as zerod lists them; the lead's own isn't a worker's.
    asks: [
      { id: "mine", title: "Merge?" },
      { id: "old", title: "Sign in?" },
      { id: "new", title: "Allow this command?" },
    ],
    // w's worker ww holds "old"; w's list holds its worker's too.
    team: [
      {
        session: "w",
        state: "needsYou",
        asks: [
          { id: "new", title: "Allow this command?" },
          { id: "old", title: "Sign in?" },
        ],
      },
      {
        session: "ww",
        state: "needsYou",
        asks: [{ id: "old", title: "Sign in?" }],
      },
    ],
  });
  expect(workersCalling(lead)).toEqual({
    ask: "old",
    worker: "ww",
    workers: 2,
    words: "2 workers need you",
  });
  expect(leadOpens(lead, [{ id: "ww" }]).to).toEqual({
    to: "/t/$id",
    params: { id: "ww" },
  });
  expect(leadOpens(lead, []).to).toEqual({
    to: "/inbox",
    search: { ask: "old" },
  });
  // None under it: its own page. Its own Needs you: its own page, its card first.
  expect(workersCalling(row({ asks: [{ id: "a", title: "?" }] }))).toBeNull();
  expect(leadOpens(row({}), [])).toEqual({
    called: null,
    id: "s",
    to: { to: "/t/$id", params: { id: "s" } },
  });
  expect(leadOpens({ ...lead, own: "needsYou" }, []).to).toEqual({
    to: "/t/$id",
    params: { id: "s" },
  });
  // A worker whose only card is its worker's: the deeper one opens.
  expect(
    workersCalling(
      row({
        asks: [{ id: "a", title: "?" }],
        team: [
          { session: "w", state: "needsYou", asks: [{ id: "a", title: "?" }] },
          { session: "ww", state: "needsYou", asks: [{ id: "a", title: "?" }] },
        ],
      })
    )?.worker
  ).toBe("ww");
  // One worker, one card: its words.
  expect(
    workersCalling(
      row({
        asks: [{ id: "a", title: "?" }],
        team: [
          { session: "w", state: "needsYou", asks: [{ id: "a", title: "?" }] },
        ],
      })
    )?.words
  ).toBe("1 worker needs you");
});
