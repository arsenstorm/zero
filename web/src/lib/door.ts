// `make web-live`'s door to zero-beta (vite.config.ts). zero-beta takes a socket or a pairing only from its own name and
// origin, so the dev server presents them, but for its own page alone: a request from any other page, or one that names
// no origin, is refused with 403 before it is passed on. zerod is not changed.
export const devHost = (port: number) => `zero.localhost:${port}`;

export const fromPage = (headers: { host?: string; origin?: string }, port: number) =>
  headers.host === devHost(port) && headers.origin === `http://${devHost(port)}`;
