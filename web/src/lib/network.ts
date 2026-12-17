import { useMemo } from "react";
import type { Machine as AccountMachine } from "./account";
import type { Device, MacPairing } from "./settings";
import { stamp } from "./words";
import {
  type BoardRow,
  type Summary,
  useZero,
  type Workspace,
  zero,
} from "./zero";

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

/** Where a moved task is listed now (zerod's `movedTo`): another Mac's, "<session>@…" with that Mac's key; back on
 * this one, its own id. */
export const movedId = (
  tasks: (Summary & Mirrored)[],
  to: { session: string; device?: string | null }
) =>
  tasks.find(
    (t) =>
      t.id === to.session ||
      (t.id.startsWith(`${to.session}@`) &&
        (!to.device || t.device === to.device))
  )?.id;

/** The moved task opened once the list has it: asked every half second for 15 s (a move lands with its list). */
export function openMoved(
  to: { session: string; device?: string | null },
  open: (id: string) => void,
  never?: () => void,
  tries = 30
) {
  const there = movedId(zero.state.tasks, to);
  if (there) {
    open(there);
  } else if (tries > 0) {
    setTimeout(() => openMoved(to, open, never, tries - 1), 500);
  } else {
    never?.();
  }
}

export interface Machine {
  away: boolean;
  key: string;
  // Its leads, each in this machine's workspace of the same name (homeOf).
  leads: BoardRow[];
  limitedUntil: number | null;
  name: string;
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
 * Where another machine's task is listed here: this machine's workspace of the same name as its own there (letter case
 * aside), else Zero's own. Its workspaces unnamed yet (or it is away and never named them): Zero's own.
 */
export function homeOf(
  workspace: string | null | undefined,
  theirs: Workspace[] | undefined,
  here: Workspace[]
): string {
  const name = theirs
    ?.find((w) => w.id === (workspace ?? "zero"))
    ?.name.toLowerCase();
  return (
    (name !== undefined &&
      here.find((w) => w.name.toLowerCase() === name)?.id) ||
    "zero"
  );
}

/**
 * Each other Mac with its leads, each in this machine's workspace of the same name (homeOf). Its board rows while it
 * streams here; away, its leads as last listed, "offline".
 */
export function machines(
  rows: BoardRow[],
  tasks: (Summary & Mirrored)[],
  devices: Named[] = [],
  spaces: Record<string, Workspace[]> = {},
  here: Workspace[] = []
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
              online: false,
              asks: [],
              device: key,
            }));
      const gone = own.some(away);
      const since = Math.max(0, ...own.map((t) => t.since ?? 0)) || null;
      const limitedUntil =
        own.find((t) => t.limitedUntil)?.limitedUntil ?? null;
      return {
        key,
        name: machineName(key, devices),
        away: gone,
        since: gone ? since : null,
        limitedUntil: gone ? null : limitedUntil,
        // Not drawn before its workspaces are read: drawn in Zero's meanwhile, a task jumped workspaces on load.
        leads: (spaces[key] ? leads : []).map((l) => ({
          ...l,
          workspace: homeOf(l.workspace, spaces[key], here),
        })),
      };
    })
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** What an away or paused machine's tasks say on hover: since when it is offline, or until when it is paused. */
export function awayLine(mac: Machine) {
  if (mac.away) {
    return mac.since ? `Offline since ${stamp(mac.since * 1000)}` : "Offline";
  }
  return mac.limitedUntil
    ? `Paused until ${stamp(mac.limitedUntil * 1000)}`
    : null;
}

/**
 * Every machine's leads in one list: this machine's board rows, then each other machine's in its workspace here. One
 * list wherever tasks are listed (the sidebar, All tasks, the keyboard's walk, the rail's dots).
 */
export function useLeads() {
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const workspaces = useZero((s) => s.workspaces);
  const spaces = useZero((s) => s.macSpaces);
  const devices = useMacNames();
  return useMemo(() => {
    const others = machines(rows, tasks, devices, spaces, workspaces);
    return {
      others,
      leads: [
        ...rows.filter((r) => !r.device),
        ...others.flatMap((m) => m.leads),
      ],
    };
  }, [rows, tasks, devices, spaces, workspaces]);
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

/** A machine New task can start a task on: another linked machine by its key (start's `device`), and why not now. */
export interface StartOn {
  key: string;
  name: string;
  off: string | null;
}

/**
 * New task's other machines: the linked Macs and Linux machines in the devices list (zerod's page on its machine),
 * then those only their tasks name (through the relay), by name. One offline is listed, off, with since when.
 */
export function startMachines(
  devices: Device[] = [],
  others: Machine[] = [],
  now = Date.now()
): StartOn[] {
  const listed = devices
    .filter((d) => d.kind === "mac")
    .map((d) => ({
      key: d.key,
      name: d.name || "A machine",
      off: offline(d, now),
    }));
  const named = others
    .filter((m) => !listed.some((d) => d.key === m.key))
    .map((m) => ({
      key: m.key,
      name: m.name,
      off: m.away ? awayLine(m) : null,
    }));
  return [...listed, ...named].sort((a, b) => a.name.localeCompare(b.name));
}

function offline(d: Device, now: number) {
  if (d.state === "online") {
    return null;
  }
  return d.lastSeen
    ? `Offline since ${stamp(d.lastSeen * 1000, now)}`
    : "Offline";
}

/**
 * Where Move to machine may take a task: this zerod's linked Macs; for another machine's task (`device`), this machine
 * (zerod's `to: "here"`) and every linked one but its own.
 */
export const moveTargets = (list: StartOn[], device?: string | null) =>
  device
    ? [
        { key: "here", name: "This machine", off: null },
        ...list.filter((m) => m.key !== device),
      ]
    : list;

/** The machine kept from the last New task, while it is listed and on; else none (this machine). */
export const keptMachine = (kept: string | null, list: StartOn[]) =>
  list.find((m) => m.key === kept && !m.off)?.key ?? null;

/** The Zero account's machines no Mac row here stands for, as rows of their own: a linked Mac is the account's machine
 *  when it has its tunnel id (`mac`), or, paired the old way, the tunnel's key as its own (`noise`). An older zerod
 *  sends no `mac` at all: then its name stands in for the id. */
export const notLinked = (
  account: AccountMachine[],
  devices: Device[]
): DeviceRow[] =>
  account
    .filter(
      (m) =>
        !devices.some(
          (d) =>
            d.kind === "mac" &&
            (d.key === m.noise ||
              (d.mac === undefined
                ? !!m.name && d.name === m.name
                : !!d.mac && d.mac === m.mac))
        )
    )
    .map((m) => ({
      id: `account:${m.signing}`,
      name: m.name ?? "A machine",
      kind: "mac",
      detail: "In your account · not linked to this Mac",
    }));
