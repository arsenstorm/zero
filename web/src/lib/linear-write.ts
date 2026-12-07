import type { Ask, LinearWrite } from "./zero";

// What a Linear write does, in plain words: the issue's id in them once.
export function linearTitle({ issue, comment, state }: LinearWrite) {
  if (comment && state) {
    return `Comment on ${issue.id} and move it?`;
  }
  return state ? `Move ${issue.id}?` : `Comment on ${issue.id}?`;
}

// An ask's title as its card says it: a Linear write's in plain words, else the ask's own.
export const askTitle = (ask: Ask) =>
  ask.linear ? linearTitle(ask.linear) : ask.title;

// Linear's folded sections ("+++ Title" … "+++" on lines of their own): folded, the title alone with its arrow, as
// Linear draws it; open, the title in bold over what it holds. An unclosed one runs to the end.
const FOLD =
  /^\+\+\+[ \t]*(?<title>.*)\n(?<inside>[\s\S]*?)(?:^\+\+\+[ \t]*$\n?|(?![\s\S]))/gmu;
export const linearFolds = (text: string, open: boolean) =>
  text.replace(FOLD, (_, title: string, inside: string) =>
    open ? `**${title.trim()}**\n\n${inside.trim()}\n` : `▸ ${title.trim()}\n`
  );
const FOLDS = /^\+\+\+/mu;
export const hasFolds = (text: string) => FOLDS.test(text);
