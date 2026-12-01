import type { Device, Machines, Member, Pairing } from "./settings";
import type { BoardRow, Summary, Workspace } from "./zero";

// The other Macs' tasks, as zerod's federation mirrors them to a client that asks with `macs: true` (federation.rs):
// each id ends "@<that Mac's short id>", `device` is that Mac's key. An away Mac keeps its tasks as last seen (status
// "offline", `since` its last seen) but sends no board rows or asks; one over its day's budget says until when.
export type Mirrored = { device?: string | null; status?: string | null; since?: number | null; limitedUntil?: number | null };

/** Whether a task or ask is another Mac's: its id ends "@<that Mac>". */
export const mirrored = (id: string) => id.includes("@");

export type Place = { workspace: string; name: string; leads: BoardRow[] };
export type Machine = { key: string; name: string; away: boolean; since: number | null; limitedUntil: number | null; places: Place[] };

/** A Mac's name, as zerod says it (federation.rs `name`): the devices list's, else "The other Mac". */
export const machineName = (key: string, devices: Device[] = []) => devices.find((d) => d.key === key)?.name || "The other Mac";

/** A task's name with its Mac's before it, for another Mac's ("Mac mini › Build the release"). */
export const onMac = (name: string, key: string | null | undefined, devices: Device[] = []) => (key ? `${machineName(key, devices)} › ${name}` : name);

/**
 * Each other Mac with its tasks under its own workspaces (a workspace there isn't one here), by name. Its board rows
 * while it streams here; away, its leads as last listed, "offline". Workspaces in that Mac's order when it said them,
 * else by id with Zero's first; named by it, else by id.
 */
export function machines(rows: BoardRow[], tasks: (Summary & Mirrored)[], devices: Device[] = [], spaces: Record<string, Workspace[]> = {}): Machine[] {
  const keys = new Set([...rows, ...tasks].map((t) => t.device).filter((k): k is string => !!k));
  return [...keys]
    .map((key) => {
      const own = tasks.filter((t) => t.device === key);
      const streamed = rows.filter((r) => r.device === key);
      const leads: BoardRow[] = streamed.length
        ? streamed
        : own.filter((t) => !t.parent).map((t) => ({ session: t.id, task: t.label || t.title || "Untitled", workspace: t.workspace ?? "zero", provider: t.provider, state: "offline", asks: [], device: key }));
      const away = own.some((t) => t.status === "offline");
      const since = Math.max(0, ...own.map((t) => t.since ?? 0)) || null;
      const limitedUntil = own.find((t) => t.limitedUntil)?.limitedUntil ?? null;
      const listed = spaces[key] ?? [];
      const order = (id: string) => {
        const at = listed.findIndex((w) => w.id === id);
        return at >= 0 ? at : id === "zero" ? -1 : listed.length;
      };
      const ids = [...new Set(leads.map((l) => l.workspace ?? "zero"))].sort((a, b) => order(a) - order(b) || a.localeCompare(b));
      const places = ids.map((workspace) => ({
        workspace,
        name: listed.find((w) => w.id === workspace)?.name || (workspace === "zero" ? "Zero" : workspace),
        leads: leads.filter((l) => (l.workspace ?? "zero") === workspace),
      }));
      return { key, name: machineName(key, devices), away, since: away ? since : null, limitedUntil: away ? null : limitedUntil, places };
    })
    .sort((a, b) => a.name.localeCompare(b.name));
}

// Settings › Devices' one list, as the Mac's (DeviceRows.swift): This Mac, the other Macs (a member and its paired
// device are one row, by their tunnel Mac id), pairings waiting for the user, then the browsers and phones as listed.
export type DeviceRow = { id: string; name: string; kind: "browser" | "phone" | "mac"; detail?: string; device?: Device; member?: Member; pairing?: Pairing };

export function deviceRows(devices: Device[], network?: Machines | null): DeviceRow[] {
  const members = network?.members.filter((m) => m.kind === "mac") ?? [];
  const merged = new Set<string>();
  const macs: DeviceRow[] = members.map((member) => {
    const device = devices.find((d) => d.kind === "mac" && !!d.mac && d.mac === member.mac);
    if (device) merged.add(device.key);
    const name = member.name || device?.name || (member.me ? "This Mac" : `Mac ${member.machine.slice(0, 6)}`);
    return { id: `member:${member.machine}`, name, kind: "mac", detail: member.me ? "This Mac" : member.linked ? "Connected" : "Not connected", device, member };
  });
  if (network && !members.some((m) => m.me)) macs.push({ id: "me", name: "This Mac", kind: "mac", detail: "This Mac" });
  const old: DeviceRow[] = devices
    .filter((d) => d.kind === "mac" && !merged.has(d.key))
    .map((device) => ({ id: `device:${device.key}`, name: device.name || "A Mac", kind: "mac", detail: network ? "Not in this network yet" : undefined, device }));
  const byName = (a: DeviceRow, b: DeviceRow) => Number(b.detail === "This Mac") - Number(a.detail === "This Mac") || a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  const waiting: DeviceRow[] = (network?.pairings ?? []).map((pairing) => ({
    id: `waiting:${pairing.pairing}`,
    name: `Mac ${pairing.machine.slice(0, 6)}`,
    kind: "mac",
    detail: "Waiting for you to check its code",
    pairing,
  }));
  const rest = devices.filter((d) => d.kind !== "mac").sort((a, b) => Number(b.you) - Number(a.you));
  return [...[...macs, ...old].sort(byName), ...waiting, ...rest.map((device) => ({ id: `device:${device.key}`, name: device.name, kind: device.kind, device }))];
}
