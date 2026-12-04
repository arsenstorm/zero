// "[Image #n]" in a message (the Mac's ImageToken): what attaching an image leaves in the words at the caret, so a
// sentence can name its image. zerod puts image n (counting from 1) right after its token (images.rs). A video's
// reads "[Video #n]", which zerod leaves as words.
const token = /\[(Image|Video) #(\d+)\]/g;

// What can be attached, by its file's type: an image or a video; any other file isn't taken.
export const attachable = (type: string) => /^(image|video)\//.test(type);

export const tokenOf = (n: number, video = false) => `[${video ? "Video" : "Image"} #${n}]`;

// The attachments the words name, by number.
export const namedIn = (text: string) => new Set([...text.matchAll(token)].map((m) => Number(m[2])));

const renumbered = (text: string, to: (n: number) => number | undefined) =>
  text.replace(token, (all, kind: string, n: string) => {
    const next = to(Number(n));
    return next ? `[${kind} #${next}]` : all;
  });

// Every token moved up by `by`: other attachments went in before theirs.
export const shifted = (text: string, by: number) => (by ? renumbered(text, (n) => n + by) : text);

// The words with a token for each of their `count` attachments, those not named yet after them (a message from
// before the tokens, a draft kept without them): none is left out as unnamed.
export function naming(text: string, count: number) {
  const named = namedIn(text);
  const missing = Array.from({ length: count }, (_, i) => i + 1).filter((n) => !named.has(n)).map((n) => tokenOf(n));
  return missing.length ? [text, missing.join(" ")].filter(Boolean).join(text.endsWith("\n") ? "" : " ") : text;
}

// Attachment `n` taken out: its tokens gone (each with the space after it), the later ones a number down.
export const removed = (text: string, n: number) =>
  renumbered(text.replace(new RegExp(`\\[(Image|Video) #${n}\\] ?`, "g"), ""), (m) => (m > n ? m - 1 : undefined));

// As sent (the Mac's `compact`): the attachments whose token is in the words, numbered 1… in their order; one whose
// token was deleted is left out. `kept`: their places among the `count` attached.
export function compact(text: string, count: number) {
  const kept = [...namedIn(text)].filter((n) => n >= 1 && n <= count).sort((a, b) => a - b);
  return { text: renumbered(text, (n) => kept.indexOf(n) + 1 || undefined), kept: kept.map((n) => n - 1) };
}
