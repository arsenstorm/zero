import type { Device } from "./settings";

const URL_SCHEME = /^[a-z][a-z0-9+.-]*:\/\//u;
const WILDCARD_HOST = /^\*\./u;
const PATH_END = /[/?#]/u;
const HOST_PORT = /^[^\s:@]+(?<port>:\d+)?$/u;

// The browsers a task can use in zerod: the paired Zero extensions, in the user's order (Settings › Browsers),
// those not in it after, as paired. zerod's rule for the default (browser.rs, job 3): the first in the order, connected
// or not (a task is refused rather than moved); with none of the order still paired, the first paired one in zerod's list of
// the connected (browser.rs `choice`).
export const extensions = (devices: Device[], order: string[] = []) => {
  const paired = devices.filter((d) => d.kind === "extension");
  const at = (d: Device) =>
    order.includes(d.key) ? order.indexOf(d.key) : order.length;
  return paired
    .map((d, n) => ({ d, n }))
    .sort((a, b) => at(a.d) - at(b.d) || a.n - b.n)
    .map(({ d }) => d);
};

export const defaultBrowser = (
  ordered: Device[],
  order: string[] | undefined,
  connected: string[]
) =>
  ordered.find((d) => order?.includes(d.key)) ??
  ordered.find(
    (d) => d.key === connected.find((id) => ordered.some((o) => o.key === id))
  );

// Made the default: first in the order, the rest as they were.
export const firstOf = (ordered: Device[], key: string) => [
  key,
  ...ordered.map((d) => d.key).filter((k) => k !== key),
];

// One place up (-1) or down (1) in the order; at an end, as it was.
export const moved = (ordered: Device[], key: string, by: -1 | 1) => {
  const keys = ordered.map((d) => d.key);
  const at = keys.indexOf(key);
  const to = at + by;
  if (at < 0 || to < 0 || to >= keys.length) {
    return keys;
  }
  [keys[at], keys[to]] = [keys[to], keys[at]];
  return keys;
};

// Whether zerod takes a browser picked for a task (browserPick, start's `browser`): its `browsers` rows say
// `connected` since the same change. Before it, nothing is offered that it would drop.
export const takesPicks = (rows: { connected?: boolean }[]) =>
  rows.some((b) => b.connected !== undefined);

// A blocked site as typed, as zerod matches it (browser.rs `blocked`): its host, and its port if it names one. The
// scheme, the path and a leading "*." change nothing there, so they aren't kept. Null for what is no host.
export function siteOf(typed: string): string | null {
  const site = typed
    .trim()
    .toLowerCase()
    .replace(URL_SCHEME, "")
    .replace(WILDCARD_HOST, "")
    .split(PATH_END)[0];
  return HOST_PORT.test(site) ? site : null;
}

// How often a list of browsers is read by the clock. zerod says when they change (the `browsers` event, c2a09bef): once
// one came, never. Until then this may be a zerod from before the event, so the list is still read, seldom.
// ponytail: a zerod with the event and no change yet is read every 15 s too; a word in `hello` for what zerod sends
// would end that.
export const browsersEvery = (seen: number | undefined) =>
  seen ? null : 15_000;
