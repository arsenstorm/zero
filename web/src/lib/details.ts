const LEADING_COLONS = /^[: ]+/u;
const NOT_WORD_CHARS = /[^\p{L}\p{N}-]+/u;
const GITHUB_COM_PULL =
  /github\.com\/[\w.-]+\/(?<repo>[\w.-]+)\/pull\/(?<number>\d+)/u;
const HTTPS = /^https?:\/\//u;
const TRAILING_SLASHES = /\/+$/u;
const HTTPS_GITHUB_COM_PULL =
  /https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/pull\/\d+/u;
const TRAILING_POINT_ZERO = /\.0$/u;

// The task's details pane (Details.tsx), as the Mac's TaskDetails: what it follows grouped by issue (ZeroCore's
// LinkGroups), its own links and facts (TaskLinksList), and how long and how much what it left running has used.

// One follow as zerod lists it (following.rs Followed): name and state are "" for a thread or a channel.
export interface Followed {
  session: string;
  topic: string;
  mine?: boolean;
  about?: string[];
  at: number;
  summary: string;
  name?: string;
  state?: string;
  closed?: boolean;
  error?: string | null;
  lastPoll: number;
}

// What a task left running (left.rs): `since` in ms, `memory` in bytes; a process's name is "" for a Watch device.
export interface LeftThing {
  id: string;
  kind: "process" | "simulator" | "container";
  name: string;
  since: number;
  memory: number;
  cpu: number;
}
export interface Left {
  task: string;
  archived: boolean;
  settled: boolean;
  things: LeftThing[];
}
// What a task's processes use now (uses.rs): bytes, percent of one core.
export interface Part {
  memory: number;
  cpu: number;
}
export interface Uses {
  cli: Part;
  mcp: Part;
  commands: Part;
}

export const source = (f: Followed) => f.topic.split("/")[0];
// The summary without its URL, or the topic before anything was read (FollowingView's title and url).
export function followTitle(f: Followed) {
  const words = f.summary
    .split(" ")
    .filter((w) => !w.startsWith("http"))
    .join(" ");
  return words || f.topic;
}
export const followUrl = (f: Followed) =>
  f.summary.split(" ").findLast((w) => w.startsWith("http")) ?? "";

export interface Change {
  name: string;
  state: string;
  closed: boolean;
  follows: Followed[];
}
export interface IssueLinks {
  ticket: string;
  issue?: Followed;
  changes: Change[];
  folded: boolean;
}
export interface Groups {
  issues: IssueLinks[];
  other: Followed[];
  channels: Followed[];
}

// By issue: its Linear issue and pull requests (the same change in several repositories as one), done ones folded;
// then what's about no issue, and the channels. `issues` in order, with whether each is done (undefined: no board).
export function linkGroups(
  follows: Followed[],
  issues: { ticket: string; done?: boolean }[]
): Groups {
  const groups: IssueLinks[] = [];
  const taken = new Set<Followed>();
  for (const { ticket, done } of issues) {
    const own = follows.filter((f) => !taken.has(f) && about(f, ticket));
    if (!own.length) {
      continue;
    }
    for (const f of own) {
      taken.add(f);
    }
    const changes: Change[] = [];
    for (const f of own.filter((item) => source(item) === "github")) {
      const name = shorn(f.name || f.summary, ticket);
      const state = f.state ?? "";
      const same = changes.find((c) => c.name === name && c.state === state);
      if (same) {
        same.follows.push(f);
      } else {
        changes.push({ name, state, closed: !!f.closed, follows: [f] });
      }
    }
    groups.push({
      ticket,
      issue: own.find((f) => source(f) === "linear"),
      changes,
      folded: done ?? own.every((f) => f.closed),
    });
  }
  const rest = follows.filter((f) => !taken.has(f));
  const channel = (f: Followed) =>
    source(f) === "slack" && f.topic.split("/").length === 2;
  return {
    issues: groups,
    other: rest.filter((f) => !channel(f)),
    channels: rest.filter(channel),
  };
}

// A pull request's name without the ticket it starts with ("ENG-1: Fix" → "Fix"): its issue's line says it.
function shorn(name: string, ticket: string) {
  if (!name.startsWith(ticket)) {
    return name;
  }
  const rest = name.slice(ticket.length).replace(LEADING_COLONS, "");
  return rest || name;
}

// The issue itself (linear/<ticket>), or a pull request whose name has the ticket as a word.
function about(f: Followed, ticket: string) {
  const parts = f.topic.split("/");
  if (source(f) === "linear") {
    return parts[1] === ticket;
  }
  if (source(f) !== "github") {
    return false;
  }
  return (f.name || f.summary).split(NOT_WORD_CHARS).includes(ticket);
}

// A GitHub pull request as "repo#123", another link without its scheme, words as they are.
export function shown(value: string) {
  const pr = value.match(GITHUB_COM_PULL);
  if (pr) {
    return `${pr[1]}#${pr[2]}`;
  }
  return HTTPS.test(value)
    ? value.replace(HTTPS, "").replace(TRAILING_SLASHES, "")
    : value;
}

const isLink = (value: string) => HTTPS.test(value);

// Its own links it doesn't follow (attributes that are addresses, its ticket when its team's page is known) and its
// facts (the rest). A PR its words mention stands in when no attribute names one.
export function ownLinks(
  attributes: Record<string, string>,
  ticket: string | null | undefined,
  follows: Followed[],
  mentioned: string | null,
  teams: Record<string, string> = {}
) {
  const entries = Object.entries(attributes).sort(([a], [b]) =>
    a < b ? -1 : 1
  );
  if (mentioned && !entries.some(([name]) => name.toUpperCase() === "PR")) {
    entries.unshift(["PR", mentioned]);
  }
  const followed = (url: string) => follows.some((f) => followUrl(f) === url);
  const links: { title: string; url: string }[] = [];
  const facts: { label: string; value: string }[] = [];
  for (const [name, value] of entries) {
    if (!isLink(value)) {
      facts.push({ label: name, value });
    } else if (!followed(value)) {
      links.push({ title: shown(value), url: value });
    }
  }
  if (ticket && !follows.some((f) => f.topic.endsWith(ticket))) {
    const space = teams[ticket.split("-")[0]];
    if (space) {
      links.push({
        title: ticket,
        url: `https://linear.app/${space}/issue/${ticket}`,
      });
    } else {
      facts.push({ label: "Ticket", value: ticket });
    }
  }
  return { links, facts };
}

// The latest GitHub pull request in these words, newest first.
export function mentionedPR(texts: (string | null | undefined)[]) {
  for (const text of texts) {
    const found = text?.match(HTTPS_GITHUB_COM_PULL);
    if (found) {
      return found[0];
    }
  }
  return null;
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
  critical: boolean;
  compressed: number;
  swapUsed: number;
  swapTotal: number;
  groups: { name: string; memory: number; processes: number; tasks: boolean }[];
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
