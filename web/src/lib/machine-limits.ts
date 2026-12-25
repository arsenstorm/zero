import { bytes } from "./details";
import type { Device } from "./settings";

/** zerod's `machineLimits` (budget.rs), one per machine that has any and always this one's own (`me`). */
export interface Limits {
  device: string;
  heavyWorkOn: string | null;
  me?: boolean;
  memoryBudget: number | null;
  /** Minutes a dev server goes unused before it sleeps: null, 15; 0, never. */
  serverIdleMinutes?: number | null;
}
export interface LimitRow {
  key: string;
  limits: Limits;
  me: boolean;
  name: string;
}

/** Settings' rows: this machine, then the linked ones by name. None from a zerod that doesn't say which it is. */
export function limitRows(all: Limits[], devices: Device[]): LimitRow[] {
  const own = all.find((l) => l.me);
  if (!own) {
    return [];
  }
  const linked = devices
    .filter((d) => d.kind === "mac")
    .map((d) => ({
      key: d.key,
      me: false,
      name: d.name || "A machine",
      limits: all.find((l) => l.device === d.key) ?? {
        device: d.key,
        memoryBudget: null,
        heavyWorkOn: null,
      },
    }))
    .sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
  return [
    { key: own.device, me: true, name: "This machine", limits: own },
    ...linked,
  ];
}

const GB = 1024 ** 3;
const USUAL = [2, 4, 6, 8, 12, 16, 24, 32, 48, 64].map((n) => n * GB);

/** The budgets offered, 0 for none: the usual ones, and the one it has. */
export const budgetChoices = (budget: number | null): [string, number][] => [
  ["No memory limit", 0],
  ...[...new Set(budget ? [...USUAL, budget] : USUAL)]
    .sort((a, b) => a - b)
    .map((b): [string, number] => [`Up to ${bytes(b)}`, b]),
];

/** How long its dev servers go unused before they sleep, 0 for never: the usual ones, and the one it has. */
export const idleChoices = (minutes: number): [string, number][] => [
  ...[...new Set([5, 15, 30, 60, minutes].filter((m) => m > 0))]
    .sort((a, b) => a - b)
    .map((m): [string, number] => [`Servers sleep after ${m} min`, m]),
  ["Servers never sleep", 0],
];

/** Where its heavy work can go, "" for itself. */
export function workChoices(row: LimitRow, rows: LimitRow[]) {
  const on = row.limits.heavyWorkOn;
  const choices: [string, string][] = [["Heavy work runs here", ""]];
  for (const r of rows) {
    if (r.key !== row.key) {
      choices.push([`Heavy work on ${r.me ? "this machine" : r.name}`, r.key]);
    }
  }
  if (on && !rows.some((r) => r.key === on)) {
    choices.push(["Heavy work on a machine that was removed", on]);
  }
  return choices;
}

/** What its budget does, under its name. */
export const limitsLine = ({ memoryBudget }: Limits) =>
  memoryBudget
    ? `Over ${bytes(memoryBudget)}, its tasks are warned, and slowed on Linux. When memory runs low, Zero stops their largest command.`
    : "No limit: tasks use the memory they need.";
