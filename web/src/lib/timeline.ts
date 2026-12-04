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
  // The messages given to the agent: a held event (a paused task's) gives way to the later one it went in.
  const given = items.flatMap((item, at) => (item.kind.type === "user" && from(item.kind.text) ? [{ at, text: item.kind.text }] : []));
  for (const [index, original] of items.entries()) {
    let item = original;
    const words = heldWords(item);
    if (words) {
      if (given.some((g) => g.at > index && g.text.includes(words))) continue;
      // Held events in a row are one message, as zerod joins them: one turn, a row per part.
      const last = out.at(-1);
      if (!work.length && last?.type === "user" && last.item.id.startsWith("held-") && last.item.kind.type === "user") {
        out[out.length - 1] = { type: "user", item: { ...last.item, kind: { type: "user", text: `${last.item.kind.text}\n\n${words}` } } };
        continue;
      }
      item = { ...item, kind: { type: "user", text: words } };
    }
    const kind = item.kind;
    if (kind.type === "user") {
      flush(undefined, false);
      out.push({ type: "user", item });
      start = at(item);
    } else if (kind.type === "agent" && kind.finalAnswer) {
      // Ending on an ask: the words just before it are the reasoning behind the question, shown in full above it
      // rather than folded with the commands. Only words that are the work's last.
      const before = /\[zero: asked[^\]]*\]\s*$/.test(kind.text) && work.at(-1)?.kind.type === "agent" ? work.pop() : undefined;
      flush(at(item), false);
      if (before) out.push({ type: "answer", item: before });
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

// An event zerod held for a paused task (send.rs `tell_as`): its words whole, as they'll be delivered, so it reads as
// a given message does. A held notice without a from-line stays a notice.
const heldWords = (item: Item) => (item.id.startsWith("held-") && item.kind.type === "notice" && !item.kind.error && from(item.kind.text) ? item.kind.text : null);

// Whether words run right to left, by their first strong letter (the Mac's Bidi.rightToLeft).
export const rightToLeft = (text: string) => /^[^\p{L}]*[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFC]/u.test(text);

// A step as one line, for the live turn's latest (the Mac's StepLine): what it is, on one line whatever its kind.
// `strong`: its first words, drawn medium (a tool's name).
export function stepWords(item: Item): { strong?: string; text: string; mono?: boolean } {
  const k = item.kind;
  const first = (text: string) => text.split("\n").find((l) => l.trim()) ?? "";
  switch (k.type) {
    case "command":
      return k.description ? { text: k.description } : { text: `$ ${commandLine(k.command)}`, mono: true };
    case "tool":
      return { strong: toolName(k.name), text: toolDetail(k.detail) };
    case "fileChange":
      return { text: `Edited ${k.changes.map((c) => c.path.split("/").pop()).join(", ")}` };
    case "table":
      return { text: k.title || `A table of ${k.rows.length}` };
    case "user":
      return { text: first(from(k.text)?.text ?? k.text) };
    default:
      return { text: first(k.text) };
  }
}

// A tool's arguments as words (the Mac's ToolNames.detail): a JSON object's values, shortest first (what it's about
// before what it says); anything else as it is.
export function toolDetail(raw: string) {
  try {
    const object = JSON.parse(raw);
    if (!object || typeof object !== "object" || Array.isArray(object)) return raw;
    const values = Object.values(object).flatMap((v) => (typeof v === "string" ? [v] : typeof v === "number" ? [String(v)] : Array.isArray(v) ? [v.join(", ")] : []));
    return values.sort((a, b) => [...a].length - [...b].length).join(" · ");
  } catch {
    return raw;
  }
}

// "2m 37s", "45s", "1h 3m" (the Mac's Took.length).
export function lasted(seconds: number) {
  const s = Math.max(0, Math.floor(seconds));
  return s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m ${s % 60}s` : `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
}

// "Worked for 2m 37s"; finished, a zero tail is dropped ("8m"); live, both parts kept so the width holds.
export function took(verb: string, seconds: number | undefined, live = false) {
  if (seconds === undefined) return verb;
  if (seconds < 1) return `${verb} for a moment`;
  const said = lasted(seconds);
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

// When something happened, as the Mac's `When.stamp` says it: the time today, the day too before ("Oct 7 at 5:39 PM"), the year once it
// isn't this one; in the user's own clock and words.
export function stamp(at: number, now = Date.now(), locale?: string) {
  const day = new Date(at);
  const today = new Date(now);
  const time = day.toLocaleTimeString(locale, { hour: "numeric", minute: "2-digit" });
  if (day.toDateString() === today.toDateString()) return time;
  const options: Intl.DateTimeFormatOptions = { month: "short", day: "numeric" };
  if (day.getFullYear() !== today.getFullYear()) options.year = "numeric";
  return `${day.toLocaleDateString(locale, options)} at ${time}`;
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

// A command as its step's row says it (the Mac's CommandText.line): the line that says something. A leading
// `cd somewhere &&` is where, not what; a heredoc's first line is only its interpreter, so its body's first line goes
// with it.
const heredoc = /\s*<<-?\s*['"]?\w+['"]?/;
export function commandLine(command: string) {
  const lines = command.split("\n").map((l) => l.trim()).filter(Boolean);
  if (!lines.length) return "";
  const first = lines[0].replace(/^cd\s+\S+\s*&&\s*/, "");
  if (!heredoc.test(first)) return first;
  const head = first.replace(heredoc, "");
  return lines.length > 1 ? `${head} · ${lines[1]}` : head;
}

// A tool as people say it (the Mac's ToolNames.name): "mcp__linear-server__list_comments" is "Linear · list comments".
export function toolName(raw: string) {
  if (raw === "Agent" || raw === "Task") return "Subagent";
  if (!raw.startsWith("mcp__")) return raw;
  const parts = raw.slice(5).split("__");
  if (parts.length < 2) return raw;
  const server = parts[0].replace("-server", "").split(/[_-]/).filter(Boolean).pop() ?? parts[0];
  return `${server[0].toUpperCase()}${server.slice(1).toLowerCase()} · ${parts.slice(1).join(" ").replaceAll("_", " ")}`;
}

// A given message in its parts (the Mac's ConversationItem.parts): zerod joins the reports that waited, each with its
// own from-line; split at every such line outside a fence, each part keeping its sender.
export type Part = { from: string; text: string };
export function parts(first: string, text: string): Part[] {
  const pieces: { from: string; lines: string[] }[] = [{ from: first, lines: [] }];
  let fenced = false;
  for (const line of text.split("\n")) {
    if (line.startsWith("```")) fenced = !fenced;
    const sender = fenced ? null : /^<!-- from: (.+?) -->/.exec(line);
    if (sender) pieces.push({ from: sender[1], lines: [] });
    else pieces[pieces.length - 1].lines.push(line);
  }
  const kept = pieces.map((p) => ({ from: p.from, text: p.lines.join("\n").trim() })).filter((p) => p.text);
  return kept.length ? kept : [{ from: first, text }];
}

// A given message as the conversation shows it, a row each: its parts, Zero's own split into its notices.
export const givenRows = (first: string, text: string): Part[] =>
  parts(first, text).flatMap((p) => (p.from === "zero" ? notices(p.text).map((n) => ({ from: "zero", text: n })) : [p]));

// A worker's report line (heard.rs) as its name and what it says after it, split at the earliest state named.
const states = [
  " is waiting on the user's answer", " is waiting on a background run", " is waiting:", " finished:", " failed:", " looks stuck:",
  " hit a usage limit", " is blocked:", " stopped: its process ended", " stopped without an answer",
];
export function worker(text: string): { name: string; says: string } | null {
  if (!text.startsWith("Worker ")) return null;
  const line = text.split("\n")[0];
  const at = Math.min(...states.map((s) => line.indexOf(s)).filter((i) => i >= 0));
  return Number.isFinite(at) ? { name: line.slice(7, at), says: line.slice(at + 1) } : null;
}

// Zero's word that the task moved under a lead, or that a lead took a worker on (adopt.rs): what to say, the other
// task's name and id.
export function moved(text: string): { says: string; name: string; id: string } | null {
  const named = (says: string, task: string) => {
    const open = task.lastIndexOf(" (");
    return open < 0 ? null : { says, name: task.slice(0, open), id: task.slice(open + 2) };
  };
  const took = text.indexOf(") took this task on: you're its worker now");
  if (took >= 0) return named("Moved under", text.slice(0, took));
  const under = text.indexOf(" moved this task under ");
  const end = text.indexOf("): you're its worker now");
  if (under >= 0 && end > under) return named("Moved under", text.slice(under + 23, end));
  const gave = text.indexOf(" gave you a worker: ");
  const from = gave < 0 ? -1 : text.indexOf("). Its reports come to you from now on", gave);
  return from < 0 ? null : named("Took on", text.slice(gave + 20, from));
}

// A row of the conversation (the Mac's TimelineRow): a block, or turns Zero started that changed nothing for the user,
// folded into one.
export type Row = { type: "block"; block: Block } | { type: "quiet"; id: string; blocks: Block[]; turns: number };
const idOf = (b: Block) => (b.type === "work" ? b.id : b.item.id);
const givenOf = (b: Block) => (b.type === "user" && b.item.kind.type === "user" ? from(b.item.kind.text) : null);
const says = (b: Block) => b.type === "answer" && b.item.kind.type === "agent" && !!spoken(b.item.kind.text).trim();
const changes = /\bzero (run|ask|approve|issue)\b|\bzero_(run|ask|approve|issue)\b|\[zero: asked/;

// A turn a worker's report or an event started that asked the user nothing and set no issue row.
function quiet(turn: Block[]) {
  const given = turn[0] && givenOf(turn[0]);
  if (!given) return false;
  const own = givenRows(given.from, given.text);
  // The user's own answer to an ask, passed on by Zero, and a worker taken on: theirs to see, bare.
  if (own.some((r) => r.from === "zero" && (askNotice(r.text) || r.text.includes(" gave you a worker: ")))) return false;
  if (turn.some((b) => b.type === "work" && b.live)) return false;
  const items = turn.slice(1).flatMap((b) => (b.type === "work" ? b.items : [b.item]));
  return !items.some((i) => {
    const k = i.kind;
    return k.type === "table" || changes.test(k.type === "command" ? k.command : k.type === "tool" ? k.name : k.type === "agent" ? k.text : "");
  });
}

// Consecutive quiet turns fold together, so what changed for the user stands out. The last turn, being read, never
// folds; what the agent said to the user stays out, where it was, and the group ends before it.
export function rows(blocks: Block[]): Row[] {
  const turns: Block[][] = [[]];
  for (const b of blocks) {
    if (b.type === "user" && turns[turns.length - 1].length) turns.push([]);
    turns[turns.length - 1].push(b);
  }
  const out: Row[] = [];
  let folded: Block[][] = [];
  const fold = () => {
    const shown = (t: Block[]) => Math.max(1, (givenOf(t[0]) ? givenRows(givenOf(t[0])!.from, givenOf(t[0])!.text) : []).length);
    const count = folded.reduce((n, t) => n + shown(t), 0);
    const last = folded.at(-1)?.[0];
    // One turn, one notice alone: shown bare.
    if (count === 1 && folded.length === 1 && folded[0].length === 1) out.push({ type: "block", block: folded[0][0] });
    // Named by its last turn: older pages coming in above add turns at its start, and it stays the same row.
    else if (last) out.push({ type: "quiet", id: `quiet-${idOf(last)}`, blocks: folded.flat(), turns: count });
    folded = [];
  };
  turns.forEach((turn, index) => {
    if (index < turns.length - 1 && quiet(turn)) {
      const words = turn.findIndex(says);
      if (words < 0) return void folded.push(turn);
      folded.push(turn.slice(0, words));
      fold();
      out.push(...turn.slice(words).map((block): Row => ({ type: "block", block })));
      return;
    }
    fold();
    out.push(...turn.map((block): Row => ({ type: "block", block })));
  });
  fold();
  return out;
}

// Who a quiet row's turns were from, as an event in the conversation (the Mac's QuietTurns.from). `names`: each
// sender's name ("Zero" for zero, "A task" for one unknown), in order.
export function quietWords(names: string[], turns: number, zeroOnly: boolean) {
  const each = [...new Set(names)];
  if (!each.length) return turns === 1 ? "An update" : `${turns} updates`;
  if (each.length === 1 && zeroOnly) return turns === 1 ? "A note from Zero" : `${turns} notes from Zero`;
  if (each.length === 1) return `${each[0]} reported back${turns === 1 ? "" : ` ${turns} times`}`;
  return `${turns} updates from ${each[0]} and ${each.length === 2 ? each[1] : "others"}`;
}

// What's wrong with a task, as zerod's `Conversation::attention` orders it (the Mac's `attention`, its trouble only):
// waiting on the user comes first, then a usage limit, a stall, a failure.
type Troubled = {
  approvals?: unknown[];
  usage?: { limited: boolean; resetsAt?: number | null } | null;
  failure?: { kind: string; message: string; again?: string } | null;
  stalled?: string | null;
  items: Item[];
};
export function trouble(c: Troubled): "limited" | "stuck" | "failed" | null {
  if (c.approvals?.length) return null;
  if (c.usage?.limited || c.failure?.kind === "limit") return "limited";
  if (c.stalled != null) return "stuck";
  return c.failure ? "failed" : null;
}

// The user's own last message, when its turn failed or a limit stopped it and nothing answered it since (the Mac's
// `unanswered`): its id, why, and what Zero does next. `time` says a moment as the page does.
export function unanswered(c: Troubled, time: (at: number) => string = (at) => stamp(at)): { id: string; what: string; again?: string } | null {
  const why = trouble(c);
  if (why !== "failed" && why !== "limited") return null;
  for (const item of c.items.toReversed()) {
    const k = item.kind;
    if (k.type === "agent" && k.finalAnswer) return null;
    if (k.type !== "user" || from(k.text)) continue;
    if (why === "failed") return { id: item.id, what: c.failure?.message ?? "the turn failed", again: c.failure?.again };
    // At a limit: when it resets, Zero carries it on a minute later (zerod's after_reset).
    const reset = c.usage?.resetsAt;
    return { id: item.id, what: "the usage limit is reached", again: reset ? `Zero carries it on once it resets, at ${time((reset + 60) * 1000)}.` : undefined };
  }
  return null;
}

// Stuck or out of usage, said at the end of the work (the Mac's `health`): the callout's label and words.
export function health(c: Troubled, time: (at: number) => string = (at) => stamp(at)): { label: string; text: string } | null {
  const why = trouble(c);
  if (why === "stuck") return { label: "Stuck", text: c.stalled || "It has stopped making progress." };
  if (why !== "limited") return null;
  const reset = c.usage?.resetsAt;
  return { label: "Usage limit", text: `The provider's usage limit is reached.${reset ? ` Resets ${time(reset * 1000)}.` : ""}` };
}

// A callout's label and words: a notice that names itself ("Blocked: the words") gives the label; the rest say Error.
export function labelled(text: string): [string, string] {
  const colon = text.indexOf(":");
  if (colon >= 0 && colon <= 24 && !text.slice(0, colon).includes("\n") && text[colon + 1] === " ") return [text.slice(0, colon), text.slice(colon + 1).trim()];
  return ["Error", text];
}
