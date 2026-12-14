import { expect, test } from "bun:test";
import { must } from "./must";
import { stamp } from "./words";

const OCT_PM = /^Oct 7\D+5:39 PM$/u;
const OCT_7_DATE = /^Oct 7, 2025\D+5:39 PM$/u;

test("a stamp says the day only before today, and the year only before this year", () => {
  const now = new Date(2026, 11, 1, 23, 0).getTime();
  expect(stamp(new Date(2026, 11, 1, 22, 42).getTime(), now, "en-GB")).toBe(
    "22:42"
  );
  expect(stamp(new Date(2026, 11, 1, 17, 39).getTime(), now, "en-US")).toBe(
    "5:39 PM"
  );
  expect(stamp(new Date(2026, 9, 7, 17, 39).getTime(), now, "en-US")).toMatch(
    OCT_PM
  );
  expect(stamp(new Date(2025, 9, 7, 17, 39).getTime(), now, "en-US")).toMatch(
    OCT_7_DATE
  );
});

test("Zero's word about a run reads as its command and how it ended", async () => {
  const { askNotice, notices } = await import("./timeline");
  const ran =
    "The user ran your command k3x9ab (`gh pr checks 151\n  --json name`). It succeeded (exit 0). Last of its output:\n```\nlint\tpass\nThe user ran your command in a fence\n```";
  expect(askNotice(ran)).toEqual({
    id: "k3x9ab",
    name: "gh pr checks 151",
    command: true,
    outcome: "ran",
    tone: undefined,
    output: "lint\tpass\nThe user ran your command in a fence",
  });
  expect(
    askNotice(
      "The user ran your command a (`make`). It FAILED with exit 2. It printed nothing."
    )
  ).toMatchObject({ outcome: "ran, exited 2", tone: "red", output: null });
  expect(
    askNotice(
      "The user stopped your command a (`sleep 9`) while it ran. It printed nothing."
    )?.outcome
  ).toBe("stopped");
  expect(
    askNotice(
      "Zero stopped your command a (`sleep 9`): it ran past its time limit. It printed nothing."
    )?.outcome
  ).toBe("timed out");
  expect(
    askNotice(
      "The user ran your command a (`x`), but Zero lost track of it while it ran: it may or may not have finished. Check what it did before running it again."
    )
  ).toMatchObject({ outcome: "lost", tone: "orange" });
  expect(
    askNotice(
      "Zero ran your command a (`bench run x`) without a card (Ran by your rule `bench`). It succeeded (exit 0). It printed nothing."
    )
  ).toMatchObject({
    name: "bench run x",
    outcome: "ran",
    by: "Ran by your rule `bench`",
  });
  expect(
    askNotice(
      "Zero ran your command a (`gh pr view 3`) without a card (Approved by Zero's reviewer: reads a PR (public)). It FAILED with exit 1. It printed nothing."
    )
  ).toMatchObject({
    outcome: "ran, exited 1",
    by: "Approved by Zero's reviewer: reads a PR (public)",
  });
  expect(
    askNotice(
      "Zero ran your command a (`x`), but Zero lost track of it while it ran: it may or may not have finished. Check what it did before running it again."
    )
  ).toMatchObject({ outcome: "lost" });
  expect(
    askNotice("The user rejected your command a (`rm -rf /`): not that one")
  ).toMatchObject({ outcome: "declined", output: "not that one" });
  expect(
    askNotice('The user answered your ask b ("Ship it?"): Yes')
  ).toMatchObject({
    id: "b",
    name: "Ship it?",
    command: false,
    outcome: "Yes",
  });
  expect(
    askNotice(
      'Your ask b ("Ship it?") expired without an answer from the user. Go on.'
    )?.outcome
  ).toBe("expired");
  expect(askNotice("Your ask is odd")).toBeNull();
  // Two in one message, each its own; a fence's lines never start one.
  expect(
    notices(`${ran}\nThe user answered your ask b ("Ship it?"): Yes`).length
  ).toBe(2);
  expect(notices("Anything else\nThe user ran your command")).toEqual([
    "Anything else\nThe user ran your command",
  ]);
});

