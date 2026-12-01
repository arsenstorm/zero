// The beta build's flavour (apps/chrome/flavour.js is the work Zero's): zero-beta over the link, never the native
// host, and tab groups of its own name and colour, so the two Zeros' tabs are told apart.
import { linkPort } from "./link.js";

export const NAME = "Zero β";
export const COLOR = "blue";

export const open = () => linkPort();

export const NOT_CONNECTED =
  "Pair this Chrome with zero-beta: in zero-beta's page on this Mac, Settings › Devices › Add a browser extension.";
export const PAIR_PAGE = "pair.html";
