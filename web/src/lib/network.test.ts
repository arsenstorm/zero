import { expect, test } from "bun:test";
import {
  away,
  deviceRows,
  machineName,
  machines,
  macNames,
  mirrored,
  notSeenLately,
} from "./network";
import { type Device, macLevel } from "./settings";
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

test("each Mac by name, its tasks under its own workspaces in its order, this Mac's own rows left out", () => {
  const rows = [
    row("here", "zero"),
    row("b@k1", "site", "k1"),
    row("a@k1", "zero", "k1"),
  ];
  const got = machines(
    rows,
    [],
    [device("k1", "Mac mini"), device("k2", "Air")],
    {
      k1: [
        { id: "zero", name: "Zero" },
        { id: "site", name: "Website" },
      ],
    }
  );
  expect(got.map((m) => m.name)).toEqual(["Mac mini"]);
  expect(
    got[0].places.map((p) => [p.name, p.leads.map((l) => l.session)])
  ).toEqual([
    ["Zero", ["a@k1"]],
    ["Website", ["b@k1"]],
  ]);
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
  const [studio] = machines([], tasks, [device("k2", "Studio")]);
  expect(studio).toMatchObject({
    name: "Studio",
    away: true,
    since: 100,
    limitedUntil: null,
  });
  expect(studio.places[0].leads.map((l) => [l.session, l.state])).toEqual([
    ["x@k2", "offline"],
  ]);
  expect(studio.places[0].name).toBe(null);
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

test("a Mac over its day's budget says until when; before it names its workspaces, its tasks flat with no label", () => {
  const [mini] = machines(
    [row("a@k1", "docs", "k1"), row("b@k1", "zero", "k1")],
    [task("a@k1", "docs", "k1", { limitedUntil: 500 })]
  );
  expect(mini).toMatchObject({
    name: "The other machine",
    away: false,
    limitedUntil: 500,
  });
  expect(mini.places.map((p) => [p.name, p.leads.length])).toEqual([[null, 2]]);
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
    ["This machine", "This page runs on it"],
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
    detail: "This page reaches it",
  });
  // On its own page with no other Mac, no This Mac row: the browsers only.
  expect(
    deviceRows(
      devices.filter((d) => d.kind !== "mac"),
      true
    ).map((r) => r.name)
  ).toEqual(["Chrome", "Browser"]);
});

test("a page grants another Mac Watch or Work, never more", () => {
  expect(["watch", "work", "owner", "", "WATCH"].map(macLevel)).toEqual([
    "watch",
    "work",
    "work",
    "work",
    "work",
  ]);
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
