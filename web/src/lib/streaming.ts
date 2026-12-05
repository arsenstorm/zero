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
