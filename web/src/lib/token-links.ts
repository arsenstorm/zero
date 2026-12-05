// A sent message's words with each attachment's token ("[Image #2]") a link its bubble draws as a pill (the Mac's
// ImageToken.linked; Prose's link draws it). The tokens are lib/tokens' own.
import { type Kind, namedIn, tokenOf } from "./tokens";

export const TOKEN = "#zero-attached-";
// Each kind's link ends with its letter, so the pill draws its icon.
const KINDS: [Kind, string][] = [
  ["Image", ""],
  ["Video", "v"],
  ["File", "f"],
];
export function tokened(text: string) {
  let out = text;
  for (const n of namedIn(text)) {
    for (const [kind, end] of KINDS) {
      out = out.replaceAll(
        tokenOf(n, kind),
        `[${tokenOf(n, kind).slice(1, -1)}](${TOKEN}${n}${end})`
      );
    }
  }
  return out;
}

// A video sent from the Mac goes to the agent as stills and a line after the words (the Mac's ImageToken.withVideos):
// "[Video #1: /path, 0:12 long, …. Stills from it: [Image #2] at 0:00, …. It's a video: …]". Its pill shows it.
const VIDEO_LINE =
  /\n*\[Video #(?<n>\d+): (?<path>.+?)(?:, \d+:\d|\. It's a video)[^\n]*\]$/gmu;
const IMAGE_NUMBER = /\[Image #(?<n>\d+)\]/gu;

// The words as the user reads them: a video's line for the agent left out.
export const shownText = (text: string) => text.replace(VIDEO_LINE, "");

export interface Tile {
  path: string;
  video?: string;
}
// A sent message's tiles (the Mac's ImageToken.tiles): each video from such a line once, by its first still, the
// stills cut from it left out; the other attachments as they are.
export function tilesOf(text: string, images: string[]): Tile[] {
  const stills = new Set<number>();
  const videos: Tile[] = [];
  for (const line of text.matchAll(VIDEO_LINE)) {
    const numbers = [...line[0].matchAll(IMAGE_NUMBER)].map((m) =>
      Number(m.groups?.n)
    );
    for (const n of numbers) {
      stills.add(n);
    }
    const video = line.groups?.path ?? "";
    videos.push({ path: images[numbers[0] - 1] ?? video, video });
  }
  return [
    ...videos,
    ...images.filter((_, i) => !stills.has(i + 1)).map((path) => ({ path })),
  ];
}

// A slash command at the start of a line ("/review the diff"): marked for Prose, which draws it as the user's token,
// as the Mac draws a skill. Not a path: one more "/" and it's words. A remark plugin.
const SLASH = /(?<=^|\n)(?<command>\/[a-z][\w:-]*)(?=\s|$)/u;
interface MdNode {
  children?: MdNode[];
  data?: { hName: string; hProperties: Record<string, string> };
  type: string;
  value?: string;
}
export const slashCommands = () => (tree: MdNode) => markSlash(tree);
function markSlash(node: MdNode) {
  if (!node.children || node.type === "link" || node.type === "inlineCode") {
    return;
  }
  node.children = node.children.flatMap<MdNode>((child, at, all) => {
    // A text another plugin marked already (a loop's @name) keeps its mark.
    if (child.type !== "text" || !child.value || child.data) {
      markSlash(child);
      return [child];
    }
    // A text after bold or code doesn't start its line, though its value starts the string.
    const lineStart = at === 0 || all[at - 1].type === "break";
    let from = 0;
    return child.value.split(SLASH).flatMap<MdNode>((value, i) => {
      const start = from;
      from += value.length;
      if (!value) {
        return [];
      }
      const command = i % 2 === 1 && (start > 0 || lineStart);
      return command
        ? [
            {
              type: "text",
              value,
              data: { hName: "span", hProperties: { dataSkill: "" } },
            },
          ]
        : [{ type: "text", value }];
    });
  });
}
