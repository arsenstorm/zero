// A conversation read as the Mac shows it (ZeroCore's TimelineBlock): your messages, then each turn's work folded
// under one line with only its answer in full.

import { declines } from "./answers";
import { filesIn } from "./tokens";
import { from, type Part, parts, spoken, stamp, toolName } from "./words";
import type { Ask, Item } from "./zero";

const ZERO_ASKED = /\[zero: asked[^\]]*\]\s*$/u;
const ZERO_COMMAND = /^\s*zero\s/u;
const ZERO_TOOL = /(?:^|__)zero_/u;
const RIGHT_TO_LEFT_START =
  /^[^\p{L}]*[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFC]/u;
const ZERO_UNIT = / 0[sm]$/u;
const RAN_BY = /^ without a card \((?<by>.+?)\)\. It (?:succeeded|FAILED)/su;
// A run Zero ran without a card: the line it was run by (its ask's answer), "Ran by your rule `bench`".
const ranBy = (rest: string) => {
  const by = RAN_BY.exec(rest)?.groups?.by;
  return by ? { by } : {};
};
const TRAILING_FENCE = /```\n(?<code>[\s\S]*?)\n?```\s*$/u;
const IT_FAILED_WITH_EXIT = /It FAILED with exit (?<code>-?\d+)/u;
const LEADING_PUNCTUATION = /^[\s:,.]+/u;
const LEADING_COLON = /^: /u;
const ZERO_RUN_ASK_APPROVE =
  /\bzero (?<command>run|ask|approve|linear|slack)\b/u;
const ASK_ID_IN_TEXT = /ask (?<ask>[a-z0-9]{6})/u;
const CD_PREFIX = /^cd\s+\S+\s*&&\s*/u;
const HTTPS_PULL_ISSUES =
  /^https?:\/\/[^/]+\/(?<owner>[^/]+)\/(?<repo>[^/]+)\/(?:pull|issues)\/(?<number>\d+)$/u;
const HTTPS = /^https?:\/\//u;
// What goes before each of a pull or issue link's parts, shortened: owner/repo#number.
const PULL_SEPARATORS = ["", "/", "#"];
const RISK = /risk/iu;
const LEADING_LETTER = /^\p{L}/u;

export type Block =
  | { type: "user"; item: Item }
  | {
      type: "work";
      id: string;
      items: Item[];
      start?: number;
      end?: number;
      live: boolean;
    }
  | { type: "answer"; item: Item }
  | { type: "step"; item: Item };

export function blocks(listed: Item[], working: boolean): Block[] {
  const out: Block[] = [];
  let work: Item[] = [];
  let start: number | undefined;
  const flush = (end: number | undefined, live: boolean) => {
    if (!work.length) {
      return;
    }
    out.push({
      type: "work",
      id: `work-${work[0].id}`,
      items: work,
      start: start ?? at(work[0]),
      end: end ?? at(work.at(-1) ?? work[0]),
      live,
    });
    work = [];
  };
  // The messages given to the agent: a held event (a paused task's) gives way to the later one it went in.
  const items = advised(listed);
  const given = items.flatMap((item, index) =>
    item.kind.type === "user" && from(item.kind.text)
      ? [{ at: index, text: item.kind.text }]
      : []
  );
  for (const [index, original] of items.entries()) {
    const item = heldAs(original, index, given, out, !work.length);
    if (!item) {
      continue;
    }
    const { kind } = item;
    if (kind.type === "user") {
      flush(undefined, false);
      out.push({ type: "user", item });
      start = at(item);
    } else if (kind.type === "agent" && kind.finalAnswer) {
      // Ending on an ask: the words just before it are the reasoning behind the question, shown in full above it
      // rather than folded with the commands. Only words that are the work's last.
      const before = reasoningBefore(kind.text, work);
      flush(at(item), false);
      if (before) {
        out.push({ type: "answer", item: before });
      }
      out.push({ type: "answer", item });
    } else if (isStep(kind)) {
      flush(at(item), false);
      start = undefined;
      out.push({ type: "step", item });
    } else if (!repeated(work.at(-1), kind)) {
      work.push(item);
    }
  }
  // Working with nothing to show yet: the live line anyway, so it never looks stuck.
  if (working && !work.length && out.length) {
    out.push({ type: "work", id: "work-live", items: [], start, live: true });
  }
  flush(undefined, working);
  return out;
}

const at = (item: Item) => item.at ?? undefined;

// The same error said again at once (Codex sends a failed turn's error twice): one callout.
const repeated = (last: Item | undefined, kind: Item["kind"]) =>
  kind.type === "notice" &&
  kind.error === true &&
  last?.kind.type === "notice" &&
  last.kind.error === true &&
  last.kind.text === kind.text;

// A held event as the message it went in; null when a later given message holds its words, or it joined the held
// one before it (`joinable`: no work between them).
function heldAs(
  item: Item,
  index: number,
  given: { at: number; text: string }[],
  out: Block[],
  joinable: boolean
): Item | null {
  const words = heldWords(item);
  if (!words) {
    return item;
  }
  if (given.some((g) => g.at > index && g.text.includes(words))) {
    return null;
  }
  if (joinable && joinedHeld(out, words)) {
    return null;
  }
  return { ...item, kind: { type: "user", text: words } };
}

