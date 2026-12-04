// A pad's Markdown as the editor's document, and back. Markdown written from a document is never the Markdown it was
// read from (a table's columns, a list's marks, a link by reference), so only the blocks the user changed are written
// again: every block before and after them keeps the text it had, to the letter.
import { type Extensions, type JSONContent, Node } from "@tiptap/core";
import { Image } from "@tiptap/extension-image";
import { Link } from "@tiptap/extension-link";
import { TaskItem, TaskList } from "@tiptap/extension-list";
import { TableKit } from "@tiptap/extension-table";
import { MarkdownManager } from "@tiptap/markdown";
import { StarterKit } from "@tiptap/starter-kit";

const SPACE = /\s/u;
const TRAILING_NEWLINES = /\n+$/u;
const FENCED_BLOCK = /(?<fence>^(?:```|~~~)[\s\S]*?^(?:```|~~~)$)/mu;
const TRAILING_NEWLINES_ANY = /\n*$/u;

// A picture stands in its paragraph, as Markdown has it; a path with a space keeps its <…>, or it reads back as words.
export const PadImage = Image.extend({
  renderMarkdown: (node: JSONContent) => {
    const { src = "", alt = "", title = "" } = node.attrs ?? {};
    return `![${alt}](${SPACE.test(src) ? `<${src}>` : src}${title ? ` "${title}"` : ""})`;
  },
}).configure({ inline: true });

// An address that is its own words stays bare, as it was typed.
const PadLink = Link.extend({
  renderMarkdown: (
    node: JSONContent,
    h: { renderChildren: (node: JSONContent) => string }
  ) => {
    const { href = "", title = "" } = node.attrs ?? {};
    const text = h.renderChildren(node);
    return text === href && !title
      ? href
      : `[${text}](${href}${title ? ` "${title}"` : ""})`;
  },
}).configure({ openOnClick: false, protocols: ["zero"] });

// HTML written in a pad (a <kbd>, a <details>, a comment): kept to the letter and shown as it is written, one piece
// that is there or isn't. The editor's own reading of it drops what it has no node for, and the text with it.
const raw = (name: string, inline: boolean) =>
  Node.create({
    name,
    inline,
    group: inline ? "inline" : "block",
    atom: true,
    addAttributes: () => ({ raw: { default: "" } }),
    parseHTML: () => [
      {
        tag: `${inline ? "code" : "pre"}[data-raw]`,
        getAttrs: (el) => ({ raw: el.textContent }),
      },
    ],
    renderHTML: ({ node }) => [
      inline ? "code" : "pre",
      { "data-raw": "" },
      node.attrs.raw,
    ],
    renderMarkdown: (node: JSONContent) => node.attrs?.raw ?? "",
  });
// ponytail: the one door for HTML in the library's reader is this method (it takes no handler for the token).
(
  MarkdownManager.prototype as unknown as {
    parseHTMLToken: (token: { raw?: string; block?: boolean }) => JSONContent;
  }
).parseHTMLToken = (token) => ({
  type: token.block ? "rawBlock" : "rawInline",
  attrs: { raw: (token.raw ?? "").replace(TRAILING_NEWLINES, "") },
});

// The nodes the editor and the tests share; the editor gives the task item and the picture their views.
export const padNodes = (taskItem = TaskItem, image = PadImage): Extensions => [
  // No paragraph added after a last table or code block: only the user changes a pad.
  StarterKit.configure({ link: false, trailingNode: false }),
  PadLink,
  TableKit.configure({ table: { resizable: false } }),
  TaskList.configure({ HTMLAttributes: { class: "contains-task-list" } }),
  taskItem.configure({ nested: true }),
  image,
  raw("rawInline", true),
  raw("rawBlock", false),
];

export const manager = new MarkdownManager({
  extensions: padNodes(),
  markedOptions: { gfm: true },
});

// The text as the editor's document. A line's end inside a paragraph is a space, as it reads (the editor would show
// it as a line of its own); code keeps its lines. A picture alone on its line is in a paragraph, as Markdown has it
// (the library hands it over bare, where the document takes only blocks).
const words = new Set(["paragraph", "heading"]);
export function docOf(text: string): JSONContent {
  const flow = (node: JSONContent): JSONContent => {
    if (node.type === "codeBlock") {
      return node;
    }
    const content = node.content?.map((child) =>
      child.type === "image" && !words.has(node.type ?? "")
        ? { type: "paragraph", content: [child] }
        : flow(child)
    );
    return {
      ...node,
      ...(node.text && { text: node.text.replace(/\n/gu, " ") }),
      ...(content && { content }),
    };
  };
  return flow(manager.parse(text));
}

