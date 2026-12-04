const MAILTO = /^mailto:/iu;
const HTTPS = /^(?<start>https?:|\/)/iu;
const HTTP_PROTOCOL = /^https?:$/u;

// Where a link drawn from content goes (an agent's or the user's message, an ask, a pad, a Later item, a sign-in's
// page): the one rule, for every anchor and every click that opens an address. Zero's tab is never replaced.
//   page    one of Zero's own pages, opened here by the router: a route's path, this origin's address of one, zero://pad/…
//   anchor  a #heading of the page open
//   tab     another site (http, https) or mailto: a new tab, which can't reach this one
//   null    anything else (a file's path, another scheme, nothing): its words, not a link
export type Link =
  | { place: "page"; to: string }
  | { place: "anchor"; href: string }
  | { place: "tab"; href: string }
  | null;

// Zero's routes by their first part (src/routes); a path outside them is a file's, not a page's.
const routes = new Set([
  "",
  "t",
  "new",
  "inbox",
  "agents",
  "pads",
  "loops",
  "later",
  "board",
  "archived",
  "settings",
  "workspaces",
  "account",
  "diag",
]);
const pad = /^zero:\/\/pad\/(?<pad>[^#/?\s]+)(?:#(?<section>.+))?$/u;

export function linkOf(href: string | null | undefined, origin: string): Link {
  if (!href) {
    return null;
  }
  if (href.startsWith("#")) {
    return href.length > 1 ? { place: "anchor", href } : null;
  }
  const own = pad.exec(href);
  if (own) {
    return {
      place: "page",
      to: `/pads/${own[1]}${own[2] ? `#${own[2]}` : ""}`,
    };
  }
  if (MAILTO.test(href)) {
    return { place: "tab", href };
  }
  if (!HTTPS.test(href)) {
    return null;
  }
  let url: URL;
  try {
    url = new URL(href, origin);
  } catch {
    return null;
  }
  if (!HTTP_PROTOCOL.test(url.protocol)) {
    return null;
  }
  if (url.origin !== origin) {
    return { place: "tab", href: url.href };
  }
  if (routes.has(url.pathname.split("/")[1] ?? "")) {
    return { place: "page", to: url.pathname + url.search + url.hash };
  }
  // This origin's, but no page: a file Zero serves by its full address goes to a tab; a bare path is a file's on disk.
  return href.startsWith("/") ? null : { place: "tab", href: url.href };
}

// A click without an anchor (a menu's item, an editor's link): a tab of its own, which can't reach this one.
export const openTab = (href: string) => {
  open(href, "_blank", "noopener,noreferrer");
};
