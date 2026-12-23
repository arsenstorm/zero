import { expect, test } from "bun:test";
import {
  bytes,
  type Followed,
  memoryLines,
  memoryTip,
  ranFor,
} from "./details";
import {
  foldedWords,
  followTitle,
  followUrl,
  linkGroups,
  mentionedPR,
  ownLinks,
  shown,
} from "./follows";

const f = (
  topic: string,
  summary: string,
  more: Partial<Followed> = {}
): Followed => ({ session: "s", topic, at: 0, summary, lastPoll: 0, ...more });

test("a follow's title and link come from its summary, the topic before it was read", () => {
  const pr = f(
    "github/acme/api#7",
    "Fix retries · open https://github.com/acme/api/pull/7"
  );
  expect(followTitle(pr)).toBe("Fix retries · open");
  expect(followUrl(pr)).toBe("https://github.com/acme/api/pull/7");
  expect(followTitle(f("slack/C1", ""))).toBe("slack/C1");
  expect(followUrl(f("slack/C1", ""))).toBe("");
});

test("links group by issue: its Linear issue, its pull requests in several repos as one, the rest and channels", () => {
  const issue = f("linear/ENG-1", "ENG-1 Retries", {
    name: "Retries",
    state: "In Progress",
  });
  const api = f("github/acme/api#7", "x", {
    name: "ENG-1: Fix retries",
    state: "open",
  });
  const web = f("github/acme/web#9", "x", {
    name: "ENG-1 Fix retries",
    state: "open",
  });
  const other = f("github/acme/api#8", "x", {
    name: "Bump deps",
    state: "merged",
    closed: true,
  });
  const channel = f("slack/C1", "", { name: "", state: "" });
  const thread = f("slack/C1/171.2", "A thread", { name: "", state: "" });
  const g = linkGroups(
    [issue, api, web, other, channel, thread],
    [{ ticket: "ENG-1", done: false }, { ticket: "ENG-2" }]
  );
  expect(g.issues).toHaveLength(1);
  expect(g.issues[0].issue).toBe(issue);
  expect(g.issues[0].changes).toEqual([
    { name: "Fix retries", state: "open", closed: false, follows: [api, web] },
  ]);
  expect(g.issues[0].folded).toBe(false);
  expect(g.other).toEqual([other, thread]);
  expect(g.channels).toEqual([channel]);
});

test("an issue folds when done on the board, or with no board when all of it closed", () => {
  const closed = f("linear/ENG-3", "", { closed: true });
  expect(linkGroups([closed], [{ ticket: "ENG-3" }]).issues[0].folded).toBe(
    true
  );
  expect(
    linkGroups([closed], [{ ticket: "ENG-3", done: false }]).issues[0].folded
  ).toBe(false);
  // A ticket inside a longer word isn't the ticket.
  expect(
    linkGroups(
      [f("github/a/b#1", "x", { name: "ENG-30 Other" })],
      [{ ticket: "ENG-3" }]
    ).issues
  ).toEqual([]);
});

test("its own links: addresses it doesn't follow, the rest as facts, a mentioned PR when no attribute names one", () => {
  const pr = "https://github.com/acme/api/pull/7";
  const { links, facts } = ownLinks(
    { Bench: "blue-fox", Docs: "https://acme.dev/docs/" },
    "ENG-1",
    [],
    pr
  );
  expect(links).toEqual([
    { title: "api#7", url: pr },
    { title: "acme.dev/docs", url: "https://acme.dev/docs/" },
  ]);
  expect(facts).toEqual([
    { label: "Bench", value: "blue-fox" },
    { label: "Ticket", value: "ENG-1" },
  ]);
  // A followed one is in Links' groups instead; a known team links its ticket.
  const followed = ownLinks(
    { PR: pr },
    "ENG-1",
    [f("github/acme/api#7", `x ${pr}`)],
    null,
    { ENG: "acme" }
  );
  expect(followed).toEqual({
    links: [{ title: "ENG-1", url: "https://linear.app/acme/issue/ENG-1" }],
    facts: [],
  });
});

test("the folded links' line says more only under a link shown", () => {
  expect(foldedWords(1, true)).toBe("1 more, done or closed");
  expect(foldedWords(1, false)).toBe("1 done or closed");
});

test("the latest PR in its words", () => {
  expect(
    mentionedPR([
      null,
      "see https://github.com/a/b/pull/3 and",
      "https://github.com/a/b/pull/1",
    ])
  ).toBe("https://github.com/a/b/pull/3");
  expect(mentionedPR(["nothing"])).toBeNull();
  expect(shown("plain words")).toBe("plain words");
});

test("ages and sizes, short", () => {
  const now = 10 * 86_400_000;
  expect(ranFor(now - 20_000, now)).toBe("1 min");
  expect(ranFor(now - 40 * 60_000, now)).toBe("40 min");
  expect(ranFor(now - 3 * 3_600_000, now)).toBe("3 h");
  expect(ranFor(now - 3 * 86_400_000, now)).toBe("3 d");
  expect(bytes(512 * 1024)).toBe("512 KB");
  expect(bytes(340 * 1024 ** 2)).toBe("340 MB");
  expect(bytes(2.1 * 1024 ** 3)).toBe("2.1 GB");
  expect(bytes(2 * 1024 ** 3)).toBe("2 GB");
});

test("memory short: the four heaviest apps, Zero's tasks added when lighter; the numbers in its tip", () => {
  const group = (name: string, memory: number, tasks = false) => ({
    name,
    memory,
    processes: 2,
    tasks,
  });
  const short = {
    critical: false,
    compressed: 3 * 1024 ** 3,
    swapUsed: 1024 ** 3,
    swapTotal: 4 * 1024 ** 3,
    groups: ["Chrome", "Slack", "Xcode", "Docker", "Mail"].map((n, i) =>
      group(n, (9 - i) * 1024 ** 3)
    ),
  };
  expect(memoryLines(short).map((g) => g.name)).toEqual([
    "Chrome",
    "Slack",
    "Xcode",
    "Docker",
  ]);
  short.groups.push(group("Zero's tasks", 1024 ** 3, true));
  expect(memoryLines(short).map((g) => g.name)).toEqual([
    "Chrome",
    "Slack",
    "Xcode",
    "Docker",
    "Zero's tasks",
  ]);
  expect(memoryTip(short)).toBe("3 GB compressed · swap 1 GB of 4 GB");
  expect(memoryTip({ ...short, swapTotal: 0 })).toBe("3 GB compressed");
});
