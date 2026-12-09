import { bytes } from "./details";

const TRAILING_PERIOD = /\.?$/u;

// Settings › Storage and Worktrees, as zerod's storage.rs answers them (build-dev/web/report-storage-35.md). Each read
// answers at once with the last walk; `walking` while a new one runs, asked again until it ends.

interface Amount {
  count: number;
  size: number | null;
}
export type StorageKind = Amount & {
  kind: string;
  clear: (Amount & { loses?: string }) | null;
  keeps: Amount & { why: string };
};
// A kind zerod clears.
export type Clearable = StorageKind & {
  clear: NonNullable<StorageKind["clear"]>;
};
export const clearable = (row: StorageKind): row is Clearable =>
  row.clear !== null;
export interface Storage {
  kinds: StorageKind[];
  partial?: boolean;
  walkedAt?: number;
  walking: boolean;
}
export interface Worktree {
  branch: string | null;
  dirty: boolean;
  force: boolean;
  path: string;
  project: string;
  removable: boolean;
  size: number | null;
  tasks: { id: string; state: "live" | "archived" }[];
  // Null when git couldn't count them: removed only with force, as zerod says in `why`.
  unpushed: number | null;
  why: string | null;
}
export interface Worktrees {
  partial?: boolean;
  walkedAt?: number;
  walking: boolean;
  worktrees: Worktree[];
}

// Each kind's name, and what one of it is called, as zerod lists them.
export const kindNames: Record<
  string,
  [title: string, one: string, many: string]
> = {
  transcripts: ["Live tasks' records", "task's folder", "tasks' folders"],
  archived: [
    "Archived tasks' records",
    "archived task's folder",
    "archived tasks' folders",
  ],
  snapshots: ["Rewind snapshots", "snapshot", "snapshots"],
  uploads: ["Files sent from devices", "file", "files"],
  media: ["Browser pictures", "picture", "pictures"],
  logs: ["Logs", "log", "logs"],
};

const counted = (count: number, kind: string) =>
  `${count} ${(kindNames[kind] ?? [kind, kind, kind])[count === 1 ? 1 : 2]}`;

// A row's amount: its size, or (snapshots have none) its count.
export const amount = (a: Amount, kind: string) =>
  a.size === null ? counted(a.count, kind) : bytes(a.size);

// The confirm for a clear: what goes and its size, what it costs, what stays.
export function clearConfirm(row: Clearable) {
  const { clear } = row;
  const name = counted(clear.count, row.kind);
  return {
    title:
      clear.size === null
        ? `Clear ${name}?`
        : `Clear ${name}, ${bytes(clear.size)}?`,
    detail: [
      clear.loses?.replace(TRAILING_PERIOD, "."),
      row.keeps.count
        ? `${counted(row.keeps.count, row.kind)} ${row.keeps.count === 1 ? "stays" : "stay"}: ${row.keeps.why.charAt(0).toLowerCase()}${row.keeps.why.slice(1)}.`
        : null,
    ]
      .filter(Boolean)
      .join(" "),
  };
}

// The confirm for a worktree's removal: its folder and size go; the branch, with its commits, stays.
export function removeConfirm(w: Worktree) {
  const name = w.branch ?? w.path.slice(w.path.lastIndexOf("/") + 1);
  const branch = w.branch
    ? `The branch ${w.branch} stays, with its commits.`
    : "Its commits stay in the repository until git cleans it.";
  return {
    title:
      w.size === null
        ? `Remove the worktree ${name}?`
        : `Remove the worktree ${name}, ${bytes(w.size)}?`,
    detail: [
      `Its folder goes: ${w.path}.`,
      w.dirty ? "Its uncommitted changes and new files go with it." : null,
      w.unpushed === null && w.why ? `${w.why}.` : null,
      branch,
    ]
      .filter(Boolean)
      .join(" "),
  };
}

// The rows by project, each project's in the order zerod gives them.
export function byProject(
  list: Worktree[]
): [project: string, rows: Worktree[]][] {
  const projects = new Map<string, Worktree[]>();
  for (const w of list) {
    projects.set(w.project, [...(projects.get(w.project) ?? []), w]);
  }
  return [...projects];
}