// Held events in a row are one message, as zerod joins them: one turn, a row per part. Whether `words` joined the last.
function joinedHeld(out: Block[], words: string): boolean {
  const last = out.at(-1);
  if (
    last?.type !== "user" ||
    !last.item.id.startsWith("held-") ||
    last.item.kind.type !== "user"
  ) {
    return false;
  }
  out[out.length - 1] = {
    type: "user",
    item: {
      ...last.item,
      kind: { type: "user", text: `${last.item.kind.text}\n\n${words}` },
    },
  };
  return true;
}

// The words before an ask, taken off the work when they are its last.
function reasoningBefore(text: string, work: Item[]) {
  if (!ZERO_ASKED.test(text)) {
    return;
  }
  // Past its own `zero` steps after the words (the ask itself, a note): those stay in the work.
  let last = work.length - 1;
  while (last >= 0 && ownZeroStep(work[last].kind)) {
    last -= 1;
  }
  return work[last]?.kind.type === "agent"
    ? work.splice(last, 1)[0]
    : undefined;
}

// An agent's own step through Zero: `zero …` in a shell, or one of Zero's tools.
const ownZeroStep = (kind: Item["kind"]) =>
  (kind.type === "command" && ZERO_COMMAND.test(kind.command)) ||
  (kind.type === "tool" && ZERO_TOOL.test(kind.name));

// A line of its own between the work: a notice that is no error, or a table.
const isStep = (kind: Item["kind"]) =>
  (kind.type === "notice" && !kind.error) || kind.type === "table";

// An event zerod held for a paused task (send.rs `tell_as`): its words whole, as they'll be delivered, so it reads as
// a given message does. A held notice without a from-line stays a notice.
const heldWords = (item: Item) =>
  item.id.startsWith("held-") &&
  item.kind.type === "notice" &&
  !item.kind.error &&
  from(item.kind.text)
    ? item.kind.text
    : null;

// Whether words run right to left, by their first strong letter (the Mac's Bidi.rightToLeft).
export const rightToLeft = (text: string) => RIGHT_TO_LEFT_START.test(text);

// A step as one line, for the live turn's latest (the Mac's StepLine): what it is, on one line whatever its kind.
// `strong`: its first words, drawn medium (a tool's name).
export function stepWords(item: Item): {
  strong?: string;
  text: string;
  mono?: boolean;
} {
  const k = item.kind;
  const first = (text: string) => text.split("\n").find((l) => l.trim()) ?? "";
  switch (k.type) {
    case "command":
      return k.description
        ? { text: k.description }
        : { text: `$ ${commandLine(k.command)}`, mono: true };
    case "tool":
      return { strong: toolName(k.name), text: toolDetail(k.detail) };
    case "fileChange":
      return {
        text: `Edited ${k.changes.map((c) => c.path.split("/").pop()).join(", ")}`,
      };
    case "table":
      return { text: k.title || `A table of ${k.rows.length}` };
    case "user":
      return { text: first(from(k.text)?.text ?? k.text) };
    default:
      return { text: first(k.text) };
  }
}

// One argument's value as words: a string as it is, a number written out, a list joined; anything else, none.
const detailWords = (v: unknown) => {
  if (typeof v === "string") {
    return [v];
  }
  if (typeof v === "number") {
    return [String(v)];
  }
  return Array.isArray(v) ? [v.join(", ")] : [];
};

// A tool's arguments as words (the Mac's ToolNames.detail): a JSON object's values, shortest first (what it's about
// before what it says); anything else as it is.
export function toolDetail(raw: string) {
  try {
    const object = JSON.parse(raw);
    if (!object || typeof object !== "object" || Array.isArray(object)) {
      return raw;
    }
    const values = Object.values(object).flatMap(detailWords);
    return values.sort((a, b) => [...a].length - [...b].length).join(" · ");
  } catch {
    return raw;
  }
}

