import { expect, test } from "bun:test";
import { stamp } from "./timeline";

test("a stamp says the day only before today, and the year only before this year", () => {
  const now = new Date(2026, 11, 1, 23, 0).getTime();
  expect(stamp(new Date(2026, 11, 1, 22, 42).getTime(), now, "en-GB")).toBe("22:42");
  expect(stamp(new Date(2026, 11, 1, 17, 39).getTime(), now, "en-US")).toBe("5:39 PM");
  expect(stamp(new Date(2026, 9, 7, 17, 39).getTime(), now, "en-US")).toMatch(/^Oct 7\D+5:39 PM$/);
  expect(stamp(new Date(2025, 9, 7, 17, 39).getTime(), now, "en-US")).toMatch(/^Oct 7, 2025\D+5:39 PM$/);
});

test("Zero's word about a run reads as its command and how it ended", async () => {
  const { askNotice, notices } = await import("./timeline");
  const ran = "The user ran your command k3x9ab (`gh pr checks 151\n  --json name`). It succeeded (exit 0). Last of its output:\n```\nlint\tpass\nThe user ran your command in a fence\n```";
  expect(askNotice(ran)).toEqual({ id: "k3x9ab", name: "gh pr checks 151", command: true, outcome: "ran", tone: undefined, output: "lint\tpass\nThe user ran your command in a fence" });
  expect(askNotice("The user ran your command a (`make`). It FAILED with exit 2. It printed nothing.")).toMatchObject({ outcome: "ran, exited 2", tone: "red", output: null });
  expect(askNotice("The user stopped your command a (`sleep 9`) while it ran. It printed nothing.")?.outcome).toBe("stopped");
  expect(askNotice("Zero stopped your command a (`sleep 9`): it ran past its time limit. It printed nothing.")?.outcome).toBe("timed out");
  expect(askNotice("The user ran your command a (`x`), but Zero lost track of it while it ran: it may or may not have finished. Check what it did before running it again.")).toMatchObject({ outcome: "lost", tone: "orange" });
  expect(askNotice("The user rejected your command a (`rm -rf /`): not that one")).toMatchObject({ outcome: "declined", output: "not that one" });
  expect(askNotice('The user answered your ask b ("Ship it?"): Yes')).toMatchObject({ id: "b", name: "Ship it?", command: false, outcome: "Yes" });
  expect(askNotice('Your ask b ("Ship it?") expired without an answer from the user. Go on.')?.outcome).toBe("expired");
  expect(askNotice("Your ask is odd")).toBeNull();
  // Two in one message, each its own; a fence's lines never start one.
  expect(notices(`${ran}\nThe user answered your ask b ("Ship it?"): Yes`).length).toBe(2);
  expect(notices("Anything else\nThe user ran your command")).toEqual(["Anything else\nThe user ran your command"]);
});

test("a step that asked through Zero is found by its ask's id, else by its command", async () => {
  const { askOf, askState } = await import("./timeline");
  const step = (command: string, output = "") => ({ id: "i", status: "done", at: 10_000, kind: { type: "command", command, cwd: "/", output } }) as never;
  const ask = (id: string, over: object = {}) => ({ id, kind: "run", command: "make test", title: "Run a command", state: "answered", options: [], createdAt: new Date(9_000).toISOString(), ...over }) as never;
  expect(askOf(step("zero run 'make test' --async", "Asked: ask abc123"), [ask("zzz999"), ask("abc123")])).toMatchObject({ id: "abc123" });
  expect(askOf(step("zero run 'make test'"), [ask("old111", { createdAt: new Date(1_000).toISOString() }), ask("new222")])).toMatchObject({ id: "new222" });
  expect(askOf(step("make test"), [ask("abc123")])).toBeNull();
  expect(askState(ask("a", { exitCode: 2 }))).toEqual({ words: "ran, exited 2", tone: "red" });
  expect(askState(ask("a", { status: "timeout", exitCode: 143 })).words).toBe("timed out");
  expect(askState(ask("a", { state: "running" })).words).toBe("running");
  expect(askState(ask("a", { kind: "choice", choice: 1, options: ["Yes", "No"] })).words).toBe("No");
});
