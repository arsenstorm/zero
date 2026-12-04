// A conversation read as the Mac shows it (ZeroCore's TimelineBlock): your messages, then each turn's work folded
// under one line with only its answer in full.
import type { Ask, Item } from "./zero";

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

// Zero's words to a task about one of its asks (inbox.rs `delivery`), read as the Mac's NoticeText does: written for
// the agent ("The user ran your command ID (`…`). It FAILED with exit 1. Last of its output: …"), drawn for the user
// as one line: the ask's name and what came of it.
const openings = [
  "The user ran your command ", "The user stopped your command ", "Zero stopped your command ", "The user rejected your command ",
  "The user answered your ask ", "The user declined your ask ", "The user approved your ask ", "Your ask ",
];
const opens = (line: string) => openings.some((o) => line.startsWith(o)) && (!line.startsWith("Your ask ") || line.includes(" expired without an answer"));

// Two delivered as one message (the agent busy when both came), one each: split at a line that starts one, never
// inside a fence (a command's output).
export function notices(text: string): string[] {
  if (!opens(text)) return [text];
  const groups: string[][] = [];
  let fenced = false;
  for (const line of text.split("\n")) {
    if (line.startsWith("```")) fenced = !fenced;
    if (!groups.length || (!fenced && opens(line))) groups.push([line]);
    else groups[groups.length - 1].push(line);
  }
  return groups.map((g) => g.join("\n").trim()).filter(Boolean);
}

// `name`: the command's first line, or the ask's title. `outcome`: the Mac's words (Ask.runEnd, an option's own
// words), and "timed out", which the Mac lacked. `tone`: a failed run red, a lost one orange. `output`: what the run
// printed, or the words that came with the answer; null when there is nothing to open.
export type AskNotice = { id: string; name: string; command: boolean; outcome: string; tone?: "red" | "orange"; output: string | null };
export function askNotice(notice: string): AskNotice | null {
  const quoted = (open: string, close: string) => {
    const start = notice.indexOf(open);
    const end = start < 0 ? -1 : notice.indexOf(close, start + open.length);
    if (end < 0) return null;
    return { id: notice.slice(0, start).split(" ").at(-1) ?? "", words: notice.slice(start + open.length, end), rest: notice.slice(end + close.length) };
  };
  const ran = notice.startsWith("The user ran your command ");
  const stopped = notice.startsWith("The user stopped your command ");
  const timedOut = notice.startsWith("Zero stopped your command ");
  if (ran || stopped || timedOut || notice.startsWith("The user rejected your command ")) {
    const q = quoted(" (`", "`)");
    if (!q) return null;
    const fence = /```\n([\s\S]*?)\n?```\s*$/.exec(q.rest);
    const lost = q.rest.includes("Zero lost track of it");
    const failed = /It FAILED with exit (-?\d+)/.exec(q.rest)?.[1];
    const outcome = lost ? "lost" : stopped ? "stopped" : timedOut ? "timed out" : !ran ? "declined" : failed ? `ran, exited ${failed}` : "ran";
    // A lost run's line says what to do; a rejection's, the user's reason.
    const said = q.rest.replace(/^[\s:,.]+/, "").trim();
    const output = fence ? fence[1] : lost ? "Check what it did before running it again." : !ran && !stopped && !timedOut && said ? said : null;
    return { id: q.id, name: q.words.split("\n")[0], command: true, outcome, tone: lost ? "orange" : failed ? "red" : undefined, output };
  }
  const q = quoted(' ("', '")');
  if (!q) return null;
  const name = q.words || "Ask";
  if (notice.startsWith("The user answered your ask ")) {
    const [first, ...more] = q.rest.replace(/^: /, "").split("\n");
    return { id: q.id, name, command: false, outcome: first, output: more.join("\n").trim() || null };
  }
  if (notice.startsWith("The user declined your ask ")) return { id: q.id, name, command: false, outcome: "declined", output: q.rest.replace(/^[\s:,.]+/, "").trim() || null };
  if (notice.startsWith("Your ask ") && notice.includes(" expired without an answer")) return { id: q.id, name, command: false, outcome: "expired", output: null };
  return null;
}

// The ask a step made, when it was the agent asking the user through Zero (`zero run`, `ask`, `approve`), as the
// Mac's ConversationItem.ask: by its id in what the step printed, else by its words in the command, the first asked
// from when the step began. `own`: the task's own asks (not a provider approval's copy, a note or a message).
export function askOf(item: Item, own: Ask[]): Ask | null {
  const kind = item.kind;
  if (kind.type !== "command" || !/\bzero (run|ask|approve)\b/.test(kind.command)) return null;
  const id = /ask ([a-z0-9]{6})/.exec(kind.output)?.[1];
  const named = id ? own.find((a) => a.id === id || a.id.startsWith(`${id}@`)) : undefined;
  if (named) return named;
  const since = (item.at ?? 0) - 5000;
  const made = own.filter((a) => Date.parse(a.createdAt ?? "") >= since && kind.command.includes((a.kind === "run" ? a.command : null) ?? a.title));
  return made.sort((a, b) => Date.parse(a.createdAt ?? "") - Date.parse(b.createdAt ?? ""))[0] ?? null;
}

// What became of an ask, after " · " on its step's line: the Mac's words (AgentAskCard.answered), and "timed out".
export function askState(ask: Ask): { words: string; tone?: "red" | "orange" } {
  if (ask.state === "waiting" || ask.state === "pending") return { words: "waiting on you" };
  if (ask.state === "running") return { words: "running" };
  if (ask.state === "declined" || ask.state === "expired") return { words: ask.state };
  if (ask.kind !== "run") return { words: (ask.choice != null ? ask.options[ask.choice] : null) ?? ask.answer ?? "answered" };
  if (ask.status === "lost") return { words: "lost", tone: "orange" };
  if (ask.status === "stopped") return { words: "stopped" };
  if (ask.status === "timeout") return { words: "timed out" };
  return ask.exitCode ? { words: `ran, exited ${ask.exitCode}`, tone: "red" } : { words: "ran" };
}
