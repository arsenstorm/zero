// Loops, as zerod keeps them (loops.rs): named instructions an agent follows when a message names one as @name.

export type LoopUse = { session: string; role: string; at: number };
export type Loop = { name: string; description: string; body: string; workspace: string; children: string[]; uses: LoopUse[] };

// The longest name, as the Mac's LoopName.most.
export const MOST = 60;

// The name a typed one becomes, as the Mac's LoopName.slug: lower case ASCII letters and digits, each run of anything
// else one hyphen, none at either end.
export function slug(typed: string) {
  return typed
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

// Why a typed name won't do, or null.
export function refusal(typed: string, loops: Loop[]) {
  const name = slug(typed);
  if (name.length > MOST) return `At most ${MOST} characters`;
  if (loops.some((l) => l.name === name)) return `@${name} exists already`;
  return null;
}

// By name, numbers read as numbers (loop-2 before loop-10); a search finds by name or description.
export function findLoops(loops: Loop[], query: string) {
  const q = query.trim().toLowerCase();
  return loops
    .filter((l) => !q || l.name.includes(q) || l.description.toLowerCase().includes(q))
    .sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
}
