// A pad's formatting, as the Mac's PadDocument does it, on the Markdown being written: each takes the text and its
// selection and says what to put where and what to select after. The shortcuts, the formatting bar and Return use them.
export type Selection = { text: string; start: number; end: number };
export type Edit = { from: number; to: number; insert: string; select: [number, number] };

const lineStart = (text: string, at: number) => text.lastIndexOf("\n", at - 1) + 1;
const lineEnd = (text: string, at: number) => {
  const n = text.indexOf("\n", at);
  return n < 0 ? text.length : n + 1;
};
// The whole lines the selection touches, with their last newline (NSString's lineRange).
const lines = ({ text, start, end }: Selection) => [lineStart(text, start), lineEnd(text, end > start ? end - 1 : start)] as const;

// Marks around the selection: put there, or taken off when they're there already.
export function wrap(mark: string, { text, start, end }: Selection): Edit {
  const n = mark.length;
  if (start >= n && text.slice(start - n, start) === mark && text.slice(end, end + n) === mark)
    return { from: start - n, to: end + n, insert: text.slice(start, end), select: [start - n, end - n] };
  return { from: start, to: end, insert: mark + text.slice(start, end) + mark, select: [start + n, end + n] };
}

// Each selected line starts with the prefix (a heading's, a list's, a quote's), in place of any other; taken off when
// every line has it already. `make` gets the line's index, for numbers.
export function prefix(make: (index: number) => string, at: Selection): Edit {
  const [from, to] = lines(at);
  const rows = at.text.slice(from, to).split("\n");
  const trailing = rows.at(-1) === "";
  if (trailing) rows.pop();
  const all = rows.every((row, i) => row.startsWith(make(i)));
  const out = rows.map((row, i) => (all ? "" : make(i)) + row.replace(/^(#{1,6} |> |\s*(?:[-*+]|\d+[.)]) (?:\[[ xX]\] )?)/, "")).join("\n") + (trailing ? "\n" : "");
  const caret = from + out.length - (trailing ? 1 : 0);
  return { from, to, insert: out, select: [caret, caret] };
}

// A link around the selected words, its address selected to type over; with none, "text" selected.
export function link({ text, start, end }: Selection): Edit {
  const words = text.slice(start, end);
  const insert = `[${words || "text"}](https://)`;
  const address = start + insert.length - "https://)".length;
  return { from: start, to: end, insert, select: words ? [address, address + "https://".length] : [start + 1, start + 5] };
}

// The selected lines in a code block, their words selected.
export function codeBlock(at: Selection): Edit {
  const [from, to] = lines(at);
  let words = at.text.slice(from, to);
  const ends = words.endsWith("\n");
  if (ends) words = words.slice(0, -1);
  return { from, to, insert: `\`\`\`\n${words}\n\`\`\`${ends ? "\n" : ""}`, select: [from + 4, from + 4 + words.length] };
}

// A block of its own after the caret's line, set off by blank lines (a table, a divider).
export function block(piece: string, { text, start }: Selection): Edit {
  const at = lineEnd(text, start);
  const insert = `${at === 0 ? "" : text.slice(0, at).endsWith("\n") ? "\n" : "\n\n"}${piece}\n\n`;
  return { from: at, to: at, insert, select: [at + insert.length, at + insert.length] };
}

// Return in a list starts the next item with its marker; on an empty item, the list ends there. Null: a plain Return.
export function newline({ text, start, end }: Selection): Edit | null {
  if (start !== end) return null;
  const from = lineStart(text, start);
  const before = text.slice(from, start);
  const marker = /^\s*([-*+]|\d+[.)])\s+(\[[ xX]\]\s+)?/.exec(before)?.[0];
  if (!marker) return null;
  if (!before.slice(marker.length).trim()) return { from, to: start, insert: "", select: [from, from] };
  const insert = `\n${next(marker)}`;
  return { from: start, to: start, insert, select: [start + insert.length, start + insert.length] };
}

// The marker the next item starts with: the same bullet, the next number, an empty box.
function next(marker: string) {
  const indent = /^[ \t]*/.exec(marker)?.[0] ?? "";
  const bare = marker.trim();
  const number = /^\d+/.exec(bare)?.[0];
  if (number) return `${indent}${Number(number) + 1}${bare[number.length]} `;
  return `${indent}${bare[0]}${bare.includes("[") ? " [ ] " : " "}`;
}

// The Mac's shortcuts (⌘ there, Ctrl elsewhere): what each does to the selection, or null for a key that isn't one.
export function shortcut(e: { key: string; code: string; metaKey: boolean; ctrlKey: boolean; shiftKey: boolean; altKey: boolean }, mac: boolean) {
  if (!(mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey)) return null;
  const key = e.key.toLowerCase();
  const digit = /^Digit(\d)$/.exec(e.code)?.[1];
  if (!e.shiftKey && !e.altKey) {
    if (key === "b") return (s: Selection) => wrap("**", s);
    if (key === "i") return (s: Selection) => wrap("_", s);
    if (key === "e") return (s: Selection) => wrap("`", s);
    if (key === "k") return link;
  }
  if (e.shiftKey && !e.altKey) {
    if (key === "x") return (s: Selection) => wrap("~~", s);
    if (digit === "7") return (s: Selection) => prefix((i) => `${i + 1}. `, s);
    if (digit === "8") return (s: Selection) => prefix(() => "- ", s);
    if (digit === "9") return (s: Selection) => prefix(() => "- [ ] ", s);
  }
  if (e.altKey && !e.shiftKey && digit && digit >= "1" && digit <= "3") return (s: Selection) => prefix(() => `${"#".repeat(Number(digit))} `, s);
  return null;
}
