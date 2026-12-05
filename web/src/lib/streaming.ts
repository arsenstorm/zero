import remend, { isWithinCodeBlock } from "remend";

const EDGE_PIPES = /^\||\|$/gu;
const cells = (line: string) => line.trim().replace(EDGE_PIPES, "").split("|");
const DELIMITER_CELL = /^\s*:?-+:?\s*$/u;

// A table still coming: its head is held back until the line under it is whole (a cell of dashes under each heading),
// so "| File | Lines | | --- |" is never on the page as words before it becomes a table.
const tables = {
  name: "tables",
  // Before the marks are closed, so a ** closed at the very end isn't cut away with the table.
  priority: -1,
  handle: (text: string) => {
    const blank = text.lastIndexOf("\n\n");
    const start = blank < 0 ? 0 : blank + 2;
    const [head, delimiter] = text.slice(start).split("\n");
    if (!head?.trimStart().startsWith("|") || isWithinCodeBlock(text, start)) {
      return text;
    }
    const whole =
      delimiter !== undefined &&
      cells(delimiter).length === cells(head).length &&
      cells(delimiter).every((c) => DELIMITER_CELL.test(c));
    return whole ? text : text.slice(0, start).trimEnd();
  },
};

// While it streams, its open ** or ` is closed for it (remend), so the marks never show and then vanish; a link
// still coming is its words alone, an image still coming nothing, a table nothing until its head is whole.
export const streaming = (text: string) =>
  remend(text, { linkMode: "text-only", handlers: [tables] }).replace(
    /!\[[^\]]*\]\(streamdown:incomplete-image\)/gu,
    ""
  );

const FENCE = /^ {0,3}(?<mark>`{3,}|~{3,})/u;
const LIST_MARK = /^(?:[-*+]|\d{1,9}[.)])(?:\s|$)/u;
const INDENTED = /^\s/u;
const closes = (line: string, mark: string) => {
  const end = FENCE.exec(line)?.groups?.mark;
  return (
    !!end &&
    end[0] === mark[0] &&
    end.length >= mark.length &&
    line.trim() === end
  );
};

// Where each of the text's top-level blocks starts that can be drawn on its own, as it would be in the whole: after a
// blank line outside a code fence, at a line that is neither indented (a list item's or code's own) nor a list marker
// (a loose list's next item). An answer read out parses only its last block again on each tick; the ones before it
// stay as they were drawn.
// ponytail: a link's reference definition or a footnote in another block isn't seen from this one; rare in answers.
export function blockStarts(text: string): number[] {
  const starts = [0];
  let fence: string | null = null;
  let blank = false;
  let offset = 0;
  for (const line of text.split("\n")) {
    if (
      !fence &&
      blank &&
      line.trim() &&
      !INDENTED.test(line) &&
      !LIST_MARK.test(line)
    ) {
      starts.push(offset);
    }
    if (fence) {
      if (closes(line, fence)) {
        fence = null;
      }
    } else {
      fence = FENCE.exec(line)?.groups?.mark ?? null;
    }
    blank = !(fence || line.trim());
    offset += line.length + 1;
  }
  return starts;
}
