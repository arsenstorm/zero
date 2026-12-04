import { must } from "./must";

const DIGIT = /^Digit(?<digit>[1-9])$/u;
const DIGIT_KEY = /^(?<kind>Digit|Key)/u;

// The web app's keys in one table: each handler matches its own entry (`pressed`), and Settings › Shortcuts lists
// the table, so the page can't drift from what the keys do. ⌘ on a Mac, Ctrl elsewhere.

// shift "any": the key is the same with Shift or without (a "." that needs Shift on some layouts).
export interface Chord {
  key?: string;
  code?: string;
  mod?: true;
  shift?: true | "any";
  alt?: true;
}
export interface Shortcut {
  does: string;
  chord?: Chord;
  label?: string;
}

export const mac =
  typeof navigator !== "undefined" &&
  /Mac|iPhone|iPad/u.test(navigator.userAgent);

interface Pressed {
  key: string;
  code: string;
  metaKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

// `code` for a digit with Shift or Option held: its key is then another character ("&", "¡").
export function pressed(e: Pressed, chord: Chord, isMac = mac) {
  const mod = isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
  const plain = !(e.metaKey || e.ctrlKey);
  const hit = chord.code
    ? e.code === chord.code
    : e.key.toLowerCase() === chord.key?.toLowerCase();
  return (
    hit &&
    (chord.mod ? mod : plain) &&
    (chord.shift === "any" || e.shiftKey === !!chord.shift) &&
    e.altKey === !!chord.alt
  );
}

export const keys = {
  sidebar: { does: "Show or hide the sidebar", chord: { key: "b", mod: true } },
  send: { does: "Send", chord: { key: "Enter" } },
  sendNow: {
    does: "Send now, while the agent works",
    chord: { key: "Enter", mod: true },
  },
  newLine: { does: "New line", chord: { key: "Enter", shift: true } },
  stop: {
    does: "Stop the agent",
    chord: { key: ".", mod: true, shift: "any" },
  },
  rewind: {
    does: "Rewind to your last message",
    chord: { key: "Escape" },
    label: "Esc Esc",
  },
  rewindBefore: {
    does: "Rewind: the message before",
    chord: { key: "ArrowUp" },
  },
  rewindAfter: {
    does: "Rewind: the message after",
    chord: { key: "ArrowDown" },
  },
  rewindGo: {
    does: "Rewind: go back to the picked message",
    chord: { key: "Enter" },
  },
  rewindCancel: { does: "Rewind: cancel", chord: { key: "Escape" } },
  pick: { does: "Pick an answer in an ask", label: "1–9" },
  takeBack: {
    does: "Take back your last answer, within Settings › Inbox's time",
    chord: { key: "Escape" },
  },
  closePane: { does: "Close the side panel", chord: { key: "Escape" } },
  // Never a plain letter: every letter types into the composer (lib/typing.ts). The Mac app has no key for these;
  // ⌥ with an arrow types no character on any layout.
  nextTask: {
    does: "Next task in the list",
    chord: { key: "ArrowDown", alt: true },
  },
  previousTask: {
    does: "Previous task in the list",
    chord: { key: "ArrowUp", alt: true },
  },
  // On a Mac only, as the Mac app's: elsewhere Alt with a digit is the browser's own (its tabs).
  workspace: {
    does: "Show a workspace, by its place in the rail (on a Mac)",
    label: "⌥ 1–9",
  },
  searchBefore: {
    does: "Settings search: the result before",
    chord: { key: "ArrowUp" },
  },
  searchAfter: {
    does: "Settings search: the result after",
    chord: { key: "ArrowDown" },
  },
  searchOpen: {
    does: "Settings search: open the picked result",
    chord: { key: "Enter" },
  },
  saveLater: {
    does: "Save for later, in its dialog",
    chord: { key: "Enter", mod: true },
  },
} satisfies Record<string, Shortcut>;

// The workspace ⌥1 to ⌥9 shows (keys.workspace), from 0, or null: Option alone held, the digit by its key's place, as
// with Option it types another character ("¡"). Never in a field (`typing`): there the key types that character (a
// German keyboard's [ ] | { } are ⌥5 to ⌥9).
export function workspaceDigit(e: Pressed, typing = false): number | null {
  const digit = DIGIT.exec(e.code);
  return digit && !typing && e.altKey && !(e.metaKey || e.ctrlKey || e.shiftKey)
    ? Number(digit[1]) - 1
    : null;
}

// The answer 1 to 9 picks (keys.pick), or null: no ⌘, Ctrl or Option held.
export function pickedDigit(e: Pressed): number | null {
  if (e.metaKey || e.ctrlKey || e.altKey) {
    return null;
  }
  const n = Number(e.key);
  return n >= 1 && n <= 9 ? n : null;
}

const names: Record<string, [string, string]> = {
  enter: ["↩", "Enter"],
  escape: ["Esc", "Esc"],
  arrowup: ["↑", "↑"],
  arrowdown: ["↓", "↓"],
};

// A chord's keys as the platform writes them: ⌘⇧X on a Mac, Ctrl+Shift+X elsewhere.
export function chordKeys(chord: Chord, isMac = mac): string[] {
  const base = chord.code
    ? chord.code.replace(DIGIT_KEY, "")
    : must(chord.key, "A chord's key or code");
  const name = names[base.toLowerCase()]?.[isMac ? 0 : 1] ?? base.toUpperCase();
  const held = [
    chord.mod && (isMac ? "⌘" : "Ctrl"),
    chord.alt && (isMac ? "⌥" : "Alt"),
    chord.shift === true && (isMac ? "⇧" : "Shift"),
  ];
  return [...held.filter((k): k is string => !!k), name];
}

export const shortcutKeys = (s: Shortcut, isMac = mac) =>
  s.label
    ? s.label.split(" ")
    : chordKeys(must(s.chord, `The chord of "${s.does}"`), isMac);

// Whether a card's first control takes the focus an answer from the keyboard left behind (AskCard's carry). Never
// one that approves: a second Enter would allow what nobody read. That is a provider's approval (a command, a file
// change: it has `choices`), a run waiting for its answer, an MCP server's ask, and an ask answered only on this
// machine (its first row is Allow). A run running or ran still gives it to its Stop and Close.
export const carriesFocus = (
  card:
    | { kind: string; state: string; mcp?: unknown; onThisMachine?: boolean }
    | { choices: unknown }
) =>
  !(
    "choices" in card ||
    card.mcp ||
    card.onThisMachine ||
    (card.kind === "run" && card.state === "waiting")
  );
