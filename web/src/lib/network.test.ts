import { expect, test } from "bun:test";
import type { Machine as AccountMachine } from "./account";
import {
  away,
  awayLine,
  deviceRows,
  homeOf,
  keptMachine,
  type Machine,
  machineName,
  machines,
  macNames,
  mirrored,
  movedId,
  moveTargets,
  notLinked,
  notSeenLately,
  railSpaces,
  startMachines,
  toKeep,
  withKept,
} from "./network";
import type { Device } from "./settings";
import type { BoardRow, Summary } from "./zero";

const device = (key: string, name: string): Device => ({
  key,
  name,
  kind: "mac",
  level: "work",
  addedAt: 0,
  state: "online",
  you: false,
});
const row = (session: string, workspace: string, key?: string): BoardRow => ({
  session,
  task: session,
  workspace,
  state: "idle",
  asks: [],
  device: key,
});
const task = (
  id: string,
  workspace: string,
  key: string,
  more = {}
): Summary => ({
  id,
  provider: "claude",
  cwd: "/",
  label: id,
  workspace,
  device: key,
  ...more,
});

test("another Mac's ids end with @ and its short id", () => {
  expect(mirrored("s-1@a1b2c3d4")).toBe(true);
  expect(mirrored("s-1")).toBe(false);
});

test("names as zerod says them, its fallback for one not listed", () => {
  expect(machineName("k1", [device("k1", "Mac mini")])).toBe("Mac mini");
  expect(machineName("k2", [device("k1", "Mac mini")])).toBe(
    "The other machine"
  );
});

test("through the relay, a Mac named by its mirrored records; the devices list first; none, the fallback", () => {
  // No Mac in the devices list (the relay hides them): the name its rows, tasks and asks carry.
  const records = [
    { device: "k1", deviceName: "Mac mini" },
    { device: "k1", deviceName: "Mac mini" },
    { device: "k2" },
  ];
  const names = macNames([], records);
  expect(names).toEqual([{ key: "k1", name: "Mac mini" }]);
  expect(machineName("k1", names)).toBe("Mac mini");
  // An older zerod sends no deviceName: as before.
  expect(machineName("k2", names)).toBe("The other machine");
  // zerod's own page lists the Mac: its list wins.
  expect(machineName("k1", macNames([device("k1", "Studio")], records))).toBe(
    "Studio"
  );
});

test("each Mac by name, its tasks in this machine's workspace of the same name, else of the same id, else one of their own; this Mac's left out", () => {
  const rows = [
    row("here", "zero"),
    row("b@k1", "site", "k1"),
    row("a@k1", "zero", "k1"),
    row("c@k1", "lab", "k1"),
    row("d@k1", "w9", "k1"),
    row("e@k1", "w2", "k1"),
  ];
  const here = [
    { id: "zero", name: "Zero" },
    { id: "w2", name: "website" },
  ];
  const got = machines(
    rows,
    [],
    [device("k1", "Mac mini"), device("k2", "Air")],
    {
      k1: [
        { id: "zero", name: "Zero" },
        { id: "site", name: "Website" },
        { id: "lab", name: "Lab Work" },
      ],
    },
    here
  );
  expect(got.map((m) => m.name)).toEqual(["Mac mini"]);
  // Website there is website here (letter case aside); w2 is an id here; Lab Work and w9 have neither: each a
  // workspace of its own, never Zero's.
  expect(got[0].leads.map((l) => [l.session, l.workspace])).toEqual([
    ["b@k1", "w2"],
    ["a@k1", "zero"],
    ["c@k1", "@lab-work"],
    ["d@k1", "@w9"],
    ["e@k1", "w2"],
  ]);
  expect(homeOf(null, [{ id: "zero", name: "WEBSITE" }], here)).toBe("w2");
  // Their list unread: the id stands for the name.
  expect(homeOf("w2", undefined, here)).toBe("w2");
  expect(homeOf("better-stack", undefined, here)).toBe("@better-stack");
  expect(homeOf("x", [{ id: "x", name: "Better Stack" }], here)).toBe(
    "@better-stack"
  );
});

test("a refused read of their workspaces (an empty list) never puts their tasks in Zero", () => {
  // As the M1 had it: the same workspaces as the M4, its read refused while the link came up.
  const here = [
    { id: "zero", name: "Zero" },
    { id: "better-stack", name: "Better Stack" },
  ];
  const [m4] = machines(
    [row("t@k1", "better-stack", "k1"), row("z@k1", "zero", "k1")],
    [],
    [],
    { k1: [] },
    here
  );
  expect(m4.leads.map((l) => l.workspace)).toEqual(["better-stack", "zero"]);
});

