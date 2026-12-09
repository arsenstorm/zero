const WORD_CHAR = /[\p{L}\p{N}_-]/u;
const HEADING_MARK = /^#{1,6} /u;
const TRAILING_HASHES = /#+$/u;
const DIGITS = /^\d+$/u;
const ZERO_PAD = /^zero:\/\/pad\/(?<pad>[^#/?\s]+)(?:#(?<section>.+))?$/u;

// Scratchpads, as zerod keeps them (pads.rs): Markdown notes in folders, shared with every agent, read and changed by
// the `pad` op's tools (PROTOCOL.md).

export interface PadSummary {
  folder: string;
  id: string;
  link: string;
  title: string;
  updated: number;
  workspace: string;
}
export interface PadSection {
  level: number;
  line: number;
  slug: string;
  title: string;
}
export type Pad = PadSummary & {
  content: string;
  revision: string;
  sections: PadSection[];
};
export interface PadMatch {
  id: string;
  line: number;
  section?: string;
  text: string;
  title: string;
}
export interface PadList {
  folders: string[];
  pads: PadSummary[];
}

// A heading's anchor, as pads.rs makes them (GitHub's): lower case, spaces to dashes, only letters, digits, _ and -.
export function slugOf(title: string) {
  return [...title.toLowerCase()]
    .map((c) => (c === " " ? "-" : c))
    .filter((c) => WORD_CHAR.test(c))
    .join("");
}

// A text's headings, as pads.rs reads them (zerod sends these; the mock makes them here): ATX headings outside fenced
// code, their anchors in order with repeats numbered ("plan", "plan-1"), each with its line from 1.
export function sectionsOf(text: string): PadSection[] {
  const found: PadSection[] = [];
  let fenced = false;
  text.split("\n").forEach((line, index) => {
    const trimmed = line.trimStart();
    if (trimmed.startsWith("```") || trimmed.startsWith("~~~")) {
      fenced = !fenced;
      return;
    }
    const level = HEADING_MARK.exec(line)?.[0].length;
    if (fenced || !level) {
      return;
    }
    const title = line.slice(level).trim().replace(TRAILING_HASHES, "").trim();
    const base = slugOf(title);
    const repeats = found.filter(
      (s) =>
        s.slug === base ||
        (s.slug.startsWith(`${base}-`) &&
          DIGITS.test(s.slug.slice(base.length + 1)))
    ).length;
    found.push({
      slug: repeats ? `${base}-${repeats}` : base,
      title,
      level: level - 1,
      line: index + 1,
    });
  });
  return found;
}

const ZERO_SETTING = /^zero:\/\/settings\/(?<row>[^#/?\s]+)$/u;

// zero://pad/<id>#<section> and zero://settings/<id> as the page's own address; anything else as it was.
export function zeroHref(href: string) {
  const m = ZERO_PAD.exec(href);
  if (m) {
    return `/pads/${m[1]}${m[2] ? `#${m[2]}` : ""}`;
  }
  const row = ZERO_SETTING.exec(href)?.[1];
  return row ? `/settings?row=${encodeURIComponent(row)}` : href;
}

// A bare zero://pad/… or zero://settings/… address in Markdown's tree made a link, as GFM makes a bare https://
// one (its trailing punctuation left out). A remark plugin: `remarkPlugins={[remarkGfm, padAddresses]}`.
interface MdNode {
  children?: MdNode[];
  type: string;
  url?: string;
  value?: string;
}
export const address =
  /(?<address>zero:\/\/(?:pad|settings)\/[^\s<>()[\]]*[^\s<>()[\].,;:!?'"])/u;
export const padAddresses = () => (tree: MdNode) => linkAddresses(tree);
function linkAddresses(node: MdNode) {
  if (!node.children || node.type === "link" || node.type === "linkReference") {
    return;
  }
  node.children = node.children.flatMap((child) => {
    if (child.type !== "text" || !child.value) {
      linkAddresses(child);
      return [child];
    }
    const parts = child.value.split(address);
    if (parts.length === 1) {
      return [child];
    }
    return parts.flatMap<MdNode>((value, i) => {
      if (!value) {
        return [];
      }
      return i % 2
        ? [{ type: "link", url: value, children: [{ type: "text", value }] }]
        : [{ type: "text", value }];
    });
  });
}

// An @name in a pad's text (not one in an address or a word: the Mac's pattern) marked for Prose, which draws it as a
// token when a loop has that name. A remark plugin, beside padAddresses.
export const mention =
  /(?<![\w@/.])(?<mention>@[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)/u;
type Mention = MdNode & {
  data?: { hName: string; hProperties: Record<string, string> };
};
export const loopMentions = () => (tree: MdNode) => markMentions(tree);
function markMentions(node: MdNode) {
  if (!node.children || node.type === "link" || node.type === "linkReference") {
    return;
  }
  node.children = node.children.flatMap<Mention>((child) => {
    if (child.type !== "text" || !child.value) {
      markMentions(child);
      return [child];
    }
    const parts = child.value.split(mention);
    if (parts.length === 1) {
      return [child];
    }
    return parts.flatMap<Mention>((value, i) => {
      if (!value) {
        return [];
      }
      return i % 2
        ? [
            {
              type: "text",
              value,
              data: {
                hName: "span",
                hProperties: { dataLoop: value.slice(1) },
              },
            },
          ]
        : [{ type: "text", value }];
    });
  });
}