test("a step that asked through Zero is found by its ask's id, else by its command", async () => {
  const { askOf, askState } = await import("./timeline");
  const step = (command: string, output = "") =>
    ({
      id: "i",
      status: "done",
      at: 10_000,
      kind: { type: "command", command, cwd: "/", output },
    }) as never;
  const ask = (id: string, over: object = {}) =>
    ({
      id,
      kind: "run",
      command: "make test",
      title: "Run a command",
      state: "answered",
      options: [],
      createdAt: new Date(9000).toISOString(),
      ...over,
    }) as never;
  expect(
    askOf(step("zero run 'make test' --async", "Asked: ask abc123"), [
      ask("zzz999"),
      ask("abc123"),
    ])
  ).toMatchObject({ id: "abc123" });
  expect(
    askOf(step("zero run 'make test'"), [
      ask("old111", { createdAt: new Date(1000).toISOString() }),
      ask("new222"),
    ])
  ).toMatchObject({ id: "new222" });
  expect(askOf(step("make test"), [ask("abc123")])).toBeNull();
  // A write through Zero's connection asks too: its approval in the step's place.
  expect(
    askOf(
      step(
        "zero linear 'mutation { issueUpdate }'",
        "It's a mutation, so it needs the user's approval: asked them (ask lin123)."
      ),
      [ask("lin123", { kind: "approve" })]
    )
  ).toMatchObject({ id: "lin123" });
  expect(askState(ask("a", { exitCode: 2 }))).toEqual({
    words: "ran, exited 2",
    tone: "red",
  });
  expect(askState(ask("a", { status: "timeout", exitCode: 143 })).words).toBe(
    "timed out"
  );
  expect(askState(ask("a", { state: "running" })).words).toBe("running");
  expect(
    askState(ask("a", { kind: "choice", choice: 1, options: ["Yes", "No"] }))
      .words
  ).toBe("No");
});

test("a command's row says the line that says something", async () => {
  const { commandLine } = await import("./timeline");
  const { toolName } = await import("./words");
  expect(commandLine("cd web && bun test src\necho done")).toBe("bun test src");
  expect(commandLine("python3 - <<'EOF'\nprint(1)\nEOF")).toBe(
    "python3 - · print(1)"
  );
  expect(toolName("mcp__linear-server__list_comments")).toBe(
    "Linear · list comments"
  );
  expect(toolName("Agent")).toBe("Subagent");
  expect(toolName("Read")).toBe("Read");
});

test("a joined message is a row for each part; a worker's report gives its name and what it says", async () => {
  const { givenRows, moved, worker } = await import("./timeline");
  const text =
    "Worker Parser, level 2 finished: done\n```\n<!-- from: x -->\n```\n\n<!-- from: zero -->\nScheduled: look again";
  expect(givenRows("w1", text)).toEqual([
    {
      from: "w1",
      text: "Worker Parser, level 2 finished: done\n```\n<!-- from: x -->\n```",
    },
    { from: "zero", text: "Scheduled: look again" },
  ]);
  expect(worker("Worker Parser, level 2 finished: done\nmore")).toEqual({
    name: "Parser, level 2",
    says: "finished: done",
  });
  expect(worker("Hello")).toBeNull();
  expect(
    moved(
      "The user moved this task under Lead (web) (s-lead): you're its worker now, and you report to it."
    )
  ).toEqual({ says: "Moved under", name: "Lead (web)", id: "s-lead" });
  expect(
    moved(
      "The user gave you a worker: Docs (s-docs). Its reports come to you from now on."
    )
  ).toEqual({ says: "Took on", name: "Docs", id: "s-docs" });
});

