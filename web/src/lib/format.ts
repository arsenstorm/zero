// A pad's formatting keys (⌘ on a Mac, Ctrl elsewhere), as the Mac's: the pad's editor answers them, and
// Settings › Shortcuts lists this table.
import type { Chord, Shortcut } from "./keys";

export const formatting: (Shortcut & { chord: Chord })[] = [
  { does: "Bold", chord: { key: "b", mod: true } },
  { does: "Italic", chord: { key: "i", mod: true } },
  { does: "Code", chord: { key: "e", mod: true } },
  { does: "Link", chord: { key: "k", mod: true } },
  { does: "Strikethrough", chord: { key: "x", mod: true, shift: true } },
  { does: "Numbered list", chord: { code: "Digit7", mod: true, shift: true } },
  { does: "Bulleted list", chord: { code: "Digit8", mod: true, shift: true } },
  { does: "Checklist", chord: { code: "Digit9", mod: true, shift: true } },
  ...[1, 2, 3].map((n) => ({
    does: `Heading ${n}`,
    chord: { code: `Digit${n}`, mod: true, alt: true } as Chord,
  })),
];
