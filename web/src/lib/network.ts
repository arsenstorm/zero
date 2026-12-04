import { useMemo } from "react";
import type { Device, MacPairing } from "./settings";
import { type BoardRow, type Summary, useZero, type Workspace } from "./zero";

// The other Macs' tasks, as zerod's federation mirrors them to a client that asks with `macs: true` (federation.rs):
// each id ends "@<that Mac's short id>", `device` is that Mac's key, `deviceName` its name as this Mac knows it. An away Mac keeps its tasks as last seen (status
// "offline", `since` its last seen) but sends no board rows or asks; one over its day's budget says until when.
export interface Mirrored {
  device?: string | null;
  deviceName?: string | null;
  limitedUntil?: number | null;
  since?: number | null;
  status?: string | null;
}

/**
 * Whether another Mac's task is away with its Mac (federation.rs `offline`): "offline" with `since`, its last seen (null
 * before it was ever seen). A task offline on its own Mac, its agent not running there, has no `since`.
 */
export const away = (t: Mirrored | undefined) =>
  !!t?.device && t.status === "offline" && t.since !== undefined;

/** Whether a task or ask is another Mac's: its id ends "@<that Mac>". */
export const mirrored = (id: string) => id.includes("@");

// A workspace of that Mac's, named by it; `name` null for its tasks before it names them (or one it doesn't list).
export interface Place {
  leads: BoardRow[];
  name: string | null;
  space?: Workspace;
  workspace: string;
}
export interface Machine {
  away: boolean;
  key: string;
  limitedUntil: number | null;
  name: string;
  places: Place[];
  since: number | null;
}

// A Mac's key and name: a device listed, or one a mirrored record names.
type Named = Pick<Device, "key" | "name">;

/**
 * The Macs' names the page knows: the devices list (zerod's own page lists Macs), then the names the mirrored
 * records carry (`deviceName`: through the relay, where the devices list holds no Mac).
 */
export function macNames(
  devices: Named[] = [],
  records: Mirrored[] = []
): Named[] {
  const named = new Map(devices.map((d) => [d.key, d.name]));
  for (const r of records) {
    if (r.device && r.deviceName && !named.has(r.device)) {
      named.set(r.device, r.deviceName);
    }
  }
  return [...named].map(([key, name]) => ({ key, name }));
}

/** macNames from the page's devices, board rows, tasks and asks. */
export function useMacNames(): Named[] {
  const devices = useZero((s) => s.devices);
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const asks = useZero((s) => s.asks);
  return useMemo(
    () => macNames(devices, [...rows, ...tasks, ...asks] as Mirrored[]),
    [devices, rows, tasks, asks]
  );
}

/** A Mac's name, as zerod says it (federation.rs `name`): the devices list's or its records', else "The other Mac". */
export const machineName = (key: string, devices: Named[] = []) =>
  devices.find((d) => d.key === key)?.name || "The other machine";

/** A task's name with its Mac's after it, for another Mac's ("Build the release · Mac mini"). */
export const onMac = (
  name: string,
  key: string | null | undefined,
  devices: Named[] = []
) => (key ? `${name} · ${machineName(key, devices)}` : name);

/**
 * Each other Mac with its tasks under its own workspaces (a workspace there isn't one here), by name. Its board rows
 * while it streams here; away, its leads as last listed, "offline". Workspaces in that Mac's order, as it names them.
 */
