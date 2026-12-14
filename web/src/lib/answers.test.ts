import { expect, test } from "bun:test";
import { noticed, onTheirWay, staged, stagedNotice } from "./answers";
import { askNotice, askState } from "./timeline";
import type { Ask, Item } from "./zero";

const ask = (over: Partial<Ask> = {}): Ask => ({
  id: "q1",
  kind: "choice",
  title: "Rerun the failing spec?",
  body: "",
  options: ["Rerun it", "Leave it", "Something else…"],
  state: "waiting",
  agent: { name: "zerod-s1" },
  ...over,
});

// The ask as zerod stages it after the pick (inbox.rs `stage`).
const picked = (a: Ask, option: number | null, text?: string): Ask => ({
  ...a,
  ...staged(a, option, text),
  state: "pending",
});

test("an answer's line from the click is the line zerod's message on it draws", () => {
  const leave = picked(ask(), 1);
  expect(stagedNotice(leave)).toEqual(
    askNotice(
      'The user answered your ask q1 ("Rerun the failing spec?"): Leave it'
    )
  );
  const typed = picked(ask(), 2, " twice, then report ");
  expect(typed.answer).toBe("Something else: twice, then report");
  expect(stagedNotice(typed)).toEqual(
    askNotice(
      'The user answered your ask q1 ("Rerun the failing spec?"): Something else: twice, then report'
    )
  );
  const run = ask({
    kind: "run",
    title: "Run a command",
    command: "make test",
    options: ["Run", "Don't run"],
  });
  expect(stagedNotice(picked(run, 1))).toEqual(
    askNotice("The user rejected your command q1 (`make test`): Don't run")
  );
  const approve = ask({ kind: "approve", options: ["Approve", "Not now"] });
  expect(stagedNotice(picked(approve, 1))).toEqual(
    askNotice(
      'The user declined your ask q1 ("Rerun the failing spec?"): Not now'
    )
  );
});

test("a run picked to run draws no line: its card shows it until it ends", () => {
  const run = ask({ kind: "run", command: "make", options: ["Run", "No"] });
  expect(stagedNotice(picked(run, 0))).toBeNull();
  expect(stagedNotice(picked(run, 1))?.outcome).toBe("declined");
});

test("the step that asked says the answer while zerod holds it, not 'waiting on you'", () => {
  expect(askState(ask({ state: "pending" })).words).toBe("waiting on you");
  expect(askState(picked(ask(), 0)).words).toBe("Rerun it");
  expect(askState(picked(ask(), null, "Not today")).words).toBe("Not today");
  const run = ask({ kind: "run", command: "make", options: ["Run", "No"] });
  expect(askState(picked(run, 1)).words).toBe("declined");
  expect(askState(picked(run, 0)).words).toBe("waiting on you");
});

test("Zero's messages say which asks they are about", () => {
  const item = (text: string): Item =>
    ({ id: text, status: "done", kind: { type: "user", text } }) as Item;
  expect([
    ...noticed([
      item(
        '<!-- from: zero -->\nThe user answered your ask q1 ("A"): Yes\nThe user ran your command q2 (`ls`). It succeeded (exit 0).'
      ),
      item('The user answered your ask q3 ("typed by the user")'),
    ]),
  ]).toEqual(["q1", "q2"]);
});

test("an answer leaves the tray once Zero's message names its ask, another Mac's too", () => {
  const item = (text: string): Item =>
    ({ id: text, status: "done", kind: { type: "user", text } }) as Item;
  const said = [
    item(
      '<!-- from: zero -->\nThe user answered your ask 5ugk8k ("What next?"): defense-agent-matrix'
    ),
  ];
  // Another Mac's ask is listed here as "<id>@<that Mac>"; its agent's message names it as its own Mac does.
  expect(onTheirWay(["5ugk8k@72897a6a", "q9@72897a6a", "q1"], said)).toEqual([
    "q9@72897a6a",
    "q1",
  ]);
});
