import type { PadSummary } from "./pads";

const WHITESPACE = /\s+/u;
const TRAILING_SPACE = /\s$/u;
const LEADING_SPACE = /^\s/u;

// What the composer's Add puts in a message (the Mac's AddMenu): a path in the task's folder as the agent reads it
// (`@path`, quoted when it has a space), a scratchpad as its link.
export const mentionOf = (path: string) =>
  path.includes(" ") ? `"${path}"` : `@${path}`;
export const padLink = (pad: PadSummary) => `[${pad.title}](${pad.link})`;

// Pads matching every word on title and folder, the latest changed first.
export function findPads(pads: PadSummary[], query: string) {
  const words = query.toLowerCase().split(WHITESPACE).filter(Boolean);
  return pads
    .filter((p) =>
      words.every((w) => `${p.title} ${p.folder}`.toLowerCase().includes(w))
    )
    .sort((a, b) => b.updated - a.updated);
}

// Words put in at the caret (over a selection), a space either side where they'd touch other words; the caret after.
export function insertAt(
  text: string,
  start: number,
  end: number,
  words: string
) {
  const before = text.slice(0, start);
  const after = text.slice(end);
  const lead = before && !TRAILING_SPACE.test(before) ? " " : "";
  const tail = !after || LEADING_SPACE.test(after) ? "" : " ";
  const put = `${lead}${words}${tail}`;
  return { text: before + put + after, caret: before.length + put.length };
}
