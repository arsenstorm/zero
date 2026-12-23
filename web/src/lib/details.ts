const TRAILING_POINT_ZERO = /\.0$/u;

// What a task follows, left running and uses (the details pane, the Tasks menu, Storage), and how long and how much.
// The pane's own grouping of its links is lib/follows.ts, loaded with the pane.

// One follow as zerod lists it (following.rs Followed): name and state are "" for a thread or a channel.
export interface Followed {
  about?: string[];
  at: number;
  closed?: boolean;
  error?: string | null;
  lastPoll: number;
  mine?: boolean;
  name?: string;
  session: string;
  state?: string;
  summary: string;
  topic: string;
}

// What a task left running (left.rs): `since` in ms, `memory` in bytes; a process's name may be "".
export interface LeftThing {
  cpu: number;
  id: string;
  kind: "process" | "simulator" | "container";
  memory: number;
  name: string;
  since: number;
}
export interface Left {
  archived: boolean;
  settled: boolean;
  task: string;
  things: LeftThing[];
}
// What a task's processes use now (uses.rs): bytes, percent of one core.
export interface Part {
  cpu: number;
  memory: number;
}
export interface Uses {
  cli: Part;
  commands: Part;
  mcp: Part;
}

// How long a thing left running has run, as the Mac's LeftRunningLook.age: "40 min", "3 h", "2 d" (an issue's time in
// its state is issues.ts `age`, shorter: "40m").
export function ranFor(since: number, now: number) {
  const minutes = Math.floor(Math.max(0, now - since) / 60_000);
  if (minutes < 60) {
    return `${Math.max(1, minutes)} min`;
  }
  if (minutes < 48 * 60) {
    return `${Math.floor(minutes / 60)} h`;
  }
  return `${Math.floor(minutes / (24 * 60))} d`;
}

// Bytes as memory is counted (1024s), as the Mac's ByteCountFormatter `.memory`: "512 KB", "340 MB", "2.1 GB".
export function bytes(count: number) {
  const units = ["bytes", "KB", "MB", "GB", "TB"];
  let n = count;
  let unit = 0;
  while (n >= 1024 && unit < units.length - 1) {
    n /= 1024;
    unit += 1;
  }
  return unit < 3
    ? `${Math.round(n)} ${units[unit]}`
    : `${n.toFixed(1).replace(TRAILING_POINT_ZERO, "")} ${units[unit]}`;
}

/** zerod's `memory` while memory is short (null while fine): what holds it, by app, heaviest first. */
export interface MemoryShortage {
  compressed: number;
  critical: boolean;
  groups: { name: string; memory: number; processes: number; tasks: boolean }[];
  // What Zero stopped for the machine's memory budget in the last 10 minutes (budget.rs).
  stopped?: { at: number; text: string } | null;
  swapTotal: number;
  swapUsed: number;
}

/** The notice's lines, as the Mac's MemoryNotice: the four heaviest, and Zero's tasks among them even when lighter. */
export function memoryLines(short: MemoryShortage) {
  const top = short.groups.slice(0, 4);
  const tasks = short.groups.find((g) => g.tasks);
  return tasks && !top.includes(tasks) ? [...top, tasks] : top;
}

export const memoryTip = (short: MemoryShortage) =>
  `${bytes(short.compressed)} compressed${short.swapTotal > 0 ? ` · swap ${bytes(short.swapUsed)} of ${bytes(short.swapTotal)}` : ""}`;

export const usesTotal = (u: Uses): Part => ({
  memory: u.cli.memory + u.mcp.memory + u.commands.memory,
  cpu: u.cli.cpu + u.mcp.cpu + u.commands.cpu,
});