test("turns Zero started that needed nothing fold into one row; the last turn and words to the user stay out", async () => {
  const { blocks, rows, quietWords } = await import("./timeline");
  const u = (id: string, text: string) =>
    ({ id, kind: { type: "user", text }, status: "done" }) as never;
  const a = (id: string, text: string) =>
    ({
      id,
      kind: { type: "agent", text, finalAnswer: true },
      status: "done",
    }) as never;
  const c = (id: string, command: string) =>
    ({
      id,
      kind: { type: "command", command, cwd: "/", output: "" },
      status: "done",
    }) as never;
  const report = (id: string) =>
    u(id, "<!-- from: w1 -->\nWorker A finished: ok");
  const made = rows(
    blocks(
      [
        u("1", "Go"),
        a("2", "Started."),
        report("3"),
        c("4", "ls"),
        a("5", "[zero: waiting]"),
        report("6"),
        c("7", "ls"),
        report("8"),
        a("9", "All done."),
      ],
      false
    )
  );
  expect(
    made.map((r) => (r.type === "quiet" ? `${r.id}:${r.turns}` : r.block.type))
  ).toEqual(["user", "answer", "quiet-6:2", "user", "answer"]);
  // A turn that asked the user, or said something to them, is not quiet.
  const asked = rows(
    blocks(
      [
        report("1"),
        c("2", "zero ask 'Ship?'"),
        a("3", "[zero: asked x]"),
        report("4"),
        a("5", "Read this."),
        report("6"),
      ],
      false
    )
  );
  expect(asked.map((r) => r.type)).toEqual([
    "block",
    "block",
    "block",
    "block",
    "block",
    "block",
  ]);
  expect(quietWords(["Parser"], 1, false)).toBe("Parser reported back");
  expect(quietWords(["Parser", "Parser"], 3, false)).toBe(
    "Parser reported back 3 times"
  );
  expect(quietWords(["Zero"], 2, true)).toBe("2 notes from Zero");
  expect(quietWords(["A", "B", "C"], 4, false)).toBe(
    "4 updates from A and others"
  );
});

test("a failed or limited turn's last message is not answered; stuck and limited say so at the end", async () => {
  const { health, labelled, trouble, unanswered } = await import("./timeline");
  const u = (id: string, text: string) =>
    ({ id, kind: { type: "user", text }, status: "done" }) as never;
  const a = (id: string) =>
    ({
      id,
      kind: { type: "agent", text: "ok", finalAnswer: true },
      status: "done",
    }) as never;
  const failure = {
    kind: "network",
    message: "the network dropped",
    again: "Zero tries again in a minute.",
  };
  const items = [
    u("1", "Go"),
    a("2"),
    u("3", "Again"),
    u("4", "<!-- from: zero -->\nCarry on"),
  ];
  expect(unanswered({ items, failure })).toEqual({
    id: "3",
    what: "the network dropped",
    again: "Zero tries again in a minute.",
  });
  expect(unanswered({ items: [...items, a("5")], failure })).toBeNull();
  expect(unanswered({ items, failure, approvals: [{}] })).toBeNull();
  const usage = { limited: true, resetsAt: 1000 };
  expect(unanswered({ items, usage }, (at) => `T${at}`)).toEqual({
    id: "3",
    what: "the usage limit is reached",
    again: "Zero carries it on once it resets, at T1060000.",
  });
  expect(health({ items, usage }, (at) => `T${at}`)).toEqual({
    label: "Usage limit",
    text: "The provider's usage limit is reached. Resets T1000000.",
  });
  expect(trouble({ items, usage, stalled: "x", failure })).toBe("limited");
  expect(health({ items, stalled: "" })).toEqual({
    label: "Stuck",
    text: "It has stopped making progress.",
  });
  expect(health({ items, failure })).toBeNull();
  expect(labelled("Blocked: no token")).toEqual(["Blocked", "no token"]);
  expect(labelled("The turn failed after a long while: see the log")).toEqual([
    "Error",
    "The turn failed after a long while: see the log",
  ]);
});

