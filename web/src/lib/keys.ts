// The web app's keys in one table: each handler matches its own entry (`pressed`), and Settings › Shortcuts lists
// the table, so the page can't drift from what the keys do. ⌘ on a Mac, Ctrl elsewhere.

export type Chord = { key?: string; code?: string; mod?: true; shift?: true; alt?: true };
export type Shortcut = { does: string; chord?: Chord; label?: string };

export const mac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.userAgent);

type Pressed = { key: string; code: string; metaKey: boolean; ctrlKey: boolean; shiftKey: boolean; altKey: boolean };

// `code` for a digit with Shift or Option held: its key is then another character ("&", "¡").
export function pressed(e: Pressed, chord: Chord, isMac = mac) {
  const mod = isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
  const plain = !e.metaKey && !e.ctrlKey;
  const hit = chord.code ? e.code === chord.code : e.key.toLowerCase() === chord.key?.toLowerCase();
  return hit && (chord.mod ? mod : plain) && e.shiftKey === !!chord.shift && e.altKey === !!chord.alt;
}

export const keys = {
  sidebar: { does: "Show or hide the sidebar", chord: { key: "b", mod: true } },
  send: { does: "Send", chord: { key: "Enter" } },
  sendNow: { does: "Send now, while the agent works", chord: { key: "Enter", mod: true } },
  newLine: { does: "New line", chord: { key: "Enter", shift: true } },
  stop: { does: "Stop the agent", chord: { key: ".", mod: true } },
  rewind: { does: "Rewind to your last message", chord: { key: "Escape" }, label: "Esc Esc" },
  rewindMove: { does: "Rewind: the message before or after", label: "↑ ↓" },
  rewindGo: { does: "Rewind: go back to the picked message", chord: { key: "Enter" } },
  rewindCancel: { does: "Rewind: cancel", chord: { key: "Escape" } },
  pick: { does: "Pick an answer in an ask", label: "1–9" },
  saveLater: { does: "Save for later, in its dialog", chord: { key: "Enter", mod: true } },
} satisfies Record<string, Shortcut>;

const names: Record<string, [string, string]> = {
  enter: ["↩", "Enter"],
  escape: ["Esc", "Esc"],
  arrowup: ["↑", "↑"],
  arrowdown: ["↓", "↓"],
};

// A chord's keys as the platform writes them: ⌘⇧X on a Mac, Ctrl+Shift+X elsewhere.
export function chordKeys(chord: Chord, isMac = mac): string[] {
  const base = chord.code ? chord.code.replace(/^(Digit|Key)/, "") : chord.key!;
  const name = names[base.toLowerCase()]?.[isMac ? 0 : 1] ?? base.toUpperCase();
  const held = [chord.mod && (isMac ? "⌘" : "Ctrl"), chord.alt && (isMac ? "⌥" : "Alt"), chord.shift && (isMac ? "⇧" : "Shift")];
  return [...held.filter((k): k is string => !!k), name];
}

export const shortcutKeys = (s: Shortcut, isMac = mac) => (s.label ? s.label.split(" ") : chordKeys(s.chord!, isMac));
