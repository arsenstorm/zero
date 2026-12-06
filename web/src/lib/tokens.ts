const PICTURE_TYPE = /^image\/(?<type>png|jpeg|gif|webp|heic|heif|tiff)$/u;
const UUID_START = /^[0-9a-f]{8}-/u;

// "[Image #n]" in a message (the Mac's ImageToken): what attaching an image leaves in the words at the caret, so a
// sentence can name its image. zerod puts image n (counting from 1) right after its token (images.rs). A video's
// reads "[Video #n]", any other file's "[File #n]": zerod gives the agent those as a path it can read.
const token = /\[(?<kind>Image|Video|File) #(?<number>\d+)\]/gu;

export type Kind = "Image" | "Video" | "File";
// An image only of the types zerod inlines, by its file's extension (a HEIC, HEIF or TIFF made a JPEG first); an SVG
// goes as a file.
export const kindOf = (type: string): Kind => {
  if (PICTURE_TYPE.test(type)) {
    return "Image";
  }
  return type.startsWith("video/") ? "Video" : "File";
};

// A file kept on the Mac, known by its path alone (a draft's, one given back): its name without the characters zerod
// puts before it (device_ops.rs kept_upload), and a type its extension gives.
export const nameOf = (path: string) =>
  (path.split("/").pop() ?? "").replace(UUID_START, "") || "file";
export function typeOf(name: string) {
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  if (["png", "jpeg", "gif", "webp", "heic", "heif", "tiff"].includes(ext)) {
    return `image/${ext}`;
  }
  if (ext === "jpg") {
    return "image/jpeg";
  }
  if (ext === "tif") {
    return "image/tiff";
  }
  return ["mp4", "mov", "m4v", "webm"].includes(ext)
    ? "video/mp4"
    : "application/octet-stream";
}

// The largest file taken: zerod keeps up to 4 GiB, but parts go one at a time (192 KB each), so 1 GiB is about
// 15-20 minutes over the relay.
export const LARGEST = 2 ** 30;

// Files that aren't images or videos taken: off until zerod gives the agent a path to them it can read (its profile
// refuses Zero's uploads folder; build-dev/web/brief-ui-any-file.md).
export const FILES: boolean = true;
export const takes = (type: string, files = FILES) =>
  files || kindOf(type) !== "File";

export const tokenOf = (n: number, kind: Kind = "Image") => `[${kind} #${n}]`;

// The attachments the words name, by number.
export const namedIn = (text: string) =>
  new Set([...text.matchAll(token)].map((m) => Number(m[2])));

const renumbered = (text: string, to: (n: number) => number | undefined) =>
  text.replace(token, (all, kind: string, n: string) => {
    const next = to(Number(n));
    return next ? `[${kind} #${next}]` : all;
  });

// Every token moved up by `by`: other attachments went in before theirs.
export const shifted = (text: string, by: number) =>
  by ? renumbered(text, (n) => n + by) : text;

// The words with a token for each of their attachments (by `kinds`), those not named yet after them (a message from
// before the tokens, a draft kept without them): none is left out as unnamed.
export function naming(text: string, kinds: Kind[]) {
  const named = namedIn(text);
  const missing = kinds.flatMap((kind, i) =>
    named.has(i + 1) ? [] : [tokenOf(i + 1, kind)]
  );
  return missing.length
    ? [text, missing.join(" ")]
        .filter(Boolean)
        .join(text.endsWith("\n") ? "" : " ")
    : text;
}

// Attachment `n` taken out: its tokens gone (each with the space after it), the later ones a number down.
export const removed = (text: string, n: number) =>
  renumbered(
    text.replace(new RegExp(`\\[(Image|Video|File) #${n}\\] ?`, "gu"), ""),
    (m) => (m > n ? m - 1 : undefined)
  );

// As sent (the Mac's `compact`): the attachments whose token is in the words, numbered 1… in their order; one whose
// token was deleted is left out. `kept`: their places among the `count` attached.
export function compact(text: string, count: number) {
  const kept = [...namedIn(text)]
    .filter((n) => n >= 1 && n <= count)
    .sort((a, b) => a - b);
  return {
    text: renumbered(text, (n) => kept.indexOf(n) + 1 || undefined),
    kept: kept.map((n) => n - 1),
  };
}

// An answer to an ask with files: zerod's answer is words only, so each file goes as zerod words a file it can't inline
// (images.rs `named`): "[Image #1: /path]", on a line after the words. The agent opens it by its path.
export const withFiles = (words: string, paths: string[]) =>
  [
    words,
    paths
      .map((path, i) => `[${kindOf(typeOf(nameOf(path)))} #${i + 1}: ${path}]`)
      .join(" "),
  ]
    .filter(Boolean)
    .join("\n");

const NAMED = /\s*\[(?:Image|Video|File) #\d+: (?<path>\/[^\]\n]+)\]/gu;
const LEFT_EMPTY = /[:\s]+$/u;
// Such an answer as the user reads it: its words, and its files' paths (drawn as tiles).
export function filesIn(text: string) {
  const paths = [...text.matchAll(NAMED)].map((m) => m.groups?.path ?? "");
  return paths.length
    ? { text: text.replace(NAMED, "").replace(LEFT_EMPTY, ""), paths }
    : { text, paths };
}