// A block of the text as it was read: its own letters (and the empty lines after it), and how many of the document's
// top nodes it makes. One that makes none (a link's definition, empty lines) stays with the block before it.
interface Chunk {
  raw: string;
  nodes: number;
}
// The last text's, kept: the same text is asked for at every key.
let last: { text: string; chunks: Chunk[] } | undefined;
export function chunksOf(text: string): Chunk[] {
  const m = manager;
  if (last?.text === text) {
    return last.chunks;
  }
  let chunk: Chunk = { raw: "", nodes: 0 };
  const chunks: Chunk[] = [chunk];
  for (const token of m.instance.lexer(text) as {
    raw: string;
    type: string;
  }[]) {
    const nodes =
      token.type === "space" || token.type === "def"
        ? 0
        : (m.parse(token.raw.replace(/^\n+|\n+$/gu, "")).content?.length ?? 0);
    if (nodes) {
      chunk = { raw: token.raw, nodes };
      chunks.push(chunk);
    } else {
      chunk.raw += token.raw;
    }
  }
  last = { text, chunks };
  return chunks;
}

// The text for the document now (`now`, its top nodes), given the text it was read from and how many top nodes that
// made (`was`): the blocks unchanged at its head and foot (`same`: the node at a place then, and at a place now) as
// they were written, those between written from the document.
// Where the text's blocks and the document's don't line up, all of it is written from the document.
export function textOf(
  text: string,
  was: number,
  now: JSONContent[],
  same: (then: number, now: number) => boolean
) {
  const m = manager;
  const chunks = chunksOf(text);
  const lined = chunks.reduce((n, c) => n + c.nodes, 0) === was;
  // Whole chunks only: a chunk of two nodes is kept when both are as they were.
  const most = Math.min(was, now.length);
  // `count` nodes from `from` (old) and `to` (new) on, each as it was.
  const alike = (from: number, to: number, count: number, step: 1 | -1) =>
    range(count).every((i) => same(from + step * i, to + step * i));
  let head = 1;
  let first = 0;
  while (
    lined &&
    head < chunks.length &&
    first + chunks[head].nodes <= most &&
    alike(first, first, chunks[head].nodes, 1)
  ) {
    first += chunks[head].nodes;
    head += 1;
  }
  let foot = chunks.length;
  let end = 0;
  while (
    lined &&
    foot > head &&
    end + chunks[foot - 1].nodes <= most - first &&
    alike(was - 1 - end, now.length - 1 - end, chunks[foot - 1].nodes, -1)
  ) {
    foot -= 1;
    end += chunks[foot].nodes;
  }
  const kept = lined
    ? chunks
        .slice(0, head)
        .map((c) => c.raw)
        .join("")
    : "";
  const after = chunks
    .slice(foot)
    .map((c) => c.raw)
    .join("");
  // An empty paragraph is no Markdown: left out (written, it'd be "&nbsp;").
  const between = now
    .slice(first, now.length - end)
    .filter((n) => n.type !== "paragraph" || n.content?.length);
  // Outside fenced code: one empty line between blocks, and no \ before the lines of a name_with_lines.
  // ponytail: not in a piece with `code` in it, whose letters are its own.
  const written = (
    between.length ? m.serialize({ type: "doc", content: between }).trim() : ""
  )
    .split(FENCED_BLOCK)
    .map((piece, i) =>
      i % 2
        ? piece
        : (piece.includes("`")
            ? piece
            : piece.replace(/(?<=[\p{L}\p{N}])\\_(?=[\p{L}\p{N}])/gu, "_")
          ).replace(/\n{3,}/gu, "\n\n")
    )
    .join("");
  // A blank line between what's kept and what's written, and one line's end at the foot.
  const lead =
    written && kept.trim() ? kept.replace(TRAILING_NEWLINES_ANY, "\n\n") : kept;
  return `${lead}${written && (after ? `${written}\n\n` : `${written}\n`)}${after}`;
}
const range = (n: number) => Array.from({ length: n }, (_, i) => i);