// "2m 37s", "45s", "1h 3m" (the Mac's Took.length).
export function lasted(seconds: number) {
  const s = Math.max(0, Math.floor(seconds));
  if (s < 60) {
    return `${s}s`;
  }
  return s < 3600
    ? `${Math.floor(s / 60)}m ${s % 60}s`
    : `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
}

// "Worked for 2m 37s"; finished, a zero tail is dropped ("8m"); live, both parts kept so the width holds.
export function took(verb: string, seconds: number | undefined, live = false) {
  if (seconds === undefined) {
    return verb;
  }
  if (seconds < 1) {
    return `${verb} for a moment`;
  }
  const said = lasted(seconds);
  return `${verb} for ${live ? said : said.replace(ZERO_UNIT, "")}`;
}

// A task's name as the Mac gives it: its label, its title, its first message's first five words, else where it runs.
export function taskName(c: {
  label?: string | null;
  title?: string | null;
  items: Item[];
  provider: string;
  cwd: string;
}) {
  if (c.label) {
    return c.label;
  }
  if (c.title) {
    return c.title;
  }
  for (const item of c.items) {
    if (item.kind.type === "user") {
      const gist = gistOf(item.kind.text);
      if (gist) {
        return gist;
      }
    }
  }
  return `${c.provider} in ${c.cwd.split("/").pop()}`;
}

function gistOf(prompt: string) {
  const words = (prompt.split("\n")[0] ?? "")
    .split(" ")
    .map((w) => w.replace(/^[^\p{L}\p{N}']+|[^\p{L}\p{N}']+$/gu, ""))
    .filter(Boolean);
  if (words.length < 3) {
    return null;
  }
  const head = words.slice(0, 5).join(" ");
  return head[0].toUpperCase() + head.slice(1) + (words.length > 5 ? "…" : "");
}

// Zero's words to a task about one of its asks (inbox.rs `delivery`), read as the Mac's NoticeText does: written for
// the agent ("The user ran your command ID (`…`). It FAILED with exit 1. Last of its output: …"), drawn for the user
// as one line: the ask's name and what came of it.
const openings = [
  "The user ran your command ",
  "Zero ran your command ",
  "The user stopped your command ",
  "Zero stopped your command ",
  "The user rejected your command ",
  "The user answered your ask ",
  "The user declined your ask ",
  "The user approved your ask ",
  "Your ask ",
];
const opens = (line: string) =>
  openings.some((o) => line.startsWith(o)) &&
  (!line.startsWith("Your ask ") ||
    line.includes(" expired without an answer"));

// Two delivered as one message (the agent busy when both came), one each: split at a line that starts one, never
// inside a fence (a command's output).
export function notices(text: string): string[] {
  if (!opens(text)) {
    return [text];
  }
  const groups: string[][] = [];
  let fenced = false;
  for (const line of text.split("\n")) {
    if (line.startsWith("```")) {
      fenced = !fenced;
    }
    const group = groups.at(-1);
    if (!group || (!fenced && opens(line))) {
      groups.push([line]);
    } else {
      group.push(line);
    }
  }
  return groups.map((g) => g.join("\n").trim()).filter(Boolean);
}

// `name`: the command's first line, or the ask's title. `outcome`: the Mac's words (Ask.runEnd, an option's own
// words), and "timed out", which the Mac lacked. `tone`: a failed run red, a lost one orange. `output`: what the run
// printed, or the words that came with the answer; null when there is nothing to open.
export interface AskNotice {
  // A run Zero ran without a card: what ran it, as its ask's answer says.
  by?: string;
  command: boolean;
  id: string;
  name: string;
  outcome: string;
  output: string | null;
  tone?: "red" | "orange";
}
export function askNotice(notice: string): AskNotice | null {
  const quoted = (open: string, close: string) => {
    const start = notice.indexOf(open);
    const end = start < 0 ? -1 : notice.indexOf(close, start + open.length);
    if (end < 0) {
      return null;
    }
    return {
      id: notice.slice(0, start).split(" ").at(-1) ?? "",
      words: notice.slice(start + open.length, end),
      rest: notice.slice(end + close.length),
    };
  };
  const ran =
    notice.startsWith("The user ran your command ") ||
    notice.startsWith("Zero ran your command ");
  const stopped = notice.startsWith("The user stopped your command ");
  const timedOut = notice.startsWith("Zero stopped your command ");
  if (
    ran ||
    stopped ||
    timedOut ||
    notice.startsWith("The user rejected your command ")
  ) {
    const q = quoted(" (`", "`)");
    if (!q) {
      return null;
    }
    const fence = TRAILING_FENCE.exec(q.rest);
    const lost = q.rest.includes("Zero lost track of it");
    const failed = IT_FAILED_WITH_EXIT.exec(q.rest)?.[1];
    const outcomeOf = () => {
      if (lost) {
        return "lost";
      }
      if (stopped) {
        return "stopped";
      }
      if (timedOut) {
        return "timed out";
      }
      if (!ran) {
        return "declined";
      }
      return failed ? `ran, exited ${failed}` : "ran";
    };
    // A lost run's line says what to do; a rejection's, the user's reason.
    const said = q.rest.replace(LEADING_PUNCTUATION, "").trim();
    const outputOf = () => {
      if (fence) {
        return fence[1];
      }
      if (lost) {
        return "Check what it did before running it again.";
      }
      return !(ran || stopped || timedOut) && said ? said : null;
    };
    let tone: AskNotice["tone"];
    if (lost) {
      tone = "orange";
    } else if (failed) {
      tone = "red";
    }
    return {
      id: q.id,
      name: q.words.split("\n")[0],
      command: true,
      outcome: outcomeOf(),
      tone,
      output: outputOf(),
      ...ranBy(q.rest),
    };
  }
  const q = quoted(' ("', '")');
  if (!q) {
    return null;
  }
  const name = q.words || "Ask";
  if (notice.startsWith("The user answered your ask ")) {
    const [first, ...more] = q.rest.replace(LEADING_COLON, "").split("\n");
    return {
      id: q.id,
      name,
      command: false,
      outcome: first,
      output: more.join("\n").trim() || null,
    };
  }
  if (notice.startsWith("The user declined your ask ")) {
    return {
      id: q.id,
      name,
      command: false,
      outcome: "declined",
      output: q.rest.replace(LEADING_PUNCTUATION, "").trim() || null,
    };
  }
  if (
    notice.startsWith("Your ask ") &&
    notice.includes(" expired without an answer")
  ) {
    return { id: q.id, name, command: false, outcome: "expired", output: null };
  }
  return null;
}

