import { expect, test } from "bun:test";
import { diffInput, headed } from "./patch";

test("Codex's hunks get file headers", () => {
  const got = diffInput({
    path: "src/a.ts",
    kind: "update",
    diff: "@@ -1,2 +1,2 @@\n a\n-b\n+c",
  });
  expect(got).toEqual({
    patch: "--- src/a.ts\n+++ src/a.ts\n@@ -1,2 +1,2 @@\n a\n-b\n+c\n",
  });
});

test("git's a/ and b/ are prefixes, not a rename", () => {
  const diff = "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n";
  expect(diffInput({ path: "x", kind: "update", diff })).toEqual({
    patch: `diff --git a/x b/x\n${diff}`,
  });
  expect(headed(`diff --git a/x b/y\n${diff}`, "y")).toBe(
    `diff --git a/x b/y\n${diff}`
  );
});

test("Claude's taken-out and put-in lines become the two texts of a snippet", () => {
  const got = diffInput({
    path: "a.rs",
    kind: "update",
    diff: "-let a = 1;\n-let b = 2;\n+let a = 3;\n",
  });
  expect(got).toEqual({
    old: { name: "a.rs", contents: "let a = 1;\nlet b = 2;\n" },
    new: { name: "a.rs", contents: "let a = 3;\n" },
    snippet: true,
  });
});

test("an added file is all new, a deleted one all gone", () => {
  expect(
    diffInput({ path: "n.md", kind: "add", diff: "# Hi\n" })
  ).toMatchObject({
    old: { contents: "" },
    new: { contents: "# Hi\n" },
    snippet: false,
  });
  expect(
    diffInput({ path: "n.md", kind: "delete", diff: "# Hi\n" })
  ).toMatchObject({ old: { contents: "# Hi\n" }, new: { contents: "" } });
});

test("a change's row counts the lines it adds and removes", async () => {
  const { counts } = await import("./patch");
  expect(
    counts({
      path: "a.ts",
      kind: "update",
      diff: "--- a/a.ts\n+++ b/a.ts\n@@ -1,2 +1,3 @@\n a\n-b\n+c\n+d\n",
    })
  ).toEqual({ added: 2, removed: 1 });
  expect(
    counts({ path: "a.ts", kind: "add", diff: "one\ntwo\nthree\n" })
  ).toEqual({ added: 3, removed: 0 });
  expect(counts({ path: "a.ts", kind: "delete", diff: "" })).toEqual({
    added: 0,
    removed: 0,
  });
});