test("a day before today is joined to its time with at; words before an ask stay out of the fold; a held event reads as given", async () => {
  const { blocks, rightToLeft, stepWords, toolDetail } = await import(
    "./timeline"
  );
  const now = new Date(2026, 11, 1, 23, 0).getTime();
  expect(stamp(new Date(2026, 9, 7, 17, 39).getTime(), now, "en-US")).toBe(
    "Oct 7 at 5:39 PM"
  );
  const item = (id: string, kind: object) =>
    ({ id, kind, status: "done" }) as never;
  const asked = blocks(
    [
      item("1", { type: "user", text: "Ship it" }),
      item("2", { type: "command", command: "ls", cwd: "/", output: "" }),
      item("3", {
        type: "agent",
        text: "Two ways to do it.",
        finalAnswer: false,
      }),
      item("4", {
        type: "agent",
        text: "[zero: asked ab12cd]",
        finalAnswer: true,
      }),
    ],
    false
  );
  expect(
    asked.map((b) =>
      b.type === "work" ? `work:${b.items.length}` : `${b.type}:${b.item.id}`
    )
  ).toEqual(["user:1", "work:1", "answer:3", "answer:4"]);
  // Its words, then the `zero ask` itself: still the words above the question, the ask's step kept in the work.
  const thenAsk = blocks(
    [
      item("1", { type: "user", text: "File it" }),
      item("2", { type: "command", command: "ls", cwd: "/", output: "" }),
      item("3", { type: "agent", text: "The draft:", finalAnswer: false }),
      item("4", {
        type: "command",
        command: 'zero ask "Create it?" --option Yes',
        cwd: "/",
        output: "",
      }),
      item("5", {
        type: "agent",
        text: "[zero: asked ab12cd]",
        finalAnswer: true,
      }),
    ],
    false
  );
  expect(
    thenAsk.map((b) =>
      b.type === "work" ? `work:${b.items.length}` : `${b.type}:${b.item.id}`
    )
  ).toEqual(["user:1", "work:2", "answer:3", "answer:5"]);
  const held = blocks(
    [
      item("held-1", {
        type: "notice",
        text: "<!-- from: w1 -->\nWorker A finished: one",
        error: false,
      }),
      item("held-2", {
        type: "notice",
        text: "<!-- from: w2 -->\nWorker B finished: two",
        error: false,
      }),
      item("held-3", {
        type: "notice",
        text: "<!-- from: w3 -->\nWorker C finished: three",
        error: false,
      }),
      item("9", {
        type: "user",
        text: "<!-- from: w3 -->\nWorker C finished: three",
      }),
    ],
    false
  );
  expect(held.map((b) => b.type)).toEqual(["user", "user"]);
  expect(
    held[0].type === "user" &&
      held[0].item.kind.type === "user" &&
      held[0].item.kind.text
  ).toBe(
    "<!-- from: w1 -->\nWorker A finished: one\n\n<!-- from: w2 -->\nWorker B finished: two"
  );
  expect(rightToLeft("- مرحبا")).toBe(true);
  expect(rightToLeft("Hello مرحبا")).toBe(false);
  expect(
    toolDetail('{"query":"a long question here","limit":5,"id":"ENG-9"}')
  ).toBe("5 · ENG-9 · a long question here");
  expect(
    stepWords(
      item("t", {
        type: "tool",
        name: "mcp__linear-server__get_issue",
        detail: '{"id":"ENG-9"}',
      })
    )
  ).toEqual({ strong: "Linear · get issue", text: "ENG-9" });
});

test("the advisor's line folds into its step; a zero step is named; a table's cells are read", async () => {
  const { advised, tableCell, toolArgs, toolLink, zeroStep } = await import(
    "./timeline"
  );
  const item = (id: string, kind: object, status = "done") =>
    ({ id, kind, status }) as never;
  const folded = advised([
    item("1", { type: "tool", name: "advisor", detail: "" }),
    item("2", { type: "reasoning", text: "hm" }),
    item("3", {
      type: "agent",
      text: "Advisor: check the lock first.\n\nOn it.",
      finalAnswer: false,
    }),
    item("4", { type: "tool", name: "advisor", detail: "" }),
    item("5", { type: "agent", text: "Adv", finalAnswer: false }),
  ]);
  expect(folded.map((i) => i.id)).toEqual(["1", "2", "3", "4"]);
  expect(folded[0].kind).toEqual({
    type: "tool",
    name: "advisor-took",
    detail: "check the lock first.",
  });
  expect(folded[2].kind.type === "agent" && folded[2].kind.text).toBe("On it.");
  expect(zeroStep("zero spawn 'Fix the parser' --label Parser")).toEqual({
    did: "spawn",
    words: "Started a worker",
    detail: "Parser",
  });
  expect(zeroStep('zero issue ENG-12 waiting "on review" --pr x')).toEqual({
    did: "issue",
    words: "ENG-12 → waiting",
    detail: "on review",
  });
  expect(zeroStep("zero follow https://github.com/acme/app/pull/318")).toEqual({
    did: "follow",
    words: "Followed",
    detail: "acme/app#318",
  });
  expect(zeroStep("zero done --ask")).toBeNull();
  expect(zeroStep("zero tasks")).toBeNull();
  expect(zeroStep("cd x && zero note hi")).toBeNull();
  expect(
    toolArgs('{"url":"https://example.com/a","depth":2,"more":{"a":1}}')
  ).toEqual([
    { key: "url", value: "https://example.com/a" },
    { key: "depth", value: "2" },
    { key: "more", value: '{"a":1}' },
  ]);
  expect(toolLink('{"q":"x","url":"https://example.com/a"}')).toBe(
    "https://example.com/a"
  );
  expect(tableCell("medium. No dry run", "Merge risk")).toEqual({
    type: "risk",
    level: "medium",
    gaps: "No dry run",
  });
  expect(tableCell("Merged", "State")).toEqual({
    type: "state",
    state: "done",
  });
  expect(tableCell("—", "PR")).toEqual({ type: "empty" });
  expect(tableCell("lowercase", "Risk")).toEqual({
    type: "text",
    text: "lowercase",
  });
});

