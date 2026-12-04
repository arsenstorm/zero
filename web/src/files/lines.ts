const TRAILING_NEWLINE = /\n$/u;
const HUNK_HEADER = /^@@ -(?<old>\d+)(?:,\d+)? \+(?<now>\d+)(?:,\d+)? @@/u;

// The text of the lines selected in a diff or a file, and the quote "Send to the task" puts in the composer. Taken from
// the data drawn, never from the page: the rows are virtualized inside a shadow root.
export type Side = "additions" | "deletions";
export interface Range {
  start: number;
  end: number;
  side?: Side;
  endSide?: Side;
}
export interface Source {
  old?: string;
  new?: string;
  patch?: string;
  text?: string;
}

const split = (text: string) => text.replace(TRAILING_NEWLINE, "").split("\n");

// A patch's lines by their number on each side.
function sides(patch: string) {
  const old = new Map<number, string>(),
    now = new Map<number, string>();
  let a = 0,
    b = 0;
  for (const line of patch.split("\n")) {
    const hunk = line.match(HUNK_HEADER);
    if (hunk) {
      [a, b] = [Number(hunk[1]), Number(hunk[2])];
    } else if (!(a || b)) {
      // Before the first hunk: the patch's header.
    } else if (line.startsWith("+") && !line.startsWith("+++")) {
      now.set(b, line.slice(1));
      b += 1;
    } else if (line.startsWith("-") && !line.startsWith("---")) {
      old.set(a, line.slice(1));
      a += 1;
    } else if (line.startsWith(" ")) {
      old.set(a, line.slice(1));
      now.set(b, line.slice(1));
      a += 1;
      b += 1;
    }
  }
  return { old, now };
}

export function selected(source: Source, range: Range): string {
  const [from, to] =
    range.start <= range.end
      ? [range.start, range.end]
      : [range.end, range.start];
  const side = range.side ?? "additions";
  let at: (n: number) => string | undefined;
  if (source.patch === undefined) {
    const lines = split(
      source.text ?? (side === "deletions" ? source.old : source.new) ?? ""
    );
    at = (n) => lines[n - 1];
  } else {
    const { old, now } = sides(source.patch);
    at = (n) => (side === "deletions" ? old : now).get(n);
  }
  const out: string[] = [];
  for (let n = from; n <= to; n += 1) {
    const line = at(n);
    if (line !== undefined) {
      out.push(line);
    }
  }
  return out.join("\n");
}

// `path` lines 12–18 (or line 12), then the lines in a fence long enough for any backticks they hold.
export function quote(
  path: string,
  range: Range,
  text: string,
  gone = false
): string {
  const [from, to] =
    range.start <= range.end
      ? [range.start, range.end]
      : [range.end, range.start];
  const where = from === to ? `line ${from}` : `lines ${from}–${to}`;
  const fence = "`".repeat(
    Math.max(3, ...[...text.matchAll(/`+/gu)].map((m) => m[0].length + 1))
  );
  return `\`${path}\` ${where}${gone ? " (removed)" : ""}:\n${fence}\n${text}\n${fence}`;
}
