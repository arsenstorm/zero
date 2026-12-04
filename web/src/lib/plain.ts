const BLOCK_PREFIX = /^\s*(?:#{1,6}|>|[-+*]|\d+[.)])\s+(?:\[[ xX]\]\s+)?/u;
const LINE_BREAK = /\r?\n/u;

// An expanded loop as its @name (loops.rs collapse), and other HTML comments out, one a cut left open too.
export const uncomment = (text: string) =>
  text
    .replace(
      /<!-- loop: (?<loop>[\w-]+) -->[\s\S]*?(?:<!-- \/loop: \1 -->|$)/gu,
      "@$1"
    )
    .replace(/<!--[\s\S]*?(?:-->|$)/gu, "");

// A task's title or a one-line preview as words alone: Markdown's marks taken out (links keep their text), as the
// Mac's rows show them. A mark left open by a cut (`bun…) goes too.
export const plain = (text: string) =>
  uncomment(text)
    .replace(/!?\[(?<text>[^\]]*)\]\([^)]*\)/gu, "$1")
    .replace(/(?<mark>\*\*|__|~~)(?<text>.+?)\1/gu, "$2")
    .replace(/`(?<code>[^`]*)`/gu, "$1")
    .replace(
      /(?<before>^|[\s(])[*_](?<text>\S(?:.*?\S)?)[*_](?=$|[\s).,!?:;])/gu,
      "$1$2"
    )
    .replace(BLOCK_PREFIX, "")
    .replace(/\*\*|`/gu, "");

// A title's first line, "…" after it when more lines follow, as the sidebar cuts it.
export function firstLine(text: string) {
  const lines = text.split(LINE_BREAK).filter((l) => l.trim());
  return (lines[0] ?? "") + (lines.length > 1 ? "…" : "");
}
