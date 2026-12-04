// A request from the page, as JSON: each field read for what it must be, never assumed (as account.ts reads its own).
export type Json = Record<string, unknown>;

const isJson = (value: unknown): value is Json =>
  typeof value === "object" && value !== null && !Array.isArray(value);

// A field as text; left out (or null), "".
export const textOf = (r: Json, key: string) => String(r[key] ?? "");
// A field that may be left out: its text, else undefined.
export function maybeTextOf(r: Json, key: string): string | undefined {
  const value = r[key];
  return typeof value === "string" ? value : undefined;
}
// A field that must be a list of text; left out, undefined.
export function textsOf(r: Json, key: string): string[] | undefined {
  const value = r[key];
  return Array.isArray(value) ? value.map(String) : undefined;
}
// A field that holds an object (a tool's `args`); left out or not one, empty.
export function fieldsOf(r: Json, key: string): Json {
  const value = r[key];
  return isJson(value) ? value : {};
}
// A field that holds a list of objects (an MCP server's env); left out, empty.
export function recordsOf(r: Json, key: string): Json[] {
  const value = r[key];
  return Array.isArray(value) ? value.filter(isJson) : [];
}
// A field that must be one of `allowed` (a state, a kind): anything else refused, as zerod's serde refuses it.
export function oneOf<T extends string>(
  r: Json,
  key: string,
  allowed: readonly T[]
): T {
  const found = allowed.find((a) => a === r[key]);
  if (found === undefined) {
    throw new Error(`${key}: one of ${allowed.join(", ")} expected`);
  }
  return found;
}