test("zerod's word on what a task follows reads as a card a thing, its events under it", async () => {
  const { followed } = await import("./timeline");
  const text =
    "2 events on what you follow:\n\ngithub/acme/app/318  —  Fix the cart total\nhttps://github.com/acme/app/pull/318\n  sam approved (you: possibly your own action echoing back)\n    https://github.com/acme/app/pull/318#review-1\n  CI failed: unit\n    2 specs failed\n    see the log\nslack/C123\n  A message from Julie";
  expect(followed(text)).toEqual([
    {
      topic: "github/acme/app/318",
      name: "app#318",
      title: "Fix the cart total",
      url: "https://github.com/acme/app/pull/318",
      events: [
        {
          summary: "sam approved",
          body: "",
          url: "https://github.com/acme/app/pull/318#review-1",
          mine: true,
        },
        {
          summary: "CI failed: unit",
          body: "2 specs failed\nsee the log",
          mine: false,
        },
      ],
    },
    {
      topic: "slack/C123",
      name: "C123",
      title: "",
      events: [{ summary: "A message from Julie", body: "", mine: false }],
    },
  ]);
  expect(followed("Scheduled: look again")).toEqual([]);
});

test("Continue with … is offered only for another agent this machine can start", async () => {
  const { carryOns } = await import("./timeline");
  const { startable } = await import("./agents");
  const { providerName } = await import("./models");
  const account = (cli: string) => ({ id: cli, cli, name: cli }) as never;
  const found = { claude: true, codex: true };
  const one = startable({ accounts: { signins: [account("claude")], found } });
  // Codex signed in and found is startable, so it is offered to continue a task.
  expect(
    startable({
      accounts: { signins: [account("claude"), account("codex")], found },
    })
  ).toEqual(["claude", "codex"]);
  // carryOns itself, given two startable agents.
  const two = ["claude", "codex"];
  expect(carryOns("claude", one)).toEqual([]);
  expect(
    carryOns("claude", two).map((p) => `Continue with ${providerName[p]}`)
  ).toEqual(["Continue with Codex"]);
  expect(
    carryOns("codex", two).map((p) => `Continue with ${providerName[p]}`)
  ).toEqual(["Continue with Claude Code"]);
  // OpenCode's task goes to either; OpenCode itself is never offered (it can't read Zero's record).
  expect(carryOns("opencode", [...two, "opencode"])).toEqual([
    "claude",
    "codex",
  ]);
  expect(carryOns("claude", [])).toEqual([]);
});

