// A code block's colours in a reply: the diffs' own highlighter and theme (pierre's, Shiki under it), so code reads the
// same in an answer as in a diff. Loaded with the diffs' code, on the block or the idle that needs it.
import { getHighlighterIfLoaded, getSharedHighlighter } from "@pierre/diffs";

const themeOf = (theme: "light" | "dark") => `pierre-${theme}` as const;

// Shiki's WASM engine, for the diffs too (pierre.tsx): only one can be in use at a time. Its other, in JavaScript, held
// the page for 850 ms at its first TypeScript, and gave the wrong colours for the lines it ran out of time on.
export const ENGINE = "shiki-wasm";
// Its language and theme ready: what tokens() needs before it can answer at once.
export const prepare = (lang: string, theme: "light" | "dark") =>
  getSharedHighlighter({
    themes: [themeOf(theme)],
    langs: [lang],
    preferredHighlighter: ENGINE,
  }).then(() => undefined);

type Lines = ReturnType<
  NonNullable<ReturnType<typeof getHighlighterIfLoaded>>["codeToTokens"]
>["tokens"];
// Blocks coloured lately, so a task opened again draws its code without reading it again (a day's lead: a fifth of
// the time to open). The oldest go first past the cap; a block streaming in fills it with its passing states.
const coloured = new Map<string, Lines>();
const KEEP = 400;

// Its lines as coloured words, at once, or null while the language or theme is still loading.
export function tokens(code: string, lang: string, theme: "light" | "dark") {
  const key = `${theme} ${lang} ${code}`;
  const had = coloured.get(key);
  if (had) {
    return had;
  }
  const highlighter = getHighlighterIfLoaded({ theme: themeOf(theme), lang });
  const lines =
    highlighter?.codeToTokens(code, { lang, theme: themeOf(theme) }).tokens ??
    null;
  if (lines) {
    coloured.set(key, lines);
    if (coloured.size > KEEP) {
      coloured.delete(coloured.keys().next().value as string);
    }
  }
  return lines;
}
