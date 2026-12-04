const LEADING_AT = /^@/u;

// Loops, as zerod keeps them (loops.rs): named instructions an agent follows when a message names one as @name.

export interface LoopUse {
  at: number;
  role: string;
  session: string;
}
export interface Loop {
  body: string;
  children: string[];
  description: string;
  name: string;
  uses: LoopUse[];
  workspace: string;
}

// The longest name, as the Mac's LoopName.most.
const MOST = 60;

// The name a typed one becomes, as the Mac's LoopName.slug: lower case ASCII letters and digits, each run of anything
// else one hyphen, none at either end.
export function slug(typed: string) {
  return typed
    .toLowerCase()
    .replace(/[^a-z0-9]+/gu, "-")
    .replace(/^-+|-+$/gu, "");
}

// Why a typed name won't do, or null.
export function refusal(typed: string, loops: Loop[]) {
  const name = slug(typed);
  if (name.length > MOST) {
    return `At most ${MOST} characters`;
  }
  if (loops.some((l) => l.name === name)) {
    return `@${name} exists already`;
  }
  return null;
}

// By name, numbers read as numbers (loop-2 before loop-10); a search finds by name or description. A name is found as
// its card shows it ("@ship-it") and as its words ("ship it") too.
export function findLoops(loops: Loop[], query: string) {
  const q = query.trim().toLowerCase().replace(LEADING_AT, "");
  const name = slug(q);
  return loops
    .filter(
      (l) =>
        !q ||
        l.name.includes(q) ||
        (!!name && l.name.includes(name)) ||
        l.description.toLowerCase().includes(q)
    )
    .sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
}
