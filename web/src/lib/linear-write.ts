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