test("the rail: this machine's workspaces, then those only other machines have, once each by name", () => {
  const here = [
    { id: "zero", name: "Zero" },
    { id: "w2", name: "Website" },
  ];
  const spaces = {
    k1: [
      { id: "zero", name: "Zero" },
      { id: "bs", name: "Better Stack", glyph: "rocket", color: "teal" },
      { id: "site", name: "website" },
    ],
    k2: [
      { id: "better-stack", name: "better stack" },
      { id: "kayle", name: "Kayle" },
    ],
  };
  const leads = [row("a@k3", "@lab", "k3")];
  expect(railSpaces(here, spaces, leads)).toEqual([
    ...here,
    {
      id: "@better-stack",
      name: "Better Stack",
      glyph: "rocket",
      color: "teal",
    },
    { id: "@kayle", name: "Kayle" },
    { id: "@lab", name: "lab" },
  ]);
  // A plain name first, a glyph later: the one with the glyph, its name too.
  expect(
    railSpaces(
      here,
      {
        k1: [{ id: "lab", name: "lab work" }],
        k2: [{ id: "x", name: "Lab Work", glyph: "flask" }],
      },
      []
    ).at(-1)
  ).toEqual({ id: "@lab-work", name: "Lab Work", glyph: "flask" });
  // This machine's list not read yet: nothing of theirs, or theirs would show first and then move.
  expect(railSpaces([], spaces, leads)).toEqual([]);
});

test("an away Mac: its leads from the list, offline, since its last seen; its workers left under them", () => {
  const tasks = [
    task("x@k2", "zero", "k2", { status: "offline", since: 100 }),
    task("w@k2", "zero", "k2", {
      status: "offline",
      since: 100,
      parent: "x@k2",
    }),
  ];
  const [studio] = machines([], tasks, [device("k2", "Studio")], { k2: [] });
  expect(studio).toMatchObject({
    name: "Studio",
    away: true,
    since: 100,
    limitedUntil: null,
  });
  expect(studio.leads.map((l) => [l.session, l.state, l.online])).toEqual([
    ["x@k2", "offline", false],
  ]);
  expect(awayLine(studio)).toStartWith("Offline since ");
});

test("away is the Mac's, never a task offline on its own Mac; a Mac linked but not yet seen is away", () => {
  expect(away({ device: "k2", status: "offline" })).toBe(false);
  expect(away({ device: "k2", status: "offline", since: null })).toBe(true);
  expect(away({ status: "offline", since: 100 })).toBe(false);
  const [mini] = machines(
    [row("a@k1", "zero", "k1")],
    [task("a@k1", "zero", "k1", { status: "offline" })]
  );
  expect(mini.away).toBe(false);
});

test("a Mac over its day's budget says until when; its tasks wait for its workspaces, then go by name or id", () => {
  const rows = [row("a@k1", "docs", "k1"), row("b@k1", "zero", "k1")];
  const tasks = [task("a@k1", "docs", "k1", { limitedUntil: 500 })];
  // Its workspaces not read yet (a page loading): none drawn, never drawn in Zero's for a moment first.
  expect(machines(rows, tasks)[0].leads).toEqual([]);
  const [mini] = machines(rows, tasks, [], { k1: [] });
  expect(mini).toMatchObject({
    name: "The other machine",
    away: false,
    limitedUntil: 500,
  });
  expect(mini.leads.map((l) => l.workspace)).toEqual(["@docs", "zero"]);
  expect(awayLine(mini)).toStartWith("Paused until ");
});

test("an away Mac never read: its tasks drawn by their workspaces' ids, not held back", () => {
  const tasks = [task("x@k2", "kayle", "k2", { status: "offline", since: 1 })];
  const [studio] = machines([], tasks, [], {}, [
    { id: "kayle", name: "Kayle" },
  ]);
  expect(studio.leads.map((l) => l.workspace)).toEqual(["kayle"]);
});

const kept = (key: string, ...sessions: string[]) => ({
  [key]: { name: key, leads: sessions.map((s) => row(s, "zero", key)) },
});

