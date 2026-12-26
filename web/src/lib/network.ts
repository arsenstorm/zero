import { useEffect, useMemo } from "react";
import type { Machine as AccountMachine } from "./account";
import type { Device, MacPairing } from "./settings";
import { keepMachines, keptMachines } from "./shown";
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
  // Its leads, each in its workspace here (homeOf).
  leads: BoardRow[];
  limitedUntil: number | null;
  name: string;
  since: number | null;
  // Not answered yet: its leads, if any, are those kept from the last page (withKept), drawn as placeholders.
  waiting: boolean;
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
 * A workspace only other machines have, as this page lists it: "@" and its name as zerod makes an id of one ("Better
 * Stack", "better-stack": "@better-stack"), so the machines' workspaces of one name are one. Never an id zerod makes,
 * which has no "@".
 */
export const apart = (name: string) =>
  `@${
    name
      .toLowerCase()
      .replace(/[^\p{L}\p{N}]/gu, "-")
      .replace(/^-+|-+$/gu, "") || "workspace"
  }`;

/**
 * Where another machine's task is listed here: this machine's workspace of the same name as its own there (letter case
 * aside), else of the same id (linked machines share theirs), else one of its own (apart). Zero's only for Zero's own:
 * its workspaces unread (a refused read, an empty list), its workspace's id stands for its name.
 */
export function homeOf(
  workspace: string | null | undefined,
  theirs: Workspace[] | undefined,
  here: Workspace[]
): string {
  const id = workspace ?? "zero";
  const name = (theirs?.find((w) => w.id === id)?.name ?? id).toLowerCase();
  return (
    here.find((w) => w.name.toLowerCase() === name)?.id ??
    here.find((w) => w.id === id)?.id ??
    (id === "zero" ? "zero" : apart(name))
  );
}

/**
 * The rail's workspaces: this machine's, then those only other machines have (homeOf), once each by name, with their
 * glyph and colour as the first machine to give it a glyph has them. Nothing of theirs before this machine's own list is read,
 * or theirs would come first and then move.
 */
export function railSpaces(
  here: Workspace[],
  spaces: Record<string, Workspace[]>,
  leads: BoardRow[]
): Workspace[] {
  if (!here.length) {
    return here;
  }
  const theirs = new Map<string, Workspace>();
  for (const list of Object.values(spaces)) {
    for (const w of list) {
      const id = homeOf(w.id, list, here);
      const had = theirs.get(id);
      // The first to list it, or the first to give it a look (a glyph): its name and look.
      if (id.startsWith("@") && !(had && (had.glyph || !w.glyph))) {
        const { tasks: _order, ...look } = w;
        theirs.set(id, { ...look, id });
      }
    }
  }
  // A task of an away machine never read: its workspace by its id.
  for (const l of leads) {
    const id = l.workspace ?? "zero";
    if (id.startsWith("@") && !theirs.has(id)) {
      theirs.set(id, { id, name: id.slice(1) });
    }
  }
  return theirs.size
    ? [
        ...here,
        ...[...theirs.values()].sort((a, b) => a.name.localeCompare(b.name)),
      ]
    : here;
}

/**
 * Each other Mac with its leads, each in its workspace here (homeOf). Its board rows while it streams here; away, its
 * leads as last listed, "offline".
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
      // Not drawn before its workspaces are read, or a task could jump workspaces on load (an away one answers no
      // read: drawn by its workspaces' ids).
      const read = !!spaces[key] || gone;
      return {
        key,
        name: machineName(key, devices),
        away: gone,
        since: gone ? since : null,
        limitedUntil: gone ? null : limitedUntil,
        waiting: !read,
        leads: (read ? leads : []).map((l) => ({
          ...l,
          workspace: homeOf(l.workspace, spaces[key], here),
        })),
      };
    })
    .sort((a, b) => a.name.localeCompare(b.name));
}

// The other machines' leads as last drawn, by machine, kept in this browser (lib/shown.ts keptMachines): a reload draws
// them at once, waiting, in their places, until each machine answers (withKept).
export type Kept = Record<string, { name: string; leads: BoardRow[] }>;

/**
 * The other machines to draw: each that answered as it answered (fewer rows than kept: those go); one kept that hasn't
 * answered yet with its kept leads, waiting; none kept for a machine no longer linked (`linked`, the linked machines'
 * keys once known).
 */
export function withKept(
  live: Machine[],
  kept: Kept,
  linked: string[] | null
): Machine[] {
  const on = (key: string) => !linked || linked.includes(key);
  const drawn = live.map((m) =>
    m.waiting && kept[m.key] && on(m.key)
      ? { ...m, name: kept[m.key].name, leads: kept[m.key].leads }
      : m
  );
  const rest = Object.entries(kept)
    .filter(([key]) => on(key) && !live.some((m) => m.key === key))
    .map(([key, k]) => ({
      key,
      name: k.name,
      away: false,
      since: null,
      limitedUntil: null,
      waiting: true,
      leads: k.leads,
    }));
  return [...drawn, ...rest].sort((a, b) => a.name.localeCompare(b.name));
}

/** What to keep for the next page: every machine drawn with leads, answered or still waiting. */
export const toKeep = (drawn: Machine[]): Kept =>
  Object.fromEntries(
    drawn
      .filter((m) => m.leads.length)
      .map((m) => [m.key, { name: m.name, leads: m.leads }])
  );

/** What an away or paused machine's tasks say on hover: since when it is offline, or until when it is paused. */
export function awayLine(mac: Machine) {
  if (mac.away) {
    return mac.since ? `Offline since ${stamp(mac.since * 1000)}` : "Offline";
  }
  return mac.limitedUntil
    ? `Paused until ${stamp(mac.limitedUntil * 1000)}`
    : null;
}

// The kept leads as this page read them once, then as it keeps them: read once, written when they change.
let keptNow: Kept | null = null;
let keptText = "";
function keep(drawn: Machine[]) {
  keptNow = toKeep(drawn);
  const text = JSON.stringify(keptNow);
  if (text !== keptText) {
    keptText = text;
    keepMachines(keptNow);
  }
}

/**
 * Every machine's leads in one list: this machine's board rows, then each other machine's in its workspace here. One
 * list wherever tasks are listed (the sidebar, the keyboard's walk, the rail's dots). `others`: every other
 * machine, one that hasn't answered yet with its leads kept from the last page (withKept); `kept`, those leads, which
 * only the sidebar draws (as placeholders, in their places).
 */
export function useLeads() {
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const workspaces = useZero((s) => s.workspaces);
  const spaces = useZero((s) => s.macSpaces);
  const listed = useZero((s) => s.devices);
  const devices = useMacNames();
  const drawn = useMemo(() => {
    keptNow ??= keptMachines<Kept>();
    const live = machines(rows, tasks, devices, spaces, workspaces);
    const linked = listed
      ? listed.filter((d) => d.kind === "mac").map((d) => d.key)
      : null;
    const others = withKept(live, keptNow, linked);
    return {
      others,
      leads: [
        ...rows.filter((r) => !r.device),
        ...live.flatMap((m) => m.leads),
      ],
      kept: others.filter((m) => m.waiting).flatMap((m) => m.leads),
    };
  }, [rows, tasks, devices, spaces, workspaces, listed]);
  useEffect(() => keep(drawn.others), [drawn]);
  return drawn;
}

// railSpaces as the page has it now, the same list until one of what it's made of changes.
let railFrom: unknown[] = [];
let railNow: Workspace[] = [];
/** The rail's workspaces (railSpaces) from the page's state: for ⌃1 to ⌃9 and the Dock, outside a component too. */
export function spacesOf(s: {
  workspaces: Workspace[];
  macSpaces?: Record<string, Workspace[]>;
  rows: BoardRow[];
  tasks: (Summary & Mirrored)[];
}): Workspace[] {
  const from = [s.workspaces, s.macSpaces, s.rows, s.tasks];
  if (from.some((x, n) => x !== railFrom[n])) {
    railFrom = from;
    const leads = machines(
      s.rows,
      s.tasks,
      [],
      s.macSpaces,
      s.workspaces
    ).flatMap((m) => m.leads);
    railNow = railSpaces(s.workspaces, s.macSpaces ?? {}, leads);
  }
  return railNow;
}
/** The rail's workspaces: this machine's, then those only other machines have. */
export const useSpaces = () => useZero(spacesOf);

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
            detail: relayed
              ? "This page connects through it"
              : "This page runs here",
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
