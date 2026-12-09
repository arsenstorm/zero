// The user's rules for commands (run_rules.rs): which runs Zero makes without a card, and which always get one. Pure:
// the page and the run card send them whole to `configure`.

export interface RunRule {
  // A command's first words, `bench` or `bin/production console`.
  words: string;
  // The workspace it holds in, by id; none, every workspace.
  workspace?: string | null;
}
export interface RunRules {
  ask: RunRule[];
  run: RunRule[];
}

// What a shell would chain, pipe, redirect, expand or escape, as zerod refuses it (run_rules.rs `plain`).
const NOT_PLAIN = /[;&|$`<>\n\r\\(){}]/u;
const ASSIGNS = /^[A-Za-z0-9_]+=/u;
const SUBCOMMAND = /^[A-Za-z0-9_:-]+$/u;

// A command's words when it is one plain command, quotes removed, as zerod splits it; null for any other (always a
// card, whatever the rules say).
export function plainWords(command: string): string[] | null {
  if (NOT_PLAIN.test(command)) {
    return null;
  }
  const words: string[] = [];
  let word = "";
  let quote: string | null = null;
  let started = false;
  for (const c of command) {
    if (quote) {
      if (c === quote) {
        quote = null;
      } else {
        word += c;
      }
    } else if (c === "'" || c === '"') {
      quote = c;
      started = true;
    } else if (c === " " || c === "\t") {
      if (started) {
        words.push(word);
        word = "";
      }
      started = false;
    } else {
      word += c;
      started = true;
    }
  }
  if (quote) {
    return null;
  }
  if (started) {
    words.push(word);
  }
  return words.length && !ASSIGNS.test(words[0]) ? words : null;
}

// What "Always run commands starting with …" keeps: the first word, and the second when it reads as a subcommand
// (`bench run`, `git log`), never a flag or a path. Null for a command that isn't plain.
export function firstWords(command: string): string | null {
  const words = plainWords(command);
  if (!words) {
    return null;
  }
  const [first, second] = words;
  return second && !second.startsWith("-") && SUBCOMMAND.test(second)
    ? `${first} ${second}`
    : first;
}

// The rules with one more run rule, unless the same one is there.
export function withRunRule(rules: RunRules, rule: RunRule): RunRules {
  const same = (r: RunRule) =>
    r.words === rule.words &&
    (r.workspace ?? null) === (rule.workspace ?? null);
  return rules.run.some(same) ? rules : { ...rules, run: [...rules.run, rule] };
}