test("kept leads: drawn waiting until their machine answers, then its own rows take their place", () => {
  const store = { ...kept("k1", "a@k1", "b@k1"), ...kept("k2", "c@k2") };
  // Nothing has answered yet: every kept lead, waiting, in its kept order.
  const first = withKept([], store, null);
  expect(
    first.map((m) => [m.key, m.waiting, m.leads.map((l) => l.session)])
  ).toEqual([
    ["k1", true, ["a@k1", "b@k1"]],
    ["k2", true, ["c@k2"]],
  ]);
  // k1 answers with one row: its rows alone, b@k1 gone; k2 still waits.
  const [k1] = machines([row("a@k1", "zero", "k1")], [], [device("k1", "k1")], {
    k1: [],
  });
  const next = withKept([k1], store, null);
  expect(
    next.map((m) => [m.key, m.waiting, m.leads.map((l) => l.session)])
  ).toEqual([
    ["k1", false, ["a@k1"]],
    ["k2", true, ["c@k2"]],
  ]);
  // k1 streams rows but its workspaces aren't read yet: its kept leads still stand, waiting.
  const [early] = machines([row("a@k1", "zero", "k1")], []);
  expect(withKept([early], store, null)[0]).toMatchObject({ waiting: true });
  expect(withKept([early], store, null)[0].leads.map((l) => l.session)).toEqual(
    ["a@k1", "b@k1"]
  );
});

test("kept leads of a machine no longer linked go", () => {
  const store = { ...kept("k1", "a@k1"), ...kept("k2", "c@k2") };
  expect(withKept([], store, ["k1"]).map((m) => m.key)).toEqual(["k1"]);
  // What to keep for next time: the machines that answered, and those still waiting and linked.
  const [k1] = machines([row("z@k1", "zero", "k1")], [], [], { k1: [] });
  expect(toKeep(withKept([k1], store, ["k1"]))).toEqual({
    k1: { name: "The other machine", leads: [row("z@k1", "zero", "k1")] },
  });
});

test("Devices' one list: This Mac on its own page, the Macs by name, a pairing, then the browsers, this one first", () => {
  const devices: Device[] = [
    {
      key: "b1",
      name: "Browser",
      kind: "browser",
      level: "work",
      addedAt: 0,
      state: "online",
      you: false,
    },
    device("k-studio", "Studio"),
    {
      key: "b2",
      name: "Chrome",
      kind: "browser",
      level: "work",
      addedAt: 0,
      state: "online",
      you: true,
    },
    device("k-mini", "Mac mini"),
  ];
  const pairings = [{ id: "p1", name: "MacBook Air", check: "482913" }];
  expect(
    deviceRows(devices, true, pairings).map((r) => [r.name, r.detail])
  ).toEqual([
    ["This machine", "This page runs here"],
    ["Mac mini", undefined],
    ["Studio", undefined],
    ["MacBook Air", "Waiting for you to check its code"],
    ["Chrome", undefined],
    ["Browser", undefined],
  ]);
  // Through a relay zerod lists no Mac, and the page links none: no This Mac.
  expect(
    deviceRows(
      devices.filter((d) => d.kind !== "mac"),
      false
    ).map((r) => r.name)
  ).toEqual(["Chrome", "Browser"]);
  // With parity the console lists the Macs too, and says it reaches this one rather than runs on it.
  expect(deviceRows(devices, true, [], undefined, true)[0]).toEqual({
    id: "me",
    name: "This machine",
    kind: "mac",
    detail: "This page connects through it",
  });
  // On its own page with no other Mac, no This Mac row: the browsers only.
  expect(
    deviceRows(
      devices.filter((d) => d.kind !== "mac"),
      true
    ).map((r) => r.name)
  ).toEqual(["Chrome", "Browser"]);
});

test("Devices: this browser, then by last seen; not seen for 30 days folds apart, never this browser, a connected one or a machine", () => {
  const now = 100 * 86_400;
  const day = (n: number) => now - n * 86_400;
  const d = (key: string, more: Partial<Device>): Device => ({
    key,
    name: key,
    kind: "browser",
    level: "work",
    addedAt: day(90),
    state: "offline",
    you: false,
    ...more,
  });
  const devices = [
    d("old-join", {}),
    d("week", { lastSeen: day(7) }),
    d("me", { you: true, lastSeen: day(60) }),
    d("old-phone", { kind: "phone", lastSeen: day(31) }),
    d("yesterday", { kind: "extension", lastSeen: day(1) }),
    d("on", { state: "online", lastSeen: day(40) }),
    d("new", { addedAt: day(2) }),
    d("old-mac", { kind: "mac", lastSeen: day(80) }),
  ];
  expect(deviceRows(devices, false, [], now).map((r) => r.name)).toEqual([
    "old-mac",
    "me",
    "on",
    "yesterday",
    "new",
    "week",
  ]);
  expect(notSeenLately(devices, now).map((x) => x.key)).toEqual([
    "old-phone",
    "old-join",
  ]);
});

