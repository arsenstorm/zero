// The link build's flavour (apps/chrome/flavour.js is the app's Zero's): zerod over the link, never the native
// host, and tab groups of its own name and colour, so the two Zeros' tabs are told apart.
import { linkPort, recordBitrate } from "./link.js";
import { pairing } from "./pairing.js";

export const NAME = "Zero";
export const COLOR = "blue";

export const open = () => linkPort();

export const NOT_CONNECTED =
  "Pair this Chrome with Zero: in Zero's page, Settings › Devices › Add a browser extension, then paste its link here.";
export const PAIR_PAGE = "pair.html";

/** This Chrome's pairing, for the popup: false until it's paired, then what it paired as (its name). */
export const paired = async () => (await pairing.get()) || false;

/** The popup keeps this Chrome's blocked sites: zerod may be on another machine. */
export const OWN_SITES = true;

/** zerod's own page, at the port this Chrome paired by: refused whatever zerod's list says. */
export async function consoles() {
  const kept = await pairing.get();
  return kept ? [`127.0.0.1:${kept.local}`, `localhost:${kept.local}`] : [];
}

/** Recordings at a bitrate a link's line can carry, and refused past 40 MB as sent (link.js). */
export { recordBitrate };
export const RECORD_BYTES = 40 << 20;

/** zerod hands out its own build (extensionZip): the popup says so when that one is newer. Loaded from the folder
 * the install puts it in, this build reloads itself instead (link.js, reloadFor). */
export const UPDATES =
  "On the Mac with Zero, load it unpacked from ~/.local/share/zero/chrome in chrome://extensions: it updates itself there. Elsewhere, download it in Zero's page, Settings › Browsers.";
