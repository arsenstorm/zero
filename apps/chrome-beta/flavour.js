// The beta build's flavour (apps/chrome/flavour.js is the work Zero's): zero-beta over the link, never the native
// host, and tab groups of its own name and colour, so the two Zeros' tabs are told apart.
import { linkPort } from "./link.js";
import { pairing } from "./pairing.js";

export const NAME = "Zero β";
export const COLOR = "blue";

export const open = () => linkPort();

export const NOT_CONNECTED =
  "Pair this Chrome with zero-beta: in zero-beta's page on this Mac, Settings › Devices › Add a browser extension.";
export const PAIR_PAGE = "pair.html";

/** The popup keeps this Chrome's blocked sites: zero-beta may be on another machine. */
export const OWN_SITES = true;

/** zero-beta's own page, at the port this Chrome paired by: refused whatever zero-beta's list says. */
export async function consoles() {
  const kept = await pairing.get();
  return kept ? [`127.0.0.1:${kept.local}`, `localhost:${kept.local}`] : [];
}
