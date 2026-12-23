import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
} from "@tanstack/react-router";
import { cameOn } from "./relabel";
import { codeIn, forgetCodes, learnCode, taskIn } from "./task-path";
import { fixedPath, slug, taskHref, taskTo } from "./task-url";
import type { BoardRow, Summary } from "./zero";

const task = (id: string, fields: Partial<Summary> = {}): Summary => ({
  id,
  provider: "claude",
  cwd: "/Users/me/repo",
  ...fields,
});
const row = (session: string, workspace?: string, device?: string) =>
  ({
    session,
    task: session,
    workspace,
    device,
    state: "idle",
    asks: [],
  }) as unknown as BoardRow;
const lists = {
  tasks: [
    task("01a2", { short: "mk7m2", label: "T-24006", title: "Canada fix" }),
    task("01w1", { short: "m9x3q", title: "A worker", parent: "01a2" }),
    task("01b3", { short: "mpq4z", cwd: "/Users/me/notes" }),
    task("01c4"),
    task("02f1@3021aa8f", {
      short: "b4h7n",
      title: "Café ✨ über alles",
      device: "key",
    }),
  ],
  rows: [
    row("01a2", "bs"),
    row("01b3"),
    row("01c4", "bs"),
    row("02f1@3021aa8f", "theirs", "key"),
  ],
  workspaces: [
    { id: "bs", name: "Better Stack" },
    { id: "zero", name: "Zero" },
  ],
  macSpaces: { key: [{ id: "theirs", name: "Better Stack" }] },
};

test("slugs are lowercase ASCII words joined by -, accents folded, cut at a word", () => {
  expect(slug("Better Stack")).toBe("better-stack");
  expect(slug("T-24006 eBPF agent")).toBe("t-24006-ebpf-agent");
  expect(slug("  Café — Ünïcode ✨ ")).toBe("cafe-unicode");
  expect(slug("日本語")).toBe("");
  const long = slug(
    "The one where the console reads every machine's tasks at once"
  );
  expect(long).toBe("the-one-where-the-console-reads-every");
  expect(long.length).toBeLessThanOrEqual(40);
  expect(slug("a".repeat(50))).toBe("a".repeat(40));
});

test("a task's address: its workspace as listed, its code, its name", () => {
  expect(taskHref("01a2", lists)).toBe("/better-stack/mk7m2/t-24006");
  // A worker: its lead's workspace.
  expect(taskHref("01w1", lists)).toBe("/better-stack/m9x3q/a-worker");
  // No label or title: its folder's name; no workspace given: Zero's.
  expect(taskHref("01b3", lists)).toBe("/zero/mpq4z/notes");
  // Another machine's: the workspace the sidebar shows it in, its words folded.
  expect(taskHref("02f1@3021aa8f", lists)).toBe(
    "/better-stack/b4h7n/cafe-uber-alles"
  );
  expect(taskTo("01a2", lists)).toEqual({
    to: "/$space/$code/$name",
    params: { space: "better-stack", code: "mk7m2", name: "t-24006" },
  });
});

test("a task with no code keeps the old address", () => {
  expect(taskHref("01c4", lists)).toBe("/t/01c4");
  expect(taskHref("gone", lists)).toBe("/t/gone");
  expect(taskTo("01c4", lists)).toEqual({
    to: "/t/$id",
    params: { id: "01c4" },
  });
});

test("the code alone finds the task, whatever the workspace and name say", () => {
  expect(codeIn("/better-stack/mk7m2/t-24006")).toBe("mk7m2");
  expect(taskIn("/better-stack/mk7m2/t-24006", lists.tasks)).toBe("01a2");
  expect(taskIn("/old-space/mk7m2/old-name", lists.tasks)).toBe("01a2");
  expect(taskIn("/x/b4h7n/y", lists.tasks)).toBe("02f1@3021aa8f");
  // Not listed: none until zerod resolves it, then that one.
  expect(taskIn("/x/zzzz9/y", lists.tasks)).toBeUndefined();
  learnCode("zzzz9", "0archived");
  expect(taskIn("/x/zzzz9/y", lists.tasks)).toBe("0archived");
  forgetCodes();
  expect(taskIn("/x/zzzz9/y", lists.tasks)).toBeUndefined();
});

test("old /t/ addresses still name their task", () => {
  expect(taskIn("/t/01c4", lists.tasks)).toBe("01c4");
  expect(taskIn("/t/02f1%403021aa8f", lists.tasks)).toBe("02f1@3021aa8f");
  expect(taskIn("/t/02f1@3021aa8f", lists.tasks)).toBe("02f1@3021aa8f");
});