export function machines(
  rows: BoardRow[],
  tasks: (Summary & Mirrored)[],
  devices: Named[] = [],
  spaces: Record<string, Workspace[]> = {}
): Machine[] {
  const keys = new Set(
    [...rows, ...tasks].map((t) => t.device).filter((k): k is string => !!k)
  );
  return [...keys]
    .map((key) => {
      const own = tasks.filter((t) => t.device === key);
      const streamed = rows.filter((r) => r.device === key);
      const leads: BoardRow[] = streamed.length
        ? streamed
        : own
            .filter((t) => !t.parent)
            .map((t) => ({
              session: t.id,
              task: t.label || t.title || "Untitled",
              workspace: t.workspace ?? "zero",
              provider: t.provider,
              state: "offline",
              asks: [],
              device: key,
            }));
      const gone = own.some(away);
      const since = Math.max(0, ...own.map((t) => t.since ?? 0)) || null;
      const limitedUntil =
        own.find((t) => t.limitedUntil)?.limitedUntil ?? null;
      // Its workspaces by the names that Mac gives (`workspaces {device}`); until it does, its tasks flat, no label.
      const listed = spaces[key];
      const ids = listed
        ? [...new Set(leads.map((l) => l.workspace ?? "zero"))]
        : [""];
      const order = (id: string) => {
        const at = listed?.findIndex((w) => w.id === id) ?? -1;
        return at < 0 ? Number.MAX_SAFE_INTEGER : at;
      };
      const places = ids
        .sort((a, b) => order(a) - order(b))
        .map((workspace) => {
          const space = listed?.find((w) => w.id === workspace);
          return {
            workspace,
            name: space?.name ?? null,
            space,
            leads: listed
              ? leads.filter((l) => (l.workspace ?? "zero") === workspace)
              : leads,
          };
        });
      return {
        key,
        name: machineName(key, devices),
        away: gone,
        since: gone ? since : null,
        limitedUntil: gone ? null : limitedUntil,
        places,
      };
    })
    .sort((a, b) => a.name.localeCompare(b.name));
}

// Settings › Devices' one list, as the Mac's (DeviceRows.swift): This Mac (on its own page, once another Mac is in the
// list), the linked Macs by name,
// pairings waiting for the user to check their code, then the browsers and phones, this browser first, the rest by
// when each was last seen; those not seen for 30 days apart (notSeenLately).
export interface DeviceRow {
  detail?: string;
  device?: Device;
  id: string;
  kind: Device["kind"];
  name: string;
  pairing?: MacPairing;
}

/** When a device was last here (seconds): now while connected, else zerod's `lastSeen`, else when it was added. */
export const seenAt = (d: Device, now: number) =>
  d.you || d.state === "online" ? now : (d.lastSeen ?? d.addedAt);
const STALE = 30 * 86_400;
/** The browsers, phones and extensions not seen for 30 days, the latest first: folded under one row. Never this
 *  browser, a connected one or a machine. */
export const notSeenLately = (devices: Device[], now = Date.now() / 1000) =>
  devices
    .filter((d) => d.kind !== "mac" && now - seenAt(d, now) > STALE)
    .sort((a, b) => seenAt(b, now) - seenAt(a, now));

export function deviceRows(
  devices: Device[],
  local: boolean,
  pairings: MacPairing[] = [],
  now = Date.now() / 1000,
  relayed = false
): DeviceRow[] {
  const macs: DeviceRow[] = devices
    .filter((d) => d.kind === "mac")
    .sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()))
    .map((device) => ({
      id: `device:${device.key}`,
      name: device.name || "A machine",
      kind: "mac",
      device,
    }));
  const waiting: DeviceRow[] = pairings.map((pairing) => ({
    id: `waiting:${pairing.id}`,
    name: pairing.name || "A machine",
    kind: "mac",
    detail: "Waiting for you to check its code",
    pairing,
  }));
  const me: DeviceRow[] =
    local && (macs.length || waiting.length)
      ? [
          {
            id: "me",
            name: "This machine",
            kind: "mac",
            // With parity the console lists it too: it reaches the machine, it doesn't run on it.
            detail: relayed ? "This page reaches it" : "This page runs on it",
          },
        ]
      : [];
  const old = new Set(notSeenLately(devices, now));
  const rest = devices
    .filter((d) => d.kind !== "mac" && !old.has(d))
    .sort(
      (a, b) => Number(b.you) - Number(a.you) || seenAt(b, now) - seenAt(a, now)
    );
  return [
    ...me,
    ...macs,
    ...waiting,
    ...rest.map((device) => ({
      id: `device:${device.key}`,
      name: device.name,
      kind: device.kind,
      device,
    })),
  ];
}
