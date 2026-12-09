import { expect, test } from "bun:test";
import {
  atDigit,
  chromeVars,
  digitTasks,
  dockNeeds,
  whereTo,
} from "./mac-only";
import type { BoardRow } from "./zero";

const menu = (item: string) => whereTo({ type: "menu", item });

test("the Mac's menu items: New Task, Settings, Back and Forward in history, Go To", () => {
  expect(menu("new")).toEqual({ to: "/new" });
  expect(menu("settings")).toEqual({ to: "/settings" });
  expect(menu("back")).toBe("back");
  expect(menu("forward")).toBe("forward");
  expect(menu("find")).toBe("find");
  expect(menu("print")).toBeNull();
});

test("the window's chrome, as the app measured it, places the band; a broken one changes nothing", () => {
  const lights = { x: 13, y: 13, width: 52, height: 12 };
  expect(chromeVars({ type: "chrome", band: 38, lights })).toEqual({
    "--band": "38px",
    "--lights-end": "65px",
    "--lights-mid": "19px",
  });
  expect(
    chromeVars({ type: "chrome", band: 52, lights: { ...lights, x: 20.5 } })
  ).toEqual({
    "--band": "52px",
    "--lights-end": "72.5px",
    "--lights-mid": "19px",
  });
  expect(chromeVars({ type: "chrome", band: 38 })).toBeNull();
  expect(chromeVars({ type: "chrome", band: "38px", lights })).toBeNull();
  expect(chromeVars({ type: "chrome", band: -1, lights })).toBeNull();
});

test("a zero:// link opens a path of this page, never another site", () => {
  expect(whereTo({ type: "go", to: "/pads/p1#plan" })).toEqual({
    href: "/pads/p1#plan",
  });
  expect(whereTo({ type: "go", to: "/settings?row=theme" })).toEqual({
    href: "/settings?row=theme",
  });
  expect(whereTo({ type: "go", to: "//evil.example/x" })).toBeNull();
  expect(whereTo({ type: "go", to: "https://x.example" })).toBeNull();
  expect(whereTo({ type: "go", to: 7 })).toBeNull();
});

const lead = (
  session: string,
  state: BoardRow["state"],
  more: Partial<BoardRow> = {}
): BoardRow => ({ session, task: `Task ${session}`, state, asks: [], ...more });

test("the Dock lists the tasks waiting on the user in the sidebar's order, each opening what its row opens", () => {
  const rows = [
    lead("s1", "needsYou", { asks: [{ id: "a1", title: "Go?" }] }),
    lead("s2", "working"),
    lead("s3", "needsYou", { asks: [{ id: "a3", title: "Merge?" }] }),
    // Elsewhere: after the workspace shown.
    lead("s4", "needsYou", {
      asks: [{ id: "a4", title: "?" }],
      workspace: "w2",
    }),
    // A worker's card: its lead listed, opening the worker's page; the Inbox on it when the worker isn't known here.
    lead("s5", "needsYou", {
      own: "working",
      asks: [{ id: "a5", title: "Sign in?" }],
      team: [
        { session: "w5", state: "needsYou", asks: [{ id: "a5", title: "?" }] },
      ],
    }),
    lead("s6", "needsYou", {
      own: "working",
      asks: [{ id: "a6", title: "Run?" }],
      team: [
        { session: "w6", state: "needsYou", asks: [{ id: "a6", title: "?" }] },
      ],
    }),
  ];
  const board = {
    rows,
    tasks: [{ id: "w5" }] as never[],
    workspace: "zero",
    workspaces: [{ id: "zero", name: "Zero", tasks: ["s6", "s3", "s5", "s1"] }],
  };
  expect(dockNeeds(board, "manual")).toEqual([
    { id: "ask-a6", title: "Task s6" },
    { id: "s3", title: "Task s3" },
    { id: "w5", title: "Task s5" },
    { id: "s1", title: "Task s1" },
    { id: "s4", title: "Task s4" },
  ]);
  expect(dockNeeds(board, "name").map((t) => t.id)).toEqual([
    "s1",
    "s3",
    "w5",
    "ask-a6",
    "s4",
  ]);
  expect(dockNeeds({ ...board, rows: [lead("s2", "idle")] }, "state")).toEqual(
    []
  );
});

test("⌘1 to ⌘9 open the sidebar's rows as listed now, each as its row opens; the counts are its length", () => {
  const rows = [
    lead("s1", "working"),
    lead("s2", "idle"),
    // A worker's card: its row opens the worker's page.
    lead("s3", "needsYou", {
      own: "working",
      asks: [{ id: "a3", title: "Go?" }],
      team: [
        { session: "w3", state: "needsYou", asks: [{ id: "a3", title: "?" }] },
      ],
    }),
    // Another workspace's: not in the list.
    lead("s4", "working", { workspace: "w2" }),
  ];
  const board = {
    rows,
    tasks: [
      { id: "w2", parent: "s2" },
      { id: "w3", parent: "s3" },
    ] as never[],
    workspace: "zero",
    workspaces: [{ id: "zero", name: "Zero", tasks: ["s1", "s2", "s3"] }],
  };
  const view = {
    sort: "manual" as const,
    opened: new Set<string>(),
    machine: null,
  };
  const ids = (path: string) =>
    digitTasks(board, view, path).map((t) =>
      t.to === "/inbox" ? t.to : t.params.id
    );
  // s2's worker folded away, but shown while it's the page open.
  expect(ids("/")).toEqual(["s1", "s2", "w3"]);
  expect(ids("/t/w2")).toEqual(["s1", "s2", "w2", "w3"]);
  expect(
    digitTasks(board, { ...view, opened: new Set(["s2", "s3"]) }, "/")
  ).toHaveLength(5);
});

test("a digit's place: 0 the first, -1 the last, nothing past the end or for what isn't a place", () => {
  const list = ["a", "b", "c"];
  expect(atDigit(list, 0)).toBe("a");
  expect(atDigit(list, 2)).toBe("c");
  expect(atDigit(list, -1)).toBe("c");
  expect(atDigit(list, 3)).toBeUndefined();
  expect(atDigit(list, 7)).toBeUndefined();
  expect(atDigit([], -1)).toBeUndefined();
  expect(atDigit(list, -2)).toBeUndefined();
  expect(atDigit(list, 1.5)).toBeUndefined();
  expect(atDigit(list, "1")).toBeUndefined();
  expect(atDigit(list, undefined)).toBeUndefined();
});
