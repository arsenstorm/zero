import { stamp, toolName } from "./timeline";

// A message as a quote, as the Mac's DraftBox.quote: each line after "> ", room after it for the reply.
export const quoted = (text: string) => `${text.split("\n").map((line) => `> ${line}`).join("\n")}\n\n`;

// The composer's send button: off with nothing to send or while sending; off with its reason as its name while the box
// is off (the link lost, another Mac away), however much the box holds, as the placeholder saying why is hidden then.
export function sendButton(o: { text: string; files: number; sending: boolean; queue: boolean; off?: string }) {
  if (o.off) return { disabled: true, label: o.off };
  return { disabled: (!o.text.trim() && !o.files) || o.sending, label: o.queue ? "Queue" : "Send" };
}

// A scratchpad's name from a message (ConversationView.save): its first line, 60 characters at most, a slash made
// one that names no folder, without Markdown's marks at its ends.
export function padTitle(text: string) {
  const first = (text.split("\n").find((line) => line.trim()) ?? "").slice(0, 60).replaceAll("/", "∕");
  return first.replace(/^[#>\s]+|[#>\s]+$/g, "") || "Saved";
}

// A message of the user's own that its CLI holds, written but not yet read by the model (zerod's `delivery`), and
// what it waits behind: the step running now, a command's item to stop (Delivery.swift `waiting`).
type Delivery = { written: number; received?: number; lost?: number };
type Step = { id: string; status: string; at?: number | null; kind: { type: string; command?: string; text?: string; name?: string; detail?: string; delivery?: Delivery } };
export type Held = { written: number; behind: string; command?: string; since?: number };

export function held(item: Step, items: Step[]): Held | null {
  const delivery = item.kind.type === "user" ? item.kind.delivery : undefined;
  if (!delivery || delivery.received != null || delivery.lost != null || item.kind.text?.startsWith("<!-- from: ")) return null;
  // An answer after it: the model has it, whether or not its CLI said so (zerod's fake agent never does).
  if (items.slice(items.findIndex((i) => i.id === item.id) + 1).some((i) => i.kind.type === "agent")) return null;
  const running = items.findLast((i) => i.status === "running" && i.kind.type !== "user");
  const since = running?.at ?? undefined;
  switch (running?.kind.type) {
    case "command": {
      const line = (running.kind.command ?? "").split("\n")[0];
      return { written: delivery.written, behind: `“${line.length > 48 ? `${line.slice(0, 47)}…` : line}”`, command: running.id, since };
    }
    case "tool":
      return { written: delivery.written, behind: toolName(running.kind.name ?? ""), since };
    case "fileChange":
      return { written: delivery.written, behind: "a file change", since };
    default:
      return { written: delivery.written, behind: "the model" };
  }
}

// Words given back to the box (a send refused, a queued message to edit, a quote): before what is typed there since.
export const givenBack = (words: string, typed: string) => (typed ? `${words}\n\n${typed}` : words);
// Their files with them: before those attached since, none twice.
export const keptWith = <T>(back: T[], now: T[]) => [...back, ...now.filter((a) => !back.includes(a))];

// What the box holds after a send that failed: `emptied`, whether the box had let the words go before it failed.
export const afterRefusal = (words: string, typed: string, emptied: boolean) => (emptied ? givenBack(words, typed) : typed);

// A task's words typed and not sent, kept in this browser by task (the Mac keeps each task's box as it was): its box
// starts from them after a switch to another task, a reload or a new deploy. Sent or cleared, nothing is kept.
type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;
const draftKey = (task: string) => `zero.draft.${task}`;
export const taskDraft = (task: string, store: Store | undefined = typeof localStorage === "undefined" ? undefined : localStorage) => ({
  get: () => store?.getItem(draftKey(task)) ?? "",
  set: (text: string) => {
    try {
      if (text) store?.setItem(draftKey(task), text);
      else store?.removeItem(draftKey(task));
    } catch {
      // Storage full or off (private mode): the box still holds the words while its page is open.
    }
  },
  // Its images attached and not yet sent, as the Mac keeps them: by the paths zerod kept them under.
  images: () => {
    try {
      const kept: unknown = JSON.parse(store?.getItem(`${draftKey(task)}.images`) ?? "[]");
      return Array.isArray(kept) ? kept.filter((p): p is string => typeof p === "string") : [];
    } catch {
      return [];
    }
  },
  setImages: (paths: string[]) => {
    try {
      if (paths.length) store?.setItem(`${draftKey(task)}.images`, JSON.stringify(paths));
      else store?.removeItem(`${draftKey(task)}.images`);
    } catch {
      // As above.
    }
  },
});

// What its CLI said of a message of the user's once the model had it, or never did (the Mac's DeliveryLine): the
// line's pieces by the message's id, a count of what the task wrote through Zero opening it (`item`: its step in the
// conversation; `pad`: a zero://pad link). Observations only, by time: never "read" or "answered".
export type Said = { text: string; item?: string; pad?: string };
const WRITES = ["zero_note", "zero_ask", "zero_issue"];
const PADS = ["scratchpad_write", "scratchpad_edit", "scratchpad_append", "scratchpad_create"];
// ponytail: a `zero` command after `cd x &&` isn't counted, as on the Mac.
function wrote(kind: Step["kind"]): string | null {
  if (kind.type === "command") return /^\s*zero\s+(note|ask|issue)(\s|$)/.exec(kind.command ?? "")?.[1] ?? null;
  if (kind.type !== "tool") return null;
  const name = kind.name ?? "";
  if (WRITES.some((w) => name.endsWith(w))) return name.split("_").pop() ?? null;
  return PADS.some((w) => name.endsWith(w)) ? "pad" : null;
}
function padOf(detail?: string) {
  try {
    const pad = JSON.parse(detail ?? "").pad;
    return typeof pad === "string" && pad ? (pad.startsWith("zero://pad/") ? pad : `zero://pad/${pad}`) : undefined;
  } catch {
    return undefined;
  }
}
export function delivered(items: Step[], now = Date.now()): Record<string, Said[]> {
  const lines: Record<string, Said[]> = {};
  const received: { id: string; at: number }[] = [];
  for (const item of items) {
    const delivery = item.kind.type === "user" && !item.kind.text?.startsWith("<!-- from: ") ? item.kind.delivery : undefined;
    if (delivery?.lost != null) lines[item.id] = [{ text: "The model never got this message" }];
    else if (delivery?.received != null) received.push({ id: item.id, at: delivery.received });
  }
  // What the agent did, by when zerod saw it, walked from the newest: each message, newest first, takes everything
  // after its time.
  const acts = items.filter((i) => i.at != null && i.kind.type !== "user").sort((a, b) => a.at! - b.at!);
  let index = acts.length - 1;
  let tools = 0;
  let firstWords: number | undefined;
  const counts: Record<string, number> = {};
  const opens: Record<string, Pick<Said, "item" | "pad">> = {};
  for (const message of received.sort((a, b) => b.at - a.at)) {
    for (; index >= 0 && acts[index].at! >= message.at; index--) {
      const act = acts[index];
      const type = act.kind.type;
      if (type === "agent") firstWords = act.at!;
      // Consulting the advisor is the CLI's own step, not a tool the agent called.
      else if (type === "command" || type === "fileChange" || (type === "tool" && !/^advisor(-took)?$/.test(act.kind.name ?? ""))) tools++;
      const kind = act.status === "done" ? wrote(act.kind) : null;
      if (!kind) continue;
      counts[kind] = (counts[kind] ?? 0) + 1;
      // Walked from the newest: the last set is the first since.
      const pad = kind === "pad" ? padOf(act.kind.detail) : undefined;
      opens[kind] = pad ? { pad } : { item: act.id };
    }
    const count = (n: number, one: string, kind?: string): Said | null => (n ? { text: `${n} ${one}${n === 1 ? "" : "s"}`, ...(kind ? opens[kind] : {}) } : null);
    const since = [
      count(tools, "tool call"), firstWords != null ? { text: `first words ${stamp(firstWords, now)}` } : null, count(counts.note ?? 0, "note", "note"),
      count(counts.ask ?? 0, "ask", "ask"), count(counts.pad ?? 0, "pad write", "pad"), count(counts.issue ?? 0, "issue row", "issue"),
    ].filter((p): p is Said => !!p);
    lines[message.id] = since.length ? [{ text: "Received · since then " }, ...since.flatMap((p, i) => (i ? [{ text: ", " }, p] : [p]))] : [{ text: "Received" }];
  }
  return lines;
}

// zerod's refusal to take a message off the queue because it is there no more (send.rs `unqueue`): it went to the
// agent already. Any other refusal is the user's to know.
export const sentOn = (e: unknown) => /queued/i.test(e instanceof Error ? e.message : String(e));