// The ask a step made, when it was the agent asking the user through Zero (`zero run`, `ask`, `approve`), as the
// Mac's ConversationItem.ask: by its id in what the step printed, else by its words in the command, the first asked
// from when the step began. `own`: the task's own asks (not a provider approval's copy, a note or a message).
export function askOf(item: Item, own: Ask[]): Ask | null {
  const { kind } = item;
  if (kind.type !== "command" || !ZERO_RUN_ASK_APPROVE.test(kind.command)) {
    return null;
  }
  const id = ASK_ID_IN_TEXT.exec(kind.output)?.[1];
  const named = id
    ? own.find((a) => a.id === id || a.id.startsWith(`${id}@`))
    : undefined;
  if (named) {
    return named;
  }
  const since = (item.at ?? 0) - 5000;
  const made = own.filter(
    (a) =>
      Date.parse(a.createdAt ?? "") >= since &&
      kind.command.includes((a.kind === "run" ? a.command : null) ?? a.title)
  );
  return (
    made.sort(
      (a, b) => Date.parse(a.createdAt ?? "") - Date.parse(b.createdAt ?? "")
    )[0] ?? null
  );
}

// An answered ask's words: its option's, else the reply's (its files' paths left out), else "answered".
const answeredWords = (ask: Ask) =>
  (ask.choice === null || ask.choice === undefined
    ? null
    : ask.options[ask.choice]) ??
  (filesIn(ask.answer ?? "").text || "answered");

// What became of an ask, after " · " on its step's line: the Mac's words (AgentAskCard.answered), and "timed out".
export function askState(ask: Ask): { words: string; tone?: "red" | "orange" } {
  // Picked, its answer shows at once, while zerod holds it for the take-back time; a run picked to run is its card's.
  const picked = ask.state === "pending" && typeof ask.answer === "string";
  if (picked && declines(ask)) {
    return { words: "declined" };
  }
  if (
    ask.state === "waiting" ||
    (ask.state === "pending" && !(picked && ask.kind !== "run"))
  ) {
    return { words: "waiting on you" };
  }
  if (ask.state === "running") {
    return { words: "running" };
  }
  if (ask.state === "declined" || ask.state === "expired") {
    return { words: ask.state };
  }
  if (ask.kind !== "run") {
    return { words: answeredWords(ask) };
  }
  if (ask.status === "lost") {
    return { words: "lost", tone: "orange" };
  }
  if (ask.status === "stopped") {
    return { words: "stopped" };
  }
  if (ask.status === "timeout") {
    return { words: "timed out" };
  }
  return ask.exitCode
    ? { words: `ran, exited ${ask.exitCode}`, tone: "red" }
    : { words: "ran" };
}