test("the room a docked card leaves is held, and taken back first by the next one", async () => {
  const { heldHeight } = await import("./timeline");
  // Answered: the page (1000 with the card's 120) stays 1000. Scrolled up, nothing to hold.
  expect(heldHeight(0, 880, 120, 0, true)).toBe(1000);
  expect(heldHeight(0, 880, 120, 0, false)).toBe(0);
  // Paging to a shorter card, then a taller one: held, still held, then outgrown.
  expect(heldHeight(0, 918, 200, 118, true)).toBe(1000);
  expect(heldHeight(1000, 960, 118, 160, true)).toBe(1000);
  expect(heldHeight(1000, 1060, 160, 260, true)).toBe(0);
  // A run ended, then the next ask answered: held once, not added twice.
  expect(heldHeight(1000, 800, 118, 0, true)).toBe(1000);
  // Live and at its end, the page only grows: a step's line gone (1190 after 1240) holds 1240; scrolled up or over, as it was.
  const { liveFloor } = await import("./timeline");
  expect(
    [1200, 1240, 1190, 1260].reduce(
      (floor, h) => liveFloor(floor, h, true, true),
      0
    )
  ).toBe(1260);
  expect(liveFloor(1240, 1190, true, true)).toBe(1240);
  expect(liveFloor(0, 1190, true, false)).toBe(0);
  expect(liveFloor(1240, 1100, false, true)).toBe(1240);
  // An answer grew under it meanwhile, past what was held: the taller of the two.
  expect(heldHeight(1000, 1010, 118, 0, true)).toBe(1128);
});

test("a window keeps whole turns: the newest at the end, the oldest reading up, and nothing while few", async () => {
  const { kept, WINDOW } = await import("./timeline");
  const turn = (n: number) => [
    {
      id: `u${n}`,
      kind: { type: "user" as const, text: `m${n}` },
      status: "done" as const,
    },
    {
      id: `a${n}`,
      kind: { type: "agent" as const, text: `a${n}`, finalAnswer: true },
      status: "done" as const,
    },
  ];
  // A page that began mid-turn: its first items before any message.
  const items = [
    {
      id: "tail",
      kind: { type: "agent" as const, text: "x", finalAnswer: true },
      status: "done" as const,
    },
    ...Array.from({ length: 6 }, (_, n) => turn(n)).flat(),
  ];
  expect(kept(items, true, true, { ...WINDOW, most: 6, keep: 3 })).toBeNull();
  expect(
    kept(items.slice(0, 11), true, true, { ...WINDOW, most: 4, keep: 2 })
  ).toEqual([7, 11]);
  const end = must(
    kept(items, true, true, { ...WINDOW, most: 5, keep: 3 }),
    "The end kept"
  );
  expect(items.slice(...end).map((i) => i.id)).toEqual([
    "u3",
    "a3",
    "u4",
    "a4",
    "u5",
    "a5",
  ]);
  const start = must(
    kept(items, false, true, { ...WINDOW, most: 5, keep: 3 }),
    "The start kept"
  );
  expect(items.slice(...start).map((i) => i.id)).toEqual([
    "tail",
    "u0",
    "a0",
    "u1",
    "a1",
    "u2",
    "a2",
  ]);
});

test("a lead's steps all night are cut by count, never on a side in reach", async () => {
  const { kept } = await import("./timeline");
  const step = (n: number) => ({
    id: `s${n}`,
    kind: {
      type: "command" as const,
      command: "zero tasks",
      output: "",
      cwd: "/",
    },
    status: "done" as const,
  });
  const items = [
    {
      id: "u",
      kind: { type: "user" as const, text: "Lead them" },
      status: "done" as const,
    },
    ...Array.from({ length: 12 }, (_, n) => step(n)),
  ];
  const sizes = { most: 80, keep: 60, items: 10, keepItems: 6 };
  expect(kept(items.slice(0, 10), true, true, sizes)).toBeNull();
  expect(kept(items, true, true, sizes)).toEqual([7, 13]);
  expect(kept(items, false, true, sizes)).toEqual([0, 6]);
  // The top (or foot) within reach: cut, it would be read again at once, and cut again, page after page.
  expect(kept(items, true, false, sizes)).toBeNull();
  expect(kept(items, false, false, sizes)).toBeNull();
});

test("the same error said twice at once is one callout", async () => {
  const { blocks } = await import("./timeline");
  const item = (id: string, kind: object) =>
    ({ id, kind, status: "done" }) as never;
  const error = (id: string, text: string) =>
    item(id, { type: "notice", text, error: true });
  const out = blocks(
    [
      item("1", { type: "user", text: "Go" }),
      error("2", "Your workspace is out of credits."),
      error("3", "Your workspace is out of credits."),
      error("4", "Another failure."),
    ],
    false
  );
  const work = out.find((b) => b.type === "work");
  expect(work?.type === "work" && work.items.map((i) => i.id)).toEqual([
    "2",
    "4",
  ]);
});
