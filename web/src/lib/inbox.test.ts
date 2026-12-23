import { expect, test } from "bun:test";
import { askIcon, ended } from "./inbox";
import type { Ask } from "./zero";

const ask = (over: Partial<Ask>): Ask => ({
  agent: { name: "claude" },
  body: "",
  id: "a",
  kind: "question",
  options: [],
  state: "answered",
  title: "Keep it?",
  ...over,
});

test("a row's icon says its kind", () => {
  expect(askIcon(ask({ kind: "run" }))).toBe("terminal");
  expect(
    askIcon(
      ask({
        kind: "approve",
        linear: { issue: "WEB-1" } as unknown as Ask["linear"],
      })
    )
  ).toBe("ticket");
  expect(askIcon(ask({ kind: "approve", title: "Post to Slack?" }))).toBe(
    "slack"
  );
  expect(askIcon(ask({ kind: "approve", title: "Call Linear?" }))).toBe(
    "shield"
  );
  expect(askIcon(ask({ kind: "permission" }))).toBe("shield");
  expect(askIcon(ask({ kind: "choice" }))).toBe("hand-3");
});

test("how an answered ask ended", () => {
  expect(ended(ask({}))).toBeNull();
  expect(ended(ask({ state: "declined", kind: "run" }))).toBe("Declined");
  expect(ended(ask({ state: "expired" }))).toBe("Expired");
  expect(ended(ask({ kind: "run", status: "lost" }))).toBe("Lost");
  expect(ended(ask({ kind: "run", exitCode: 3 }))).toBe("Ran, exited 3");
  expect(ended(ask({ kind: "run", approvedBy: "rule" }))).toBe(
    "Ran by your rule"
  );
  expect(ended(ask({ kind: "run", exitCode: 0 }))).toBe("Ran");
});
