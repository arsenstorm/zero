// The beta build's flavour (apps/chrome/flavour.js is the work Zero's): zero-beta over the link, never the native
// host, and tab groups of its own name and colour, so the two Zeros' tabs are told apart.
import { linkPort, recordBitrate } from "./link.js";
import { pairing } from "./pairing.js";

export const NAME = "Zero β";
export const COLOR = "blue";

export const open = () => linkPort();

export const NOT_CONNECTED =
  "Pair this Chrome with zero-beta: in zero-beta's page, Settings › Devices › Add a browser extension, then paste its link here.";
export const PAIR_PAGE = "pair.html";

/** The popup keeps this Chrome's blocked sites: zero-beta may be on another machine. */
export const OWN_SITES = true;

/** zero-beta's own page, at the port this Chrome paired by: refused whatever zero-beta's list says. */
export async function consoles() {
  const kept = await pairing.get();
  return kept ? [`127.0.0.1:${kept.local}`, `localhost:${kept.local}`] : [];
}

/** Recordings at a bitrate a link's line can carry, and refused past 40 MB as sent (link.js). */
export { recordBitrate };
export const RECORD_BYTES = 40 << 20;

/** zero-beta hands out its own build (extensionZip): the popup says so when that one is newer. */
export const UPDATES = "Download it in zero-beta's page, Settings › Browsers, and load it again in chrome://extensions.";
