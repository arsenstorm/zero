import { expect, test } from "bun:test";
import { deviceRows, machineName, machines, mirrored } from "./network";
import type { Device } from "./settings";
import type { BoardRow, Summary } from "./zero";

const device = (key: string, name: string): Device => ({ key, name, kind: "mac", level: "work", addedAt: 0, state: "online", you: false });
const row = (session: string, workspace: string, key?: string): BoardRow => ({ session, task: session, workspace, state: "idle", asks: [], device: key });
const task = (id: string, workspace: string, key: string, more = {}): Summary => ({ id, provider: "claude", cwd: "/", label: id, workspace, device: key, ...more });

test("another Mac's ids end with @ and its short id", () => {
  expect(mirrored("s-1@a1b2c3d4")).toBe(true);
  expect(mirrored("s-1")).toBe(false);
});

test("names as zerod says them, its fallback for one not listed", () => {
  expect(machineName("k1", [device("k1", "Mac mini")])).toBe("Mac mini");
  expect(machineName("k2", [device("k1", "Mac mini")])).toBe("The other Mac");
});

test("each Mac by name, its tasks under its own workspaces in its order, this Mac's own rows left out", () => {
  const rows = [row("here", "zero"), row("b@k1", "site", "k1"), row("a@k1", "zero", "k1")];
  const got = machines(rows, [], [device("k1", "Mac mini"), device("k2", "Air")], { k1: [{ id: "zero", name: "Zero" }, { id: "site", name: "Website" }] });
  expect(got.map((m) => m.name)).toEqual(["Mac mini"]);
  expect(got[0].places.map((p) => [p.name, p.leads.map((l) => l.session)])).toEqual([
    ["Zero", ["a@k1"]],
    ["Website", ["b@k1"]],
  ]);
});

test("an away Mac: its leads from the list, offline, since its last seen; its workers left under them", () => {
  const tasks = [task("x@k2", "zero", "k2", { status: "offline", since: 100 }), task("w@k2", "zero", "k2", { status: "offline", since: 100, parent: "x@k2" })];
  const [studio] = machines([], tasks, [device("k2", "Studio")]);
  expect(studio).toMatchObject({ name: "Studio", away: true, since: 100, limitedUntil: null });
  expect(studio.places[0].leads.map((l) => [l.session, l.state])).toEqual([["x@k2", "offline"]]);
  expect(studio.places[0].name).toBe(null);
});

test("a Mac over its day's budget says until when; before it names its workspaces, its tasks flat with no label", () => {
  const [mini] = machines([row("a@k1", "docs", "k1"), row("b@k1", "zero", "k1")], [task("a@k1", "docs", "k1", { limitedUntil: 500 })]);
  expect(mini).toMatchObject({ name: "The other Mac", away: false, limitedUntil: 500 });
  expect(mini.places.map((p) => [p.name, p.leads.length])).toEqual([[null, 2]]);
});

test("Devices' one list: This Mac, a member and its device as one row, the old way's Mac, a pairing, then browsers", () => {
  const devices: Device[] = [
    { ...device("k-mini", "Mac mini"), mac: "m1" },
    { ...device("k-old", "Old iMac"), mac: "m9" },
    { key: "b1", name: "Browser", kind: "browser", level: "work", addedAt: 0, state: "online", you: true },
  ];
  const network = {
    members: [
      { machine: "aaaaaaaa11", name: "Studio", me: true, linked: true, mac: "m0", kind: "mac" as const },
      { machine: "bbbbbbbb22", name: null, me: false, linked: false, mac: "m1", kind: "mac" as const },
    ],
    pairings: [{ pairing: "p1", check: "482913", machine: "cccccc33" }],
  };
  expect(deviceRows(devices, network).map((r) => [r.name, r.detail])).toEqual([
    ["Studio", "This Mac"],
    ["Mac mini", "Not connected"],
    ["Old iMac", "Not in this network yet"],
    ["Mac cccccc", "Waiting for you to check its code"],
    ["Browser", undefined],
  ]);
  // No network (zerod refuses `machines`): the list as before, a paired Mac with no word on the network.
  expect(deviceRows(devices, null).map((r) => r.name)).toEqual(["Mac mini", "Old iMac", "Browser"]);
});
