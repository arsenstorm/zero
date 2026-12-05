// A code block's colours in a reply: the diffs' own highlighter and theme (pierre's, Shiki under it), so code reads the
// same in an answer as in a diff. Loaded with the diffs' code, on the block or the idle that needs it.
import { getHighlighterIfLoaded, getSharedHighlighter } from "@pierre/diffs";

const themeOf = (theme: "light" | "dark") => `pierre-${theme}` as const;

// Its language and theme ready: what tokens() needs before it can answer at once.
export const prepare = (lang: string, theme: "light" | "dark") =>
  getSharedHighlighter({
    themes: [themeOf(theme)],
    langs: [lang],
  }).then(() => undefined);

// Its lines as coloured words, at once, or null while the language or theme is still loading.
export function tokens(code: string, lang: string, theme: "light" | "dark") {
  const highlighter = getHighlighterIfLoaded({ theme: themeOf(theme), lang });
  return (
    highlighter?.codeToTokens(code, { lang, theme: themeOf(theme) }).tokens ??
    null
  );
}