test("pages are never tasks", () => {
  for (const path of [
    "/",
    "/inbox",
    "/settings/general",
    "/later/abc12",
    "/pads/abcd",
    "/loops/nightly",
    "/workspaces/new",
    "/a/MK7M2/b",
    "/a/b/c/d",
  ]) {
    expect(codeIn(path)).toBeUndefined();
    expect(taskIn(path, lists.tasks)).toBeUndefined();
  }
});

test("the address put back: old links and stale words replaced by the current ones", () => {
  expect(fixedPath("/t/01a2", lists)).toBe("/better-stack/mk7m2/t-24006");
  expect(fixedPath("/t/02f1%403021aa8f", lists)).toBe(
    "/better-stack/b4h7n/cafe-uber-alles"
  );
  expect(fixedPath("/old/mk7m2/renamed", lists)).toBe(
    "/better-stack/mk7m2/t-24006"
  );
  // Already right, no code yet, or not known: left as it is.
  expect(fixedPath("/better-stack/mk7m2/t-24006", lists)).toBeNull();
  expect(fixedPath("/t/01c4", lists)).toBeNull();
  expect(fixedPath("/x/zzzz9/y", lists)).toBeNull();
  expect(fixedPath("/settings/general", lists)).toBeNull();
});

test("a task moved to another machine opens by the same address", () => {
  // The page now on the other machine: the same code, the id as that machine names it.
  const moved = {
    ...lists,
    tasks: [task("01a2@35db6dda", { short: "mk7m2", label: "T-24006" })],
    rows: [row("01a2@35db6dda", "bs", "k35")],
    macSpaces: { k35: [{ id: "bs", name: "Better Stack" }] },
  };
  expect(taskIn("/better-stack/mk7m2/t-24006", moved.tasks)).toBe(
    "01a2@35db6dda"
  );
  expect(fixedPath("/better-stack/mk7m2/t-24006", moved)).toBeNull();
  // Failover relabels only the old form's ids: a code is the same on every machine.
  const kept = new Map([["zero.tabOn", "aaaa"]]);
  const store = {
    get length() {
      return kept.size;
    },
    key: (i: number) => [...kept.keys()][i] ?? null,
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => {
      kept.set(k, v);
    },
    removeItem: (k: string) => {
      kept.delete(k);
    },
  };
  expect(
    cameOn(store, store, "35db6dda", "/better-stack/mk7m2/t-24006").path
  ).toBe("/better-stack/mk7m2/t-24006");
});

const FULL_PATHS = /fullPaths:\s*(?<paths>[^\n]+(?:\n\s+\|[^\n]+)*)/u;
const QUOTED = /'(?<path>[^']+)'/gu;
const INDEX_SLASH = /(?<end>.)\/$/u;
const PARAM = /\$\w+/gu;
// Every page the console has (routeTree.gen.ts, as the router plugin writes it), in a router of the same paths: each
// opens itself, and an address of three segments whose first is a page's opens a task, never the page.
test("no page shadows a task's address, nor a workspace a page", () => {
  const generated = readFileSync(
    new URL("../routeTree.gen.ts", import.meta.url),
    "utf8"
  );
  const listed = generated.match(FULL_PATHS)?.groups?.paths ?? "";
  const paths = [...listed.matchAll(QUOTED)].map((m) => m.groups?.path ?? "");
  expect(paths).toContain("/$space/$code/$name");
  expect(paths).toContain("/settings/general");
  const root = createRootRoute();
  const routes = paths.map((path) =>
    createRoute({ getParentRoute: () => root, path })
  );
  const router = createRouter({
    routeTree: root.addChildren(routes),
    history: createMemoryHistory(),
  });
  // An index page ends in `/` (/settings/), in the list and in its id.
  const bare = (path = "") => path.replace(INDEX_SLASH, "$<end>");
  const opened = (path: string) =>
    bare(router.matchRoutes(path).at(-1)?.routeId);
  for (const path of paths) {
    const shown = path
      .replace("$space", "better-stack")
      .replace("$code", "mk7m2")
      .replace("$name", "t-24006")
      .replace(PARAM, "abc12");
    expect(opened(shown)).toBe(bare(path));
  }
  for (const page of new Set(paths.map((p) => p.split("/")[1]))) {
    if (page && !page.startsWith("$")) {
      expect(opened(`/${page}/mk7m2/t-24006`)).toBe("/$space/$code/$name");
    }
  }
});
