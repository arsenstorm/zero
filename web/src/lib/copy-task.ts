// What a task's Copy menu reads its conversation for (the last answer, the whole of it as Markdown, the task as a
// prompt): loaded when one is picked, not with the first screen.

import type { Followed } from "./details";
import { from, parts, spoken } from "./words";
import {
  type BoardRow,
  type Conversation,
  type Item,
  type Member,
  zero,
} from "./zero";

const LINE_BREAK = /\r?\n/u;

/** The latest answer, without Zero's ending line; null with none. */
export function lastAnswer(items: Item[]): string | null {
  const last = items.findLast(
    (i) => i.kind.type === "agent" && i.kind.finalAnswer
  );
  return last?.kind.type === "agent" ? spoken(last.kind.text) : null;
}

const oneLine = (text: string) => text.trim().split(LINE_BREAK)[0] ?? "";
// A message under its heading: the user's, or from whoever gave it, each part of a joined one under its own.
function message(text: string) {
  const given = from(text);
  if (!given) {
    return `### You\n\n${text}`;
  }
  return parts(given.from, given.text)
    .map((p) => `### From ${p.from === "zero" ? "Zero" : p.from}\n\n${p.text}`)
    .join("\n\n");
}

// A message, an answer or a notice under its heading (none for an answer with no words); null for the rest.
function headed(item: Item): string[] | null {
  const k = item.kind;
  if (k.type === "user") {
    return [message(k.text)];
  }
  if (k.type === "agent") {
    const words = spoken(k.text);
    return words ? [`### Agent\n\n${words}`] : [];
  }
  if (k.type !== "notice") {
    return null;
  }
  // Held for a paused task: shown as the message it will be, so copied as one.
  return [
    item.id.startsWith("held-") && !k.error && from(k.text)
      ? message(k.text)
      : `> ${oneLine(k.text)}`,
  ];
}

// A step folded to its line; null for what isn't a step.
function stepLine(k: Item["kind"]): string | null {
  switch (k.type) {
    case "plan":
      return "- Planned";
    case "command":
      return `- ${k.description ? oneLine(k.description) : `\`${oneLine(k.command)}\``}`;
    case "fileChange":
      return `- Edited ${k.changes.map((c) => c.path.split("/").pop()).join(", ")}`;
    case "tool":
      return `- ${k.name}${k.detail ? `: ${oneLine(k.detail)}` : ""}`;
    case "table":
      return `- Table: ${k.title}`;
    default:
      return null;
  }
}

/** The whole conversation: the user's messages, the answers and Zero's notices, each under its heading; the steps
 *  between them folded to a line each. */
export function markdown(title: string, items: Item[]): string {
  const blocks = [`# ${title}`];
  let steps: string[] = [];
  const flush = () => {
    if (steps.length) {
      blocks.push(steps.join("\n"));
    }
    steps = [];
  };
  for (const item of items) {
    const step = stepLine(item.kind);
    if (step) {
      steps.push(step);
      continue;
    }
    const own = headed(item);
    if (own) {
      flush();
      blocks.push(...own);
    }
  }
  flush();
  return blocks.join("\n\n");
}

/** What a prompt to carry the work on elsewhere is made of. `now`: where it stands, its agent's last note. `follows`:
 *  what it follows, a line each. `pending`: open asks, what it needs from the user, messages queued, issues not done. */
export interface Brief {
  title: string;
  folder: string;
  ticket?: string | null;
  branch?: string | null;
  now?: string | null;
  answer?: string | null;
  follows?: string[];
  pending?: string[];
}

/** A prompt that stands on its own: another agent, given only this, can carry on the work. */
export function prompt(brief: Brief): string {
  const facts = [
    ...(brief.ticket ? [`- Ticket: ${brief.ticket}`] : []),
    `- Folder: ${brief.folder}`,
    ...(brief.branch ? [`- Branch: ${brief.branch}`] : []),
  ];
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
  const read = async () =>
    (await zero.call("recent", { session })) as {
      conversation: Conversation;
      earlier?: number;
    };
  // Held as a window, it lacks the newest: read afresh.
  const held = zero.state.newer[session]
    ? undefined
    : zero.state.conversations[session];
  const { conversation: start, earlier } = held
    ? { conversation: held, earlier: zero.state.earlier[session] }
    : await read();
  // Each page of older items is read before the first item it has: one after another.
  const readOlder = async (items: Item[], left: number): Promise<Item[]> => {
    if (left <= 0 || !items[0]) {
      return items;
    }
    const known = new Set(items.map((i) => i.id));
    const older = (
      ((await zero.call("items", {
        session,
        before: items[0].id,
        limit: 200,
      })) as Item[] | undefined) ?? []
    ).filter((i) => !known.has(i.id));
    return older.length
      ? readOlder([...older, ...items], left - older.length)
      : items;
  };
  return { ...start, items: await readOlder(start.items, earlier ?? 0) };
}

/** A task as a prompt: its conversation and what it follows read now; `on`: its row, or a worker's on its lead's. */
export async function taskPrompt(
  session: string,
  title: string,
  on: BoardRow | Member | undefined,
  issues: BoardRow["issues"]
): Promise<string> {
  const [conversation, follows, branch] = await Promise.all([
    whole(session),
    zero.call("following", { session }) as Promise<Followed[] | null>,
    zero.branchNow(session),
  ]);
  return prompt({
    title,
    folder: conversation.cwd,
    ticket: conversation.ticket,
    branch,
    now: on?.now,
    answer: lastAnswer(conversation.items),
    follows: (follows ?? []).map((f) => `${f.summary} (${f.topic})`),
    pending: [
      ...(on?.asks ?? []).map((a) => `Ask: ${a.title}`),
      ...(on?.needs ? [`Needs: ${on.needs}`] : []),
      ...(issues ?? [])
        .filter((i) => i.state !== "done")
        .map((i) => `${i.ticket} (${i.state}): ${i.text}`),
      ...(on?.queued ?? []).map((q) => `Queued message: ${q.text}`),
    ],
  });
}
