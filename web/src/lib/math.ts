// Math in a message, made safe from markdown before it parses: \( \) and $…$ become inline code marked as math, \[ \]
// and $$…$$ on lines of their own a ```math block (GitHub's own form). Code spans keep TeX's _ and * from turning into
// emphasis, and the backslashes of \( \) are read before markdown eats them. Prose draws both with KaTeX (math-tex.tsx).

/** The mark that opens inline code holding TeX (a private-use character: nothing types it). */
export const MATH = "";

const HINT = /\\[([]|\$/u;
const FENCE = /^(?<fence>`{3,}|~{3,})/u;
const DIGIT = /\d/u;
const SPACE = /\s/u;
const TICKS = /`+/gu;

const display = (tex: string) => `\n\`\`\`math\n${tex.trim()}\n\`\`\`\n`;

function inline(tex: string) {
  const longest = Math.max(0, ...(tex.match(TICKS) ?? []).map((t) => t.length));
  const ticks = "`".repeat(longest + 1);
  const pad = longest ? " " : "";
  return `${ticks}${pad}${MATH}${tex.trim()}${pad}${ticks}`;
}

// A single $ that opens math, as pandoc reads it: not after a digit, a backslash or another $; not before a space.
function opensDollar(text: string, at: number) {
  const before = text[at - 1] ?? "";
  const after = text[at + 1] ?? "";
  return (
    !(DIGIT.test(before) || before === "\\" || before === "$") &&
    !!after &&
    !SPACE.test(after) &&
    after !== "$"
  );
}

// Its closing $ on the same line: after a character that is no space, before no digit.
function closingDollar(text: string, from: number) {
  for (let at = from; at < text.length; at += 1) {
    const c = text[at];
    if (c === "\n") {
      return -1;
    }
    if (
      c === "$" &&
      text[at - 1] !== "\\" &&
      !SPACE.test(text[at - 1] ?? " ") &&
      !DIGIT.test(text[at + 1] ?? "")
    ) {
      return at;
    }
  }
  return -1;
}

// What starts at `at` and how far it reaches: [the text in its place, the index after it], or null.
function mathAt(text: string, at: number): [string, number] | null {
  if (text.startsWith("\\[", at)) {
    const end = text.indexOf("\\]", at + 2);
    return end < 0 ? null : [display(text.slice(at + 2, end)), end + 2];
  }
  if (text.startsWith("\\(", at)) {
    const end = text.indexOf("\\)", at + 2);
    return end < 0 ? null : [inline(text.slice(at + 2, end)), end + 2];
  }
  if (text.startsWith("$$", at)) {
    const end = text.indexOf("$$", at + 2);
    if (end < 0) {
      return null;
    }
    const tex = text.slice(at + 2, end);
    return [tex.includes("\n") ? display(tex) : inline(tex), end + 2];
  }
  if (text[at] === "$" && opensDollar(text, at)) {
    const end = closingDollar(text, at + 1);
    return end < 0 ? null : [inline(text.slice(at + 1, end)), end + 1];
  }
  return null;
}

// Prose between fences: code spans copied as they are, math put in its form, the rest as it is.
function spans(text: string) {
  let out = "";
  let at = 0;
  while (at < text.length) {
    const c = text[at];
    if (c === "`") {
      let n = 0;
      while (text[at + n] === "`") {
        n += 1;
      }
      const run = "`".repeat(n);
      const end = text.indexOf(run, at + n);
      const stop = end < 0 ? at + n : end + n;
      out += text.slice(at, stop);
      at = stop;
      continue;
    }
    if (c === "\\" && text[at + 1] === "$") {
      out += "\\$";
      at += 2;
      continue;
    }
    const found = mathAt(text, at);
    if (found) {
      const [put, next] = found;
      out += put;
      at = next;
      continue;
    }
    out += c;
    at += 1;
  }
  return out;
}

/** A message's text with its math in the forms markdown keeps (see the top of this file); code fences untouched. */
export function withMath(text: string): string {
  if (!HINT.test(text)) {
    return text;
  }
  const out: string[] = [];
  let prose: string[] = [];
  let fence: string | null = null;
  const flush = () => {
    if (prose.length) {
      out.push(spans(prose.join("\n")));
      prose = [];
    }
  };
  for (const line of text.split("\n")) {
    if (fence) {
      out.push(line);
      if (line.trimStart().startsWith(fence)) {
        fence = null;
      }
      continue;
    }
    const opened = FENCE.exec(line.trimStart())?.groups?.fence;
    if (opened) {
      flush();
      fence = opened;
      out.push(line);
      continue;
    }
    prose.push(line);
  }
  flush();
  return out.join("\n");
}
