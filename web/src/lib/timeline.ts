// A conversation read as the Mac shows it (ZeroCore's TimelineBlock): your messages, then each turn's work folded
// under one line with only its answer in full.
import type { Item } from "./zero";

export type Block =
  | { type: "user"; item: Item }
  | { type: "work"; id: string; items: Item[]; start?: number; end?: number; live: boolean }
  | { type: "answer"; item: Item }
  | { type: "step"; item: Item };

export function blocks(items: Item[], working: boolean): Block[] {
  const out: Block[] = [];
  let work: Item[] = [];
  let start: number | undefined;
  const flush = (end: number | undefined, live: boolean) => {
    if (!work.length) return;
    out.push({ type: "work", id: `work-${work[0].id}`, items: work, start: start ?? at(work[0]), end: end ?? at(work[work.length - 1]), live });
    work = [];
  };
  for (const item of items) {
    const kind = item.kind;
    if (kind.type === "user") {
      flush(undefined, false);
      out.push({ type: "user", item });
      start = at(item);
    } else if (kind.type === "agent" && kind.finalAnswer) {
      flush(at(item), false);
      out.push({ type: "answer", item });
    } else if (kind.type === "notice" && !kind.error) {
      flush(at(item), false);
      start = undefined;
      out.push({ type: "step", item });
    } else if (kind.type === "table") {
      flush(at(item), false);
      start = undefined;
      out.push({ type: "step", item });
    } else {
      work.push(item);
    }
  }
  // Working with nothing to show yet: the live line anyway, so it never looks stuck.
  if (working && !work.length && out.length) out.push({ type: "work", id: "work-live", items: [], start, live: true });
  flush(undefined, working);
  return out;
}

const at = (item: Item) => item.at ?? undefined;

// "Worked for 2m 37s"; finished, a zero tail is dropped ("8m"); live, both parts kept so the width holds.
export function took(verb: string, seconds: number | undefined, live = false) {
  if (seconds === undefined) return verb;
  if (seconds < 1) return `${verb} for a moment`;
  const s = Math.floor(seconds);
  const said = s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m ${s % 60}s` : `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
  return `${verb} for ${live ? said : said.replace(/ 0[sm]$/, "")}`;
}

// A message an agent or Zero gave the task ("<!-- from: zero -->\n…"): who from, and its words.
export function from(text: string): { from: string; text: string } | null {
  const match = /^<!-- from: (.+?) -->\n?/.exec(text);
  return match ? { from: match[1], text: text.slice(match[0].length) } : null;
}

// An answer without the ending line the agent gives Zero ("[zero: done]").
export const spoken = (text: string) => text.replace(/\n*\[zero: [^\]]*\]\s*$/, "").trimEnd();

// A task's name as the Mac gives it: its label, its title, its first message's first five words, else where it runs.
export function taskName(c: { label?: string | null; title?: string | null; items: Item[]; provider: string; cwd: string }) {
  if (c.label) return c.label;
  if (c.title) return c.title;
  for (const item of c.items) if (item.kind.type === "user") {
    const gist = gistOf(item.kind.text);
    if (gist) return gist;
  }
  return `${c.provider} in ${c.cwd.split("/").pop()}`;
}

function gistOf(prompt: string) {
  const words = (prompt.split("\n")[0] ?? "").split(" ").map((w) => w.replace(/^[^\p{L}\p{N}']+|[^\p{L}\p{N}']+$/gu, "")).filter(Boolean);
  if (words.length < 3) return null;
  const kept = words.slice(0, 5).join(" ");
  return kept[0].toUpperCase() + kept.slice(1) + (words.length > 5 ? "…" : "");
}

// When something happened, as the Mac's `When.stamp` says it: the time today, the day too before, the year once it
// isn't this one; in the user's own clock and words.
export function stamp(at: number, now = Date.now(), locale?: string) {
  const day = new Date(at);
  const today = new Date(now);
  const options: Intl.DateTimeFormatOptions = { hour: "numeric", minute: "2-digit" };
  if (day.toDateString() !== today.toDateString()) {
    options.month = "short";
    options.day = "numeric";
    if (day.getFullYear() !== today.getFullYear()) options.year = "numeric";
  }
  return day.toLocaleString(locale, options);
}