// A command as its step's row says it (the Mac's CommandText.line): the line that says something. A leading
// `cd somewhere &&` is where, not what; a heredoc's first line is only its interpreter, so its body's first line goes
// with it.
const heredoc = /\s*<<-?\s*['"]?\w+['"]?/u;
export function commandLine(command: string) {
  const lines = command
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
  if (!lines.length) {
    return "";
  }
  const first = lines[0].replace(CD_PREFIX, "");
  if (!heredoc.test(first)) {
    return first;
  }
  const head = first.replace(heredoc, "");
  return lines.length > 1 ? `${head} · ${lines[1]}` : head;
}

// A given message as the conversation shows it, a row each: its parts, Zero's own split into its notices.
export const givenRows = (first: string, text: string): Part[] =>
  parts(first, text).flatMap((p) =>
    p.from === "zero"
      ? notices(p.text).map((n) => ({ from: "zero", text: n }))
      : [p]
  );

// A worker's report line (heard.rs) as its name and what it says after it, split at the earliest state named.
const states = [
  " is waiting on the user's answer",
  " is waiting on a background run",
  " is waiting:",
  " finished:",
  " failed:",
  " looks stuck:",
  " hit a usage limit",
  " is blocked:",
  " stopped: its process ended",
  " stopped without an answer",
];
export function worker(text: string): { name: string; says: string } | null {
  if (!text.startsWith("Worker ")) {
    return null;
  }
  const [line] = text.split("\n");
  const index = Math.min(
    ...states.map((s) => line.indexOf(s)).filter((i) => i >= 0)
  );
  return Number.isFinite(index)
    ? { name: line.slice(7, index), says: line.slice(index + 1) }
    : null;
}

// Zero's word that the task moved under a lead, or that a lead took a worker on (adopt.rs): what to say, the other
// task's name and id.
export function moved(
  text: string
): { says: string; name: string; id: string } | null {
  const named = (saying: string, task: string) => {
    const open = task.lastIndexOf(" (");
    return open < 0
      ? null
      : { says: saying, name: task.slice(0, open), id: task.slice(open + 2) };
  };
  const tookAt = text.indexOf(") took this task on: you're its worker now");
  if (tookAt >= 0) {
    return named("Moved under", text.slice(0, tookAt));
  }
  const under = text.indexOf(" moved this task under ");
  const end = text.indexOf("): you're its worker now");
  if (under >= 0 && end > under) {
    return named("Moved under", text.slice(under + 23, end));
  }
  const gave = text.indexOf(" gave you a worker: ");
  const sender =
    gave < 0
      ? -1
      : text.indexOf("). Its reports come to you from now on", gave);
  return sender < 0 ? null : named("Took on", text.slice(gave + 20, sender));
}

// A row of the conversation (the Mac's TimelineRow): a block, or turns Zero started that changed nothing for the user,
// folded into one.
export type Row =
  | { type: "block"; block: Block }
  | { type: "quiet"; id: string; blocks: Block[]; turns: number };
const idOf = (b: Block) => (b.type === "work" ? b.id : b.item.id);
const givenOf = (b: Block) =>
  b.type === "user" && b.item.kind.type === "user"
    ? from(b.item.kind.text)
    : null;
const says = (b: Block) =>
  b.type === "answer" &&
  b.item.kind.type === "agent" &&
  !!spoken(b.item.kind.text).trim();
const changes =
  /\bzero (?<command>run|ask|approve|issue)\b|\bzero_(?<tool>run|ask|approve|issue)\b|\[zero: asked/u;

// A turn a worker's report or an event started that asked the user nothing and set no issue row.
function quiet(turn: Block[]) {
  const given = turn[0] && givenOf(turn[0]);
  if (!given) {
    return false;
  }
  const own = givenRows(given.from, given.text);
  // The user's own answer to an ask, passed on by Zero, and a worker taken on: theirs to see, bare.
  if (
    own.some(
      (r) =>
        r.from === "zero" &&
        (askNotice(r.text) || r.text.includes(" gave you a worker: "))
    )
  ) {
    return false;
  }
  if (turn.some((b) => b.type === "work" && b.live)) {
    return false;
  }
  const items = turn
    .slice(1)
    .flatMap((b) => (b.type === "work" ? b.items : [b.item]));
  return !items.some((i) => {
    const k = i.kind;
    return k.type === "table" || changes.test(kindWords(k));
  });
}

// The words an item's change is read in: a command's, a tool's name, the agent's text; anything else, none.
function kindWords(k: Item["kind"]) {
  switch (k.type) {
    case "command":
      return k.command;
    case "tool":
      return k.name;
    case "agent":
      return k.text;
    default:
      return "";
  }
}

// Consecutive quiet turns fold together, so what changed for the user stands out. The last turn, being read, never
// folds; what the agent said to the user stays out, where it was, and the group ends before it.
export function rows(list: Block[]): Row[] {
  let turn: Block[] = [];
  const turns = [turn];
  for (const b of list) {
    if (b.type === "user" && turn.length) {
      turn = [];
      turns.push(turn);
    }
    turn.push(b);
  }
  const out: Row[] = [];
  let folded: Block[][] = [];
  const fold = () => {
    const shown = (t: Block[]) => {
      const given = givenOf(t[0]);
      return Math.max(
        1,
        (given ? givenRows(given.from, given.text) : []).length
      );
    };
    const count = folded.reduce((n, t) => n + shown(t), 0);
    const last = folded.at(-1)?.[0];
    // One turn, one notice alone: shown bare.
    if (count === 1 && folded.length === 1 && folded[0].length === 1) {
      out.push({ type: "block", block: folded[0][0] });
    }
    // Named by its last turn: older pages coming in above add turns at its start, and it stays the same row.
    else if (last) {
      out.push({
        type: "quiet",
        id: `quiet-${idOf(last)}`,
        blocks: folded.flat(),
        turns: count,
      });
    }
    folded = [];
  };
  turns.forEach((group, index) => {
    if (index < turns.length - 1 && quiet(group)) {
      const words = group.findIndex(says);
      if (words < 0) {
        folded.push(group);
        return;
      }
      folded.push(group.slice(0, words));
      fold();
      out.push(
        ...group.slice(words).map((block): Row => ({ type: "block", block }))
      );
      return;
    }
    fold();
    out.push(...group.map((block): Row => ({ type: "block", block })));
  });
  fold();
  return out;
}

// Who a quiet row's turns were from, as an event in the conversation (the Mac's QuietTurns.from). `names`: each
// sender's name ("Zero" for zero, "A task" for one unknown), in order.
export function quietWords(names: string[], turns: number, zeroOnly: boolean) {
  const each = [...new Set(names)];
  if (!each.length) {
    return turns === 1 ? "An update" : `${turns} updates`;
  }
  if (each.length === 1 && zeroOnly) {
    return turns === 1 ? "A note from Zero" : `${turns} notes from Zero`;
  }
  if (each.length === 1) {
    return `${each[0]} reported back${turns === 1 ? "" : ` ${turns} times`}`;
  }
  return `${turns} updates from ${each[0]} and ${each.length === 2 ? each[1] : "others"}`;
}

// What's wrong with a task, as zerod's `Conversation::attention` orders it (the Mac's `attention`, its trouble only):
// waiting on the user comes first, then a usage limit, a stall, a failure.
interface Troubled {
  approvals?: unknown[];
  failure?: { kind: string; message: string; again?: string } | null;
  items: Item[];
  stalled?: string | null;
  usage?: { limited: boolean; resetsAt?: number | null } | null;
}
export function trouble(c: Troubled): "limited" | "stuck" | "failed" | null {
  if (c.approvals?.length) {
    return null;
  }
  if (c.usage?.limited || c.failure?.kind === "limit") {
    return "limited";
  }
  if (c.stalled !== null && c.stalled !== undefined) {
    return "stuck";
  }
  return c.failure ? "failed" : null;
}

// The user's own last message, when its turn failed or a limit stopped it and nothing answered it since (the Mac's
// `unanswered`): its id, why, and what Zero does next. `time` says a moment as the page does.
export function unanswered(
  c: Troubled,
  time: (at: number) => string = (when) => stamp(when)
): { id: string; what: string; again?: string } | null {
  const why = trouble(c);
  if (why !== "failed" && why !== "limited") {
    return null;
  }
  for (const item of c.items.toReversed()) {
    const k = item.kind;
    if (k.type === "agent" && k.finalAnswer) {
      return null;
    }
    if (k.type !== "user" || from(k.text)) {
      continue;
    }
    if (why === "failed") {
      return {
        id: item.id,
        what: c.failure?.message ?? "the turn failed",
        again: c.failure?.again,
      };
    }
    // At a limit: when it resets, Zero carries it on a minute later (zerod's after_reset).
    const reset = c.usage?.resetsAt;
    return {
      id: item.id,
      what: "the usage limit is reached",
      again: reset
        ? `Zero carries it on once it resets, at ${time((reset + 60) * 1000)}.`
        : undefined,
    };
  }
  return null;
}

// Stuck or out of usage, said at the end of the work (the Mac's `health`): the callout's label and words.
export function health(
  c: Troubled,
  time: (at: number) => string = (when) => stamp(when)
): { label: string; text: string } | null {
  const why = trouble(c);
  if (why === "stuck") {
    return {
      label: "Stuck",
      text: c.stalled || "It has stopped making progress.",
    };
  }
  if (why !== "limited") {
    return null;
  }
  const reset = c.usage?.resetsAt;
  return {
    label: "Usage limit",
    text: `The provider's usage limit is reached.${reset ? ` Resets ${time(reset * 1000)}.` : ""}`,
  };
}

// A callout's label and words: a notice that names itself ("Blocked: the words") gives the label; the rest say Error.
export function labelled(text: string): [string, string] {
  const colon = text.indexOf(":");
  if (
    colon >= 0 &&
    colon <= 24 &&
    !text.slice(0, colon).includes("\n") &&
    text[colon + 1] === " "
  ) {
    return [text.slice(0, colon), text.slice(colon + 1).trim()];
  }
  return ["Error", text];
}

// The agent's own line on its advisor's advice ("Advisor: …"), folded into the call's step as `advisor-took` (the
// Mac's Advice.folded): the newer advisors' advice comes back encrypted, so what the agent took from it is all there
// is to show. Thinking may come between the step and the line, nothing else.
const MARK = "Advisor:";
export const isAdvisor = (name: string) =>
  name === "advisor" || name === "advisor-took";
export function advised(items: Item[]): Item[] {
  const out: Item[] = [];
  let waiting: number | null = null;
  for (let item of items) {
    const k = item.kind;
    if (k.type === "tool" && k.name === "advisor") {
      out.push(item);
      waiting = !k.detail && item.status === "done" ? out.length - 1 : null;
      continue;
    }
    if (k.type === "reasoning") {
      out.push(item);
      continue;
    }
    // Words not yet come, or none left once the line was taken away: nothing to show.
    if (k.type === "agent" && !k.text) {
      continue;
    }
    if (k.type === "agent" && waiting !== null) {
      let shown: Item | null;
      ({ item: shown, waiting } = afterAdvice(item, k, out, waiting));
      if (!shown) {
        continue;
      }
      item = shown;
    }
    waiting = null;
    out.push(item);
  }
  return out;
}

// The agent's words after an advisor's step (`out[waiting]`): its "Advisor:" line folded into the step, and what is
// left of the words to show (null for nothing), with the step still waiting while the line's first words arrive.
function afterAdvice(
  item: Item,
  k: Extract<Item["kind"], { type: "agent" }>,
  out: Item[],
  waiting: number
): { item: Item | null; waiting: number | null } {
  const words = k.text.trimStart();
  // Its first words still arriving: not shown as words, then taken away.
  if (words.length < MARK.length && MARK.startsWith(words)) {
    return { item: null, waiting };
  }
  if (!words.startsWith(MARK)) {
    return { item, waiting: null };
  }
  const [line] = words.split("\n");
  out[waiting] = {
    ...out[waiting],
    kind: {
      type: "tool",
      name: "advisor-took",
      detail: line.slice(MARK.length).trim(),
    },
  };
  const rest = words.slice(line.length).trim();
  return {
    item: rest ? { ...item, kind: { ...k, text: rest } } : null,
    waiting: null,
  };
}

// A command line's words as a shell reads them: quotes group, backslashes escape.
// ponytail: no $(…), globs or variables; a command using them shows as a command.
export function shellWords(line: string) {
  const words: string[] = [];
  let word = "";
  let quote = "";
  let escaped = false;
  let started = false;
  const endWord = () => {
    if (started) {
      words.push(word);
      word = "";
      started = false;
    }
  };
  for (const c of line.trim()) {
    if (escaped) {
      word += c;
      escaped = false;
    } else if (c === "\\" && quote !== "'") {
      escaped = true;
      started = true;
    } else if (c === quote) {
      // A character is never "": only a quote open ends here.
      quote = "";
    } else if (quote) {
      word += c;
    } else if (QUOTES.has(c)) {
      quote = c;
      started = true;
    } else if (BLANKS.has(c)) {
      endWord();
    } else {
      word += c;
      started = true;
    }
  }
  endWord();
  return words;
}
const QUOTES = new Set(['"', "'"]);
const BLANKS = new Set([" ", "\t", "\n"]);

// A `zero` command the agent ran, named for what it did (the Mac's AgentIcons.step); null for the rest (asks have
// their own line, lookups stay commands). Shown so only once it succeeded.
export interface ZeroStep {
  detail: string;
  did:
    | "spawn"
    | "send"
    | "note"
    | "issue"
    | "later"
    | "follow"
    | "watch"
    | "done"
    | "blocked";
  words: string;
}
// A command's arguments up to `--`: the words, and each `--flag` with the word after it ("" for none).
function parsedArgs(args: string[]) {
  const positional: string[] = [];
  const flags: Record<string, string | undefined> = {};
  for (let i = 0; i < args.length && args[i] !== "--"; i += 1) {
    if (!args[i].startsWith("--")) {
      positional.push(args[i]);
      continue;
    }
    const next = args[i + 1];
    const value =
      next === undefined || next.startsWith("--") ? undefined : next;
    flags[args[i].slice(2)] = value ?? "";
    if (value !== undefined) {
      i += 1;
    }
  }
  return { positional, flags };
}
export function zeroStep(command: string): ZeroStep | null {
  const words = shellWords(command);
  if (words.length < 2 || words[0] !== "zero") {
    return null;
  }
  const args = words.slice(2);
  const { positional, flags } = parsedArgs(args);
  const first = positional[0] ?? "";
  const short = (url: string) =>
    HTTPS_PULL_ISSUES.exec(url)
      ?.slice(1)
      .reduce((a, p, n) => a + (PULL_SEPARATORS[n] ?? "") + p, "") ?? url;
  switch (words[1]) {
    case "spawn":
      return {
        did: "spawn",
        words: "Started a worker",
        detail: flags.label ?? first,
      };
    case "send":
      return first ? { did: "send", words: "Wrote to", detail: first } : null;
    case "note":
      return { did: "note", words: "Noted", detail: first };
    case "issue":
      return positional.length >= 2
        ? {
            did: "issue",
            words: `${positional[0]} → ${positional[1]}`,
            detail: positional.slice(2).join(" "),
          }
        : null;
    case "later":
      return first === "save"
        ? {
            did: "later",
            words: "Saved for later",
            detail: positional.slice(1).join(" "),
          }
        : null;
    case "follow":
      return first
        ? { did: "follow", words: "Followed", detail: short(first) }
        : null;
    case "watch": {
      const dash = args.indexOf("--");
      if (dash >= 0) {
        return {
          did: "watch",
          words: "Watching",
          detail: args.slice(dash + 1).join(" "),
        };
      }
      return flags.file === undefined
        ? null
        : { did: "watch", words: "Watching", detail: flags.file };
    }
    case "done":
      return flags.ask === undefined
        ? { did: "done", words: "Done", detail: first }
        : null;
    case "blocked":
      return { did: "blocked", words: "Blocked", detail: first };
    default:
      return null;
  }
}

// A tool step's arguments by name, in the order written, each value as text (a nested value as compact JSON); and
// the web page it is about, the first argument that is a web link.
export function toolArgs(raw: string): { key: string; value: string }[] {
  try {
    const object = JSON.parse(raw);
    if (object && typeof object === "object" && !Array.isArray(object)) {
      return Object.entries(object).map(([key, v]) => ({
        key,
        value:
          typeof v === "string" || typeof v === "number"
            ? String(v)
            : JSON.stringify(v),
      }));
    }
  } catch {
    // Not JSON: shown as the text it is, below.
  }
  return raw ? [{ key: "", value: raw }] : [];
}
export const toolLink = (raw: string) =>
  toolArgs(raw).find((a) => a.key && HTTPS.test(a.value))?.value ?? null;

// A cell of a table an agent handed over (`zero table`), as the Mac draws it (TableCell): a risk column's grade with
// the gaps behind it, a state as the board's, a dash for nothing, or words.
export type Cell =
  | { type: "risk"; level: "low" | "medium" | "high"; gaps: string }
  | { type: "state"; state: string }
  | { type: "empty" }
  | { type: "text"; text: string };
const named: Record<string, string> = {
  "needs you": "needsYou",
  needsyou: "needsYou",
  blocked: "waiting",
  waiting: "waiting",
  "over to you": "handed",
  handed: "handed",
  trouble: "trouble",
  "in trouble": "trouble",
  failed: "trouble",
  stuck: "trouble",
  working: "working",
  done: "done",
  completed: "done",
  merged: "done",
  replied: "answered",
  answered: "answered",
  idle: "idle",
  offline: "offline",
};
export function tableCell(text: string, column: string): Cell {
  if (RISK.test(column)) {
    let rest = text.trim();
    const colon = rest.indexOf(":");
    if (colon >= 0 && RISK.test(rest.slice(0, colon))) {
      rest = rest.slice(colon + 1).trim();
    }
    const level = (["low", "medium", "high"] as const).find((l) =>
      rest.toLowerCase().startsWith(l)
    );
    if (level && !LEADING_LETTER.test(rest.slice(level.length))) {
      return {
        type: "risk",
        level,
        gaps: rest.slice(level.length).replace(/^[.,;:—– ]+|[.,;:—– ]+$/gu, ""),
      };
    }
  }
  const state = named[text.trim().toLowerCase()];
  if (state) {
    return { type: "state", state };
  }
  return ["", "-", "—", "–"].includes(text)
    ? { type: "empty" }
    : { type: "text", text };
}

// zerod's message to an agent about what it follows (following.rs `format`), read back for the conversation (the
// Mac's FollowEvents): each thing followed, under its line (`topic  —  title`, its link on the next), and its events,
// two spaces in, their words and link four.
export interface Followed {
  events: { summary: string; body: string; url?: string; mine: boolean }[];
  name: string;
  title: string;
  topic: string;
  url?: string;
}
const ECHO = " (you: possibly your own action echoing back)";
export function followed(text: string): Followed[] {
  const [head, ...lines] = text.split("\n");
  if (!head.includes(" on what you follow")) {
    return [];
  }
  const groups: Followed[] = [];
  for (const line of lines) {
    const words = line.trim();
    const group = groups.at(-1);
    const event = group?.events.at(-1);
    if (!words) {
      continue;
    }
    if (line.startsWith("    ")) {
      if (event) {
        addToEvent(event, words);
      }
    } else if (line.startsWith("  ")) {
      group?.events.push(followedEvent(words));
    } else if (group && !group.events.length && words.startsWith("http")) {
      group.url = words;
    } else {
      groups.push(followedGroup(words));
    }
  }
  return groups;
}
// An event's next line: its link, or more of its words.
function addToEvent(event: Followed["events"][number], words: string) {
  if (words.startsWith("http") && !words.includes(" ")) {
    event.url = words;
  } else {
    event.body += (event.body ? "\n" : "") + words;
  }
}
function followedEvent(words: string): Followed["events"][number] {
  const mine = words.endsWith(ECHO);
  return {
    summary: mine ? words.slice(0, -ECHO.length) : words,
    body: "",
    mine,
  };
}
function followedGroup(words: string): Followed {
  const [topic, ...title] = words.split("  —  ");
  const pieces = topic.split("/");
  // What it is, short: a pull request as `repo#123`, anything else by its last part.
  return {
    topic,
    name:
      pieces.length === 4 && pieces[0] === "github"
        ? `${pieces[2]}#${pieces[3]}`
        : (pieces.at(-1) ?? topic),
    title: title.join("  —  "),
    events: [],
  };
}

// Out of usage: the agents the task can carry on with, each a "Continue with <name>" button. Those that read Zero's
// record natively (Claude Code resumes it, Codex imports it), other than its own, that this machine can really start
// (`can`: lib/agents `startable`). None: no button, the callout keeps its words.
export const carryOns = (provider: string, can: string[]) =>
  ["claude", "codex"].filter((p) => p !== provider && can.includes(p));

// The height the page holds (its min-height, 0 for none) after what's docked over its end changed height (`was` to
// `now`, px). `held`: what it holds already; `natural`: its own height now, the new room in it. A card leaving or
// shrinking while the page is at its end: the page stays as tall as it was, so the words keep their place. One coming
// or growing fills what's held first, so they don't move up either; once the page outgrows it, nothing is held.
export function heldHeight(
  held: number,
  natural: number,
  was: number,
  now: number,
  pinned: boolean
) {
  const before = Math.max(held, natural + (was - now));
  const next = now < was && pinned ? before : held;
  return next > natural ? next : 0;
}

// While a turn is live and the page is at its end, the page never gets shorter: its lines while live (a step's line,
// "Thinking…") are taller than what they become, and the words above would come back down for a few frames. The
// height to hold: the tallest it reached. Kept after the turn (room the next rows fill), until it is given back.
export const liveFloor = (
  floor: number,
  height: number,
  live: boolean,
  pinned: boolean
) => (live && pinned ? Math.max(floor, height) : floor);

// A conversation's page holds a window of it (the rest read again as it scrolls there): past `most` turns held, only
// `keep` are kept, the newest (`end`) or the oldest, whole turns from a message of anyone's. Few messages but past
// `items` items (a lead's steps all night, under one folded line): `keepItems` kept, cut anywhere, but only while the
// side cut is `far` from the view: one in reach is read straight back, and cut again. The items kept, [from, to); null
// while there are few enough.
export const WINDOW = { most: 80, keep: 60, items: 3000, keepItems: 2000 };
export function kept(
  items: Item[],
  end: boolean,
  far: boolean,
  { most, keep, items: many, keepItems } = WINDOW
): [number, number] | null {
  const starts = items.flatMap((item, n) =>
    item.kind.type === "user" ? [n] : []
  );
  if (starts.length > most) {
    // More starts than `most` here, so the one `keep` from the end is there.
    return end ? [starts.at(-keep) ?? 0, items.length] : [0, starts[keep]];
  }
  if (items.length <= many || !far) {
    return null;
  }
  return end ? [items.length - keepItems, items.length] : [0, keepItems];
}