test("New task lists the other machines by name, an offline one off with since when", () => {
  const studio = {
    ...device("e5", "Studio"),
    state: "offline" as const,
    lastSeen: 1000,
  };
  const browser = { ...device("b1", "Chrome"), kind: "browser" as const };
  const relayed: Machine = {
    key: "c9",
    name: "Build box",
    away: true,
    since: null,
    limitedUntil: null,
    waiting: false,
    leads: [],
  };
  const list = startMachines(
    [device("a1", "Mac mini"), studio, browser],
    [relayed, { ...relayed, key: "a1", name: "Mac mini", away: false }],
    1_000_000
  );
  expect(list.map((m) => [m.key, m.name])).toEqual([
    ["c9", "Build box"],
    ["a1", "Mac mini"],
    ["e5", "Studio"],
  ]);
  expect(list[0].off).toBe("Offline");
  expect(list[1].off).toBeNull();
  expect(list[2].off).toStartWith("Offline since ");
});

test("New task's machine is kept while it is listed and on", () => {
  const list = [
    { key: "a1", name: "Mac mini", off: null },
    { key: "e5", name: "Studio", off: "Offline" },
  ];
  expect(keptMachine("a1", list)).toBe("a1");
  expect(keptMachine("e5", list)).toBeNull();
  expect(keptMachine("gone", list)).toBeNull();
  expect(keptMachine(null, list)).toBeNull();
});

test("an account's machine is a linked Mac's row by its tunnel id or key, never by its name", () => {
  const mac = (key: string, name: string, id?: string): Device => ({
    addedAt: 0,
    key,
    kind: "mac",
    level: "full",
    mac: id,
    name,
    state: "online",
    you: false,
  });
  const machine = (
    id: string,
    noise: string,
    name: string
  ): AccountMachine => ({
    mac: id,
    name,
    noise,
    relay: "",
    signing: `s-${id}`,
  });
  const devices = [mac("k1", "Studio", "m1"), mac("noise-2", "Mini")];
  const account = [
    machine("m1", "other", "Renamed"),
    machine("m2", "noise-2", "Mini"),
    machine("m3", "noise-3", "Studio"),
  ];
  expect(notLinked(account, devices).map((r) => r.id)).toEqual([
    "account:s-m3",
  ]);
});

test("from an older zerod, which sends no mac, an account's machine is a linked Mac's row by its name", () => {
  const older = (key: string, name: string): Device => ({
    addedAt: 0,
    key,
    kind: "mac",
    level: "full",
    name,
    state: "online",
    you: false,
  });
  const machine = (id: string, name?: string): AccountMachine => ({
    mac: id,
    name,
    noise: `noise-${id}`,
    relay: "",
    signing: `s-${id}`,
  });
  const devices = [older("k1", "Studio"), older("noise-m2", "Mini")];
  const account = [
    machine("m1", "Studio"),
    machine("m2"),
    machine("m3", "Air"),
  ];
  expect(notLinked(account, devices).map((r) => r.id)).toEqual([
    "account:s-m3",
  ]);
});

test("a moved task's id now: another Mac's by its key, or back here by its own", () => {
  const tasks = [
    { id: "n1@ab", device: "keyA", cwd: "/x", provider: "claude" as const },
    { id: "n1@cd", device: "keyC", cwd: "/x", provider: "claude" as const },
    { id: "home", cwd: "/x", provider: "claude" as const },
  ];
  expect(movedId(tasks, { session: "n1", device: "keyC" })).toBe("n1@cd");
  expect(movedId(tasks, { session: "home", device: "here" })).toBe("home");
  expect(movedId(tasks, { session: "n2", device: "keyA" })).toBeUndefined();
});

test("another machine's task moves here or to a third machine, never to its own", () => {
  const list = [
    { key: "a1", name: "Mac mini", off: null },
    { key: "e5", name: "Studio", off: "Offline" },
  ];
  expect(moveTargets(list)).toEqual(list);
  expect(moveTargets(list, "a1").map((m) => m.key)).toEqual(["here", "e5"]);
  expect(moveTargets(list, "a1")[0].name).toBe("This machine");
});
