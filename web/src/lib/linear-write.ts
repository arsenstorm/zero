import type { Ask, LinearWrite } from "./zero";

// A link's host, for its title: none for what isn't a URL.
const hostOf = (url?: string | null) => {
  try {
    return url ? new URL(url).host : "";
  } catch {
    return "";
  }
};

// What a Linear write does, in plain words: the issue's id in them once.
export function linearTitle({
  issue,
  comment,
  state,
  action,
  fields,
}: LinearWrite) {
  // A new issue has none yet: its team's key, from the Team row ("BET · Better Stack"), says where it goes.
  if (action === "create" || !issue) {
    const team = fields?.find((f) => f.name === "Team")?.to?.split(" · ")[0];
    return team ? `Create an issue in ${team}?` : "Create an issue?";
  }
  const { id } = issue;
  if (action === "update") {
    return `Change ${id}?`;
  }
  if (action === "reply") {
    return `Reply on ${id}?`;
  }
  if (action === "edit") {
    return `Edit a comment on ${id}?`;
  }
  if (action === "link") {
    const host = hostOf(fields?.find((f) => f.name === "Link")?.to);
    return host ? `Link ${id} to ${host}?` : `Link ${id}?`;
  }
  if (comment && state) {
    return `Comment on ${id} and move it?`;
  }
  return state ? `Move ${id}?` : `Comment on ${id}?`;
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
