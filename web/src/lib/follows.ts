import type { Followed } from "./details";
import { linearUrl } from "./refs";

const LEADING_COLONS = /^[: ]+/u;
const NOT_WORD_CHARS = /[^\p{L}\p{N}-]+/u;
const GITHUB_COM_PULL =
  /github\.com\/[\w.-]+\/(?<repo>[\w.-]+)\/pull\/(?<number>\d+)/u;
const HTTPS = /^https?:\/\//u;
const TRAILING_SLASHES = /\/+$/u;
const HTTPS_GITHUB_COM_PULL =
  /https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/pull\/\d+/u;

// The details pane's links (details-pane.tsx, loaded with it), as the Mac's TaskDetails: what it follows grouped by
// issue (ZeroCore's LinkGroups), and its own links and facts (TaskLinksList).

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
  closed: boolean;
  follows: Followed[];
  name: string;
  state: string;
}
export interface IssueLinks {
  changes: Change[];
  folded: boolean;
  issue?: Followed;
  ticket: string;
}
export interface Groups {
  channels: Followed[];
  issues: IssueLinks[];
  other: Followed[];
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

/** The line the done and closed links fold behind: "more" only with links shown above it. */
export const foldedWords = (hidden: number, above: boolean) =>
  `${hidden} ${above ? "more, " : ""}done or closed`;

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
    const url = linearUrl(ticket, teams);
    if (url) {
      links.push({ title: ticket, url });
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
