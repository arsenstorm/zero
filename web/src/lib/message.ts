import { toolName } from "./words";

const QUEUED = /queued/iu;

// A message as a quote, as the Mac's DraftBox.quote: each line after "> ", room after it for the reply.
export const quoted = (text: string) =>
  `${text
    .split("\n")
    .map((line) => `> ${line}`)
    .join("\n")}\n\n`;

// The composer's send button: off with nothing to send or while sending; off with its reason as its name while the box
// is off (the link lost, another Mac away), however much the box holds, as the placeholder saying why is hidden then.
export function sendButton(o: {
  text: string;
  files: number;
  sending: boolean;
  queue: boolean;
  off?: string;
}) {
  if (o.off) {
    return { disabled: true, label: o.off };
  }
  return {
    disabled: !(o.text.trim() || o.files) || o.sending,
    label: o.queue ? "Queue" : "Send",
  };
}

// A scratchpad's name from a message (ConversationView.save): its first line, 60 characters at most, a slash made
// one that names no folder, without Markdown's marks at its ends.
export function padTitle(text: string) {
  const first = (text.split("\n").find((line) => line.trim()) ?? "")
    .slice(0, 60)
    .replaceAll("/", "∕");
  return first.replace(/^[#>\s]+|[#>\s]+$/gu, "") || "Saved";
}

// A message of the user's own that its CLI holds, written but not yet read by the model (zerod's `delivery`), and
// what it waits behind: the step running now, a command's item to stop (Delivery.swift `waiting`).
interface Delivery {
  lost?: number;
  received?: number;
  written: number;
}
interface Step {
  at?: number | null;
  id: string;
  kind: {
    type: string;
    command?: string;
    text?: string;
    name?: string;
    detail?: string;
    delivery?: Delivery;
  };
  status: string;
}
export interface Held {
  behind: string;
  command?: string;
  since?: number;
  written: number;
}

export function held(item: Step, items: Step[]): Held | null {
  const delivery = item.kind.type === "user" ? item.kind.delivery : undefined;
  if (
    !delivery ||
    (delivery.received !== null && delivery.received !== undefined) ||
    (delivery.lost !== null && delivery.lost !== undefined) ||
    item.kind.text?.startsWith("<!-- from: ")
  ) {
    return null;
  }
  // An answer after it: the model has it, whether or not its CLI said so (zerod's fake agent never does).
  if (
    items
      .slice(items.findIndex((i) => i.id === item.id) + 1)
      .some((i) => i.kind.type === "agent")
  ) {
    return null;
  }
  const running = items.findLast(
    (i) => i.status === "running" && i.kind.type !== "user"
  );
  const since = running?.at ?? undefined;
  switch (running?.kind.type) {
    case "command": {
      const [line] = (running.kind.command ?? "").split("\n");
      return {
        written: delivery.written,
        behind: `“${line.length > 48 ? `${line.slice(0, 47)}…` : line}”`,
        command: running.id,
        since,
      };
    }
    case "tool":
      return {
        written: delivery.written,
        behind: toolName(running.kind.name ?? ""),
        since,
      };
    case "fileChange":
      return { written: delivery.written, behind: "a file change", since };
    default:
      return { written: delivery.written, behind: "the model" };
  }
}

// Words given back to the box (a send refused, a queued message to edit, a quote): before what is typed there since.
export const givenBack = (words: string, typed: string) =>
  typed ? `${words}\n\n${typed}` : words;
// Their files with them: before those attached since, none twice.
export const keptWith = <T>(back: T[], now: T[]) => [
  ...back,
  ...now.filter((a) => !back.includes(a)),
];

// What the box holds after a send that failed: `emptied`, whether the box had let the words go before it failed.
export const afterRefusal = (words: string, typed: string, emptied: boolean) =>
  emptied ? givenBack(words, typed) : typed;

// A task's words typed and not sent, kept in this browser by task (the Mac keeps each task's box as it was): its box
// starts from them after a switch to another task, a reload or a new deploy. Sent or cleared, nothing is kept.
type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;
const draftKey = (task: string) => `zero.draft.${task}`;
export const taskDraft = (
  task: string,
  store: Store | undefined = typeof localStorage === "undefined"
    ? undefined
    : localStorage
) => ({
  get: () => store?.getItem(draftKey(task)) ?? "",
  set: (text: string) => {
    try {
      if (text) {
        store?.setItem(draftKey(task), text);
      } else {
        store?.removeItem(draftKey(task));
      }
    } catch {
      // Storage full or off (private mode): the box still holds the words while its page is open.
    }
  },
  // Its images attached and not yet sent, as the Mac keeps them: by the paths zerod kept them under.
  images: () => {
    try {
      const kept: unknown = JSON.parse(
        store?.getItem(`${draftKey(task)}.images`) ?? "[]"
      );
      return Array.isArray(kept)
        ? kept.filter((p): p is string => typeof p === "string")
        : [];
    } catch {
      return [];
    }
  },
  setImages: (paths: string[]) => {
    try {
      if (paths.length) {
        store?.setItem(`${draftKey(task)}.images`, JSON.stringify(paths));
      } else {
        store?.removeItem(`${draftKey(task)}.images`);
      }
    } catch {
      // As above.
    }
  },
});

// What a message of the user's says under it beyond its time: only a fault, never the normal case (the user,
// 2026-12-04: "i only want to see timestamp + the three button choices"; no "Received", no "since then"). The fault
// kept: the model never got it.
export interface Said {
  item?: string;
  pad?: string;
  text: string;
}
export function delivered(items: Step[]): Record<string, Said[]> {
  const lines: Record<string, Said[]> = {};
  for (const item of items) {
    const delivery =
      item.kind.type === "user" && !item.kind.text?.startsWith("<!-- from: ")
        ? item.kind.delivery
        : undefined;
    if (delivery?.lost !== null && delivery?.lost !== undefined) {
      lines[item.id] = [{ text: "The model never got this message" }];
    }
  }
  return lines;
}

// zerod's refusal to take a message off the queue because it is there no more (send.rs `unqueue`): it went to the
// agent already. Any other refusal is the user's to know.
export const sentOn = (e: unknown) =>
  QUEUED.test(e instanceof Error ? e.message : String(e));

// What Send does on a paused task, kept in this browser (the Mac's PausedSend): ask each time, resume it (the message
// after what came meanwhile), or queue the message for Resume. "Don't ask again" sets it; Settings › General changes it.
export type PausedSend = "ask" | "resume" | "queue";
const PAUSED_KEY = "zero.pausedSend";
export const pausedSend = (): PausedSend => {
  const kept =
    typeof localStorage === "undefined"
      ? null
      : localStorage.getItem(PAUSED_KEY);
  return kept === "resume" || kept === "queue" ? kept : "ask";
};
export function setPausedSend(choice: PausedSend) {
  if (choice === "ask") {
    localStorage.removeItem(PAUSED_KEY);
  } else {
    localStorage.setItem(PAUSED_KEY, choice);
  }
}
export const pausedSends: [string, PausedSend][] = [
  ["Ask", "ask"],
  ["Resume and send", "resume"],
  ["Queue message", "queue"],
];
// The box's placeholder on a paused task: what sending does (the strip above names the state).
export const pausedPlaceholder: Record<PausedSend, string> = {
  ask: "Send to resume it, or queue your message",
  resume: "Sending resumes it",
  queue: "Your message waits until you resume",
};
