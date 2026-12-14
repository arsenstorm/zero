import { askTitle } from "./linear-write";
import type { AskNotice } from "./timeline";
import { from } from "./words";
import type { Ask, Item } from "./zero";

// An answer from the click to zerod's message about it: the ask as zerod stages it (inbox.rs `stage`), and the line
// that message will draw in the conversation (timeline.ts askNotice), so both show before zerod's word comes.
// Not timeline.ts: the store loads with the first screen, timeline.ts with a task's page.

const LABEL_END = /[….\s]+$/u;
const ASKED_ID = /\byour (?:ask|command) (?<id>\S+) \(/gu;

// What zerod stores as the answer (inbox.rs choose, answer, reply): an option's words, "label: text" for an option
// that asks for words, a reply's words.
export function staged(
  ask: Ask,
  option: number | null,
  text?: string
): Pick<Ask, "answer" | "choice"> {
  if (option === null) {
    return { answer: text ?? "", choice: null };
  }
  const label = ask.options[option] ?? "";
  if (text === undefined) {
    return { answer: label, choice: option };
  }
  const words = text.trim();
  const short = label.replace(LABEL_END, "");
  return { answer: words ? `${short}: ${words}` : short, choice: option };
}

// Whether that answer turns the ask down (inbox.rs `declines`; a reply to a run is its reason not to).
export function declines(ask: Pick<Ask, "kind" | "options" | "choice">) {
  const index = ask.choice;
  if (index === null || index === undefined) {
    return ask.kind === "run";
  }
  const option = ask.options[index] ?? "";
  if (ask.kind === "permission") {
    return option.startsWith("Deny");
  }
  return (ask.kind === "run" || ask.kind === "approve") && index >= 1;
}

// The line zerod's message on a staged answer will draw; null for a run that runs (its card stays until it ends).
export function stagedNotice(ask: Ask): AskNotice | null {
  const no = declines(ask);
  if (ask.kind === "run") {
    if (!no) {
      return null;
    }
    return {
      id: ask.id,
      name: (ask.command ?? ask.title).split("\n")[0],
      command: true,
      outcome: "declined",
      output: ask.answer || null,
    };
  }
  const name = askTitle(ask) || "Ask";
  // Turned down, the answer is its reason, under the line.
  if (no) {
    return {
      id: ask.id,
      name,
      command: false,
      outcome: "declined",
      output: ask.answer || null,
    };
  }
  const [first, ...more] = (ask.answer ?? "").split("\n");
  return {
    id: ask.id,
    name,
    command: false,
    outcome: first,
    output: more.join("\n").trim() || null,
  };
}

// The asks Zero's messages among these items are about (each opens "… your ask ID (" or "… your command ID (").
export function noticed(items: Item[]): Set<string> {
  const ids = new Set<string>();
  for (const item of items) {
    const given = item.kind.type === "user" ? from(item.kind.text) : null;
    if (given?.from === "zero") {
      for (const match of given.text.matchAll(ASKED_ID)) {
        ids.add(match[1]);
      }
    }
  }
  return ids;
}

// The answers still on their way once these items are in: one goes when Zero's message names its ask. Another Mac's
// ask is listed here as "<id>@<that Mac>", and named in its message by its own id.
export function onTheirWay(answers: string[], items: Item[]): string[] {
  const said = noticed(items);
  return answers.filter((id) => !said.has(id.split("@")[0]));
}
