import { from, parts, spoken } from "./timeline";
import type { Followed } from "./details";
import { type BoardRow, type Conversation, errorText, type Item, type Member, zero } from "./zero";

type Clipboard = { writeText: (text: string) => Promise<void> } | undefined;

// Text to the clipboard; where the browser has none (a page not served securely) or refuses it, `fail` says so: a
// Copy that copied nothing never passes for one that did.
export const copyWith = (clipboard: Clipboard, text: string, fail: (said: string) => void) =>
  (clipboard ? clipboard.writeText(text) : Promise.reject()).catch(() => fail("Zero couldn't copy that: this browser didn't let it use the clipboard."));

// Said by the Rail's dialog, as a menu's row is gone by then.
export const copy = (text: string) => copyWith(navigator.clipboard, text, zero.fail);

// What a task's Copy menu puts on the clipboard beyond its id, link and title (the Mac's TaskCopy): Markdown to paste
// elsewhere.

/** [title](link), its brackets escaped so the link holds. */
export const titleLink = (title: string, link: string) => `[${title.replaceAll("[", "\\[").replaceAll("]", "\\]")}](${link})`;

/** The latest answer, without Zero's ending line; null with none. */
export function lastAnswer(items: Item[]): string | null {
  const last = items.findLast((i) => i.kind.type === "agent" && i.kind.finalAnswer);
  return last?.kind.type === "agent" ? spoken(last.kind.text) : null;
}

const oneLine = (text: string) => text.trim().split(/\r?\n/)[0] ?? "";
// A message under its heading: the user's, or from whoever gave it, each part of a joined one under its own.
function message(text: string) {
  const given = from(text);
  if (!given) return `### You\n\n${text}`;
  return parts(given.from, given.text).map((p) => `### From ${p.from === "zero" ? "Zero" : p.from}\n\n${p.text}`).join("\n\n");
}

/** The whole conversation: the user's messages, the answers and Zero's notices, each under its heading; the steps
 *  between them folded to a line each. */
export function markdown(title: string, items: Item[]): string {
  const blocks = [`# ${title}`];
  let steps: string[] = [];
  const flush = () => {
    if (steps.length) blocks.push(steps.join("\n"));
    steps = [];
  };
  for (const item of items) {
    const k = item.kind;
    if (k.type === "user") {
      flush();
      blocks.push(message(k.text));
    } else if (k.type === "agent") {
      flush();
      const words = spoken(k.text);
      if (words) blocks.push(`### Agent\n\n${words}`);
    } else if (k.type === "notice") {
      flush();
      // Held for a paused task: shown as the message it will be, so copied as one.
      blocks.push(item.id.startsWith("held-") && !k.error && from(k.text) ? message(k.text) : `> ${oneLine(k.text)}`);
    } else if (k.type === "plan") steps.push("- Planned");
    else if (k.type === "command") steps.push(`- ${k.description ? oneLine(k.description) : `\`${oneLine(k.command)}\``}`);
    else if (k.type === "fileChange") steps.push(`- Edited ${k.changes.map((c) => c.path.split("/").pop()).join(", ")}`);
    else if (k.type === "tool") steps.push(`- ${k.name}${k.detail ? `: ${oneLine(k.detail)}` : ""}`);
    else if (k.type === "table") steps.push(`- Table: ${k.title}`);
  }
  flush();
  return blocks.join("\n\n");
}

/** What a prompt to carry the work on elsewhere is made of. `now`: where it stands, its agent's last note. `follows`:
 *  what it follows, a line each. `pending`: open asks, what it needs from the user, messages queued, issues not done. */
export type Brief = { title: string; folder: string; ticket?: string | null; now?: string | null; answer?: string | null; follows?: string[]; pending?: string[] };

/** A prompt that stands on its own: another agent, given only this, can carry on the work. */
export function prompt(brief: Brief): string {
  const facts = [...(brief.ticket ? [`- Ticket: ${brief.ticket}`] : []), `- Folder: ${brief.folder}`];
  const list = (lines: string[]) => lines.map((l) => `- ${l}`).join("\n");
  return [
    "Carry on with a task another agent started. What it is and where it got to are below; read the folder's current state before changing anything.",
    `# ${brief.title}\n\n${facts.join("\n")}`,
    ...(brief.now ? [`## Where it stands\n\n${brief.now}`] : []),
    ...(brief.pending?.length ? [`## Pending\n\n${list(brief.pending)}`] : []),
    ...(brief.follows?.length ? [`## Followed\n\n${list(brief.follows)}`] : []),
    ...(brief.answer ? [`## The last answer\n\n${brief.answer}`] : []),
  ].join("\n\n");
}

/** A task's conversation with every item, read for a copy and not kept: the page's own copy holds only what it has
 *  loaded, and a row's menu opens on tasks never opened. */
export async function whole(session: string): Promise<Conversation> {
  const read = async () => ((await zero.call("recent", { session })) as { conversation: Conversation; earlier?: number });
  const held = zero.state.conversations[session];
  const fresh = held ? null : await read();
  const start = held ?? fresh!.conversation;
  let items = start.items;
  for (let left = held ? (zero.state.earlier[session] ?? 0) : (fresh!.earlier ?? 0); left > 0 && items[0]; ) {
    const known = new Set(items.map((i) => i.id));
    const older = (((await zero.call("items", { session, before: items[0].id, limit: 200 })) as Item[]) ?? []).filter((i) => !known.has(i.id));
    if (!older.length) break;
    items = [...older, ...items];
    left -= older.length;
  }
  return { ...start, items };
}

/** A task as a prompt: its conversation and what it follows read now; `on`: its row, or a worker's on its lead's. */
export async function taskPrompt(session: string, title: string, on: BoardRow | Member | undefined, issues: BoardRow["issues"]): Promise<string> {
  const [conversation, follows] = await Promise.all([whole(session), zero.call("following", { session }) as Promise<Followed[] | null>]);
  return prompt({
    title,
    folder: conversation.cwd,
    ticket: conversation.ticket,
    now: on?.now,
    answer: lastAnswer(conversation.items),
    follows: (follows ?? []).map((f) => `${f.summary} (${f.topic})`),
    pending: [
      ...(on?.asks ?? []).map((a) => `Ask: ${a.title}`),
      ...(on?.needs ? [`Needs: ${on.needs}`] : []),
      ...(issues ?? []).filter((i) => i.state !== "done").map((i) => `${i.ticket} (${i.state}): ${i.text}`),
      ...(on?.queued ?? []).map((q) => `Queued message: ${q.text}`),
    ],
  });
}

/** Text that has to be read first, then copied; nothing to copy (`null`) or a failed read is said, never passed over. */
export const copyLater = (text: Promise<string | null>, none: string) =>
  text.then(
    (words) => (words ? copy(words) : zero.fail(none)),
    (e) => zero.fail(`Zero couldn't copy that: ${errorText(e)}`),
  );
