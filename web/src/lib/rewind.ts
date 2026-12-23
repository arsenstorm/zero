import { askNotice, givenRows } from "./timeline";
import { from } from "./words";
import type { Item } from "./zero";

// Going back to a message of yours (zerod rewind.rs, the Mac's Rewind.swift): what goes, how far, and the way back.
export interface RewindPreview {
  changes?: { path: string; insertions: number; deletions: number }[];
  deletions?: number;
  files?: number;
  insertions?: number;
  messages?: number;
  snapshot: boolean;
}
// A message gone back to: its words and images; branched, the new task; with the folder restored, `undo`.
export interface Rewound {
  images: string[];
  session?: string;
  text: string;
  undo?: string | null;
}

export type Choice = "both" | "conversation" | "files";
const CHOICES: { id: Choice; name: string }[] = [
  { id: "both", name: "Conversation and files" },
  { id: "conversation", name: "Conversation only" },
  { id: "files", name: "Files only" },
];
export const goesBack = {
  conversation: (c: Choice) => c !== "files",
  files: (c: Choice) => c !== "conversation",
};

// Without the folder kept, only the conversation.
export const choicesOf = (preview: RewindPreview | null) =>
  !preview || preview.snapshot
    ? CHOICES
    : CHOICES.filter((c) => c.id === "conversation");
export const firstChoice = (preview: RewindPreview | null): Choice =>
  preview?.snapshot ? "both" : "conversation";

export const ready = (
  preview: RewindPreview | null,
  choice: Choice,
  busy: boolean,
  working: boolean
) =>
  !!preview &&
  !busy &&
  !working &&
  (preview.snapshot || !goesBack.files(choice));

// What it would do, for the choice made: the messages that go, then the files. `files` set: a list that opens.
export function summary(
  preview: RewindPreview,
  choice: Choice
): { messages: string; files: string; list: boolean } {
  const n = preview.messages ?? 1;
  const messages = goesBack.conversation(choice)
    ? `${n} message${n === 1 ? "" : "s"} go`
    : "The conversation stays";
  const changes = preview.snapshot ? (preview.changes ?? []) : [];
  if (!preview.snapshot) {
    return {
      messages,
      files: "Zero didn't keep the files for this message",
      list: false,
    };
  }
  if (!goesBack.files(choice)) {
    return { messages, files: "Files stay", list: false };
  }
  if (!changes.length) {
    return { messages, files: "No files changed since", list: false };
  }
  const f = preview.files ?? changes.length;
  return {
    messages,
    files: `${f} file${f === 1 ? "" : "s"} go back`,
    list: true,
  };
}

// Your messages, oldest first: what a rewind goes back to (a worker's report or Zero's word isn't yours).
export const yours = (items: Item[]) =>
  items.filter((i) => i.kind.type === "user" && !from(i.kind.text));

// What a rewind may go back to: your messages, and Zero's word carrying your answer to an ask (a turn it started may
// fail for good; going back to before it is the way out). Never another `from:` message: quiet() may fold those away.
export const rewindable = (items: Item[]) =>
  items.filter((i) => {
    if (i.kind.type !== "user") {
      return false;
    }
    const given = from(i.kind.text);
    return (
      !given ||
      (given.from === "zero" &&
        givenRows(given.from, given.text).some(
          (r) => r.from === "zero" && askNotice(r.text)
        ))
    );
  });

// A reply's Rewind to here: back to your next message after it, so the reply stays and all after it goes. None after
// it (or not loaded): none.
export const nextMine = (items: Item[], id: string) => {
  const at = items.findIndex((i) => i.id === id);
  return at < 0 ? undefined : rewindable(items.slice(at + 1))[0]?.id;
};

// A branch's words and images, for its composer when its page opens (the Mac's pendingDrafts).
export const branched = new Map<string, { text: string; images: string[] }>();
