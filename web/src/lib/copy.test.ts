import { expect, test } from "bun:test";
import { copyWith, titleLink } from "./copy";
import { lastAnswer, markdown, prompt } from "./copy-task";
import type { Item, ItemKind } from "./zero";

test("a copy goes to the clipboard and says nothing", async () => {
  const said: string[] = [];
  let held = "";
  await copyWith(
    {
      writeText: (text) => {
        held = text;
        return Promise.resolve();
      },
    },
    "zero://pad/p1",
    (s) => said.push(s)
  );
  expect(held).toBe("zero://pad/p1");
  expect(said).toEqual([]);
});

test("a copy the browser refuses, or has no clipboard for, is said", async () => {
  const said: string[] = [];
  await copyWith(
    { writeText: () => Promise.reject(new Error("NotAllowedError")) },
    "x",
    (s) => said.push(s)
  );
  await copyWith(undefined, "x", (s) => said.push(s));
  expect(said).toHaveLength(2);
  expect(said[0]).toContain("couldn't copy");
});

const item = (id: string, kind: ItemKind): Item => ({
  id,
  kind,
  status: "done",
});
const talk = [
  item("u1", { type: "user", text: "Fix [the] build" }),
  item("r1", { type: "reasoning", text: "Thinking" }),
  item("c1", {
    type: "command",
    command: "make test\n# all of it",
    cwd: "/x",
    output: "",
  }),
  item("c2", {
    type: "command",
    command: "ls",
    cwd: "/x",
    output: "",
    description: "List the files",
  }),
  item("f1", {
    type: "fileChange",
    changes: [
      { path: "/x/src/a.ts", kind: "update", diff: "" },
      { path: "b.md", kind: "add", diff: "" },
    ],
  }),
  item("t1", {
    type: "tool",
    name: "WebFetch",
    detail: "https://example.com\nmore",
  }),
  item("a0", { type: "agent", text: "On it.", finalAnswer: false }),
  item("a1", {
    type: "agent",
    text: "Fixed.\n\n[zero: done]",
    finalAnswer: true,
  }),
  item("n1", {
    type: "notice",
    text: "The agent restarted.\nIt carried on.",
    error: false,
  }),
  item("u2", {
    type: "user",
    text: "<!-- from: zero -->\nThe user asked for a status update.",
  }),
  item("held-1", {
    type: "notice",
    text: "<!-- from: Web UI -->\nDone with the rail.",
    error: false,
  }),
];

test("a title as a link keeps its brackets; the last answer loses Zero's ending", () => {
  expect(titleLink("Fix [the] build", "http://z/t/s1")).toBe(
    "[Fix \\[the\\] build](http://z/t/s1)"
  );
  expect(lastAnswer(talk)).toBe("Fixed.");
  expect(lastAnswer(talk.slice(0, 7))).toBeNull();
});

test("a conversation as Markdown: messages and answers under headings, steps a line each", () => {
  expect(markdown("Fix the build", talk)).toBe(
    [
      "# Fix the build",
      "### You\n\nFix [the] build",
      "- `make test`\n- List the files\n- Edited a.ts, b.md\n- WebFetch: https://example.com",
      "### Agent\n\nOn it.",
      "### Agent\n\nFixed.",
      "> The agent restarted.",
      "### From Zero\n\nThe user asked for a status update.",
      "### From Web UI\n\nDone with the rail.",
    ].join("\n\n")
  );
});

test("a prompt to carry on elsewhere: only the parts there are", () => {
  expect(prompt({ title: "Fix the build", folder: "/x" })).toBe(
    "Carry on with a task another agent started. What it is and where it got to are below; read the folder's current state before changing anything.\n\n# Fix the build\n\n- Folder: /x"
  );
  const full = prompt({
    title: "T",
    folder: "/x",
    ticket: "U-1",
    now: "Testing",
    answer: "Fixed.",
    follows: ["PR 4 (github/x#4)"],
    pending: ["Ask: Merge?", "Needs: a review"],
  });
  expect(full.split("\n\n").slice(1)).toEqual([
    "# T",
    "- Ticket: U-1\n- Folder: /x",
    "## Where it stands",
    "Testing",
    "## Pending",
    "- Ask: Merge?\n- Needs: a review",
    "## Followed",
    "- PR 4 (github/x#4)",
    "## The last answer",
    "Fixed.",
  ]);
  // The branch its folder is on now, when zerod said one.
  expect(
    prompt({
      title: "T",
      folder: "/x",
      ticket: "U-1",
      branch: "fix/cart",
    }).split("\n\n")[2]
  ).toBe("- Ticket: U-1\n- Folder: /x\n- Branch: fix/cart");
  expect(prompt({ title: "T", folder: "/x", branch: null })).not.toContain(
    "Branch"
  );
});
