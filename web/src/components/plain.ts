// A task's title or a one-line preview as words alone: Markdown's marks taken out (links keep their text), as the
// Mac's rows show them. A mark left open by a cut (`bun…) goes too.
// An expanded loop reads as its @name (loops.rs collapse), and other HTML comments go, one a cut left open too.
export const plain = (text: string) =>
  text
    .replace(/<!-- loop: ([\w-]+) -->[\s\S]*?(?:<!-- \/loop: \1 -->|$)/g, "@$1")
    .replace(/<!--[\s\S]*?(?:-->|$)/g, "")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(\*\*|__|~~)(.+?)\1/g, "$2")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/(^|[\s(])[*_](\S(?:.*?\S)?)[*_](?=$|[\s).,!?:;])/g, "$1$2")
    .replace(/^\s*(?:#{1,6}|>|[-+*]|\d+\.)\s+/, "")
    .replace(/\*\*|`/g, "");
