import type { IconName } from "../components/ui/icon";
import { taskOrder, type View } from "./order";
import { pageTitles, rank, type SettingsEntry } from "./settings-index";
import type { BoardRow, Summary, Workspace } from "./zero";

// The Go to palette's list (components/go-to.tsx): every task, then every place, filtered as Settings' search is.

/**
 * Every task as the sidebar lists them, on every machine and in every workspace (the one shown first), each lead with
 * all its workers under it. `leads`: every machine's (lib/network's useLeads). What the sidebar's Tasks menu narrows
 * away, or a closed lead hides, is here too.
 */
export function everyTask(o: {
  leads: BoardRow[];
  tasks: Summary[];
  workspace: string;
  workspaces: Workspace[];
  view: View;
}): string[] {
  const view: View = {
    ...o.view,
    machine: null,
    opened: new Set(o.leads.map((r) => r.session)),
  };
  const shown = o.workspaces.find((w) => w.id === o.workspace);
  const spaces = [
    { id: o.workspace, tasks: shown?.tasks },
    ...o.workspaces.filter((w) => w.id !== o.workspace),
  ];
  // A lead whose workspace zerod no longer lists: its own place, last.
  for (const id of new Set(o.leads.map((r) => r.workspace ?? "zero"))) {
    if (!spaces.some((w) => w.id === id)) {
      spaces.push({ id, tasks: undefined });
    }
  }
  return spaces.flatMap((w) =>
    taskOrder({
      rows: o.leads,
      tasks: o.tasks,
      workspace: w.id,
      view,
      order: w.tasks,
    })
  );
}

export interface Target {
  // A place's icon, as the sidebar and the rail draw it.
  icon?: IconName;
  // A page's path, or a task's id.
  id: string;
  kind: "task" | "place";
  title: string;
  // A worker: set in under its lead, as in the sidebar.
  worker?: boolean;
}

// The places, as the sidebar and the rail have them, then Settings' pages (lib/settings-index's titles).
export const places: Target[] = [
  ...(
    [
      ["/inbox", "Inbox", "inbox"],
      ["/board", "All tasks", "list-checkbox"],
      ["/later", "Later", "bookmark"],
      ["/pads", "Scratchpads", "note-3"],
      ["/loops", "Loops", "repeat"],
      ["/settings", "Settings", "gear"],
    ] as const
  ).map(([id, title, icon]) => ({ id, title, icon })),
  ...Object.entries(pageTitles).map(([id, title]) => ({
    id,
    title,
    icon: id === "/settings/agents" ? ("robot" as const) : ("gear" as const),
  })),
].map((p) => ({ ...p, kind: "place" }));

const entry = (t: Target): SettingsEntry => ({
  id: t.id,
  title: t.title,
  // A settings page is found by "settings" too.
  section: t.id.startsWith("/settings/") ? "Settings" : "",
  page: "",
  keywords: [],
  detail: "",
});

/** What `query` finds: all of it while nothing is typed, else the matches best first, tasks before places. */
export function find(targets: Target[], query: string): Target[] {
  if (!query.trim()) {
    return targets;
  }
  return targets
    .map((t, index) => ({ t, index, rank: rank(entry(t), query) }))
    .filter(
      (r): r is { t: Target; index: number; rank: number } => r.rank !== null
    )
    .sort(
      (a, b) =>
        Number(a.t.kind === "place") - Number(b.t.kind === "place") ||
        a.rank - b.rank ||
        a.index - b.index
    )
    .map((r) => r.t);
}
