// Which Zero this build of the extension serves: the app's Zero, through its native host (zerod itself). The link
// build (apps/chrome-link) puts its own file here: zerod over its link, its own name and colour for tab groups, so
// the two Zeros' tabs are told apart and neither build can reach the other's daemon.

/** The tab groups' name ("Zero: <task>") and colour. */
export const NAME = "Zero";
export const COLOR = "grey";

/** The port to Zero: Chrome's own to the native host, which relays to zerod's socket. */
export const open = () => chrome.runtime.connectNative("dev.zero.browser");

/** The popup's words while Zero isn't connected, and its page for pairing (none: Zero sets the host up). */
export const NOT_CONNECTED =
  "Open Zero, and turn the browser on in Settings › Agents.";
export const PAIR_PAGE = null;

/** This Chrome's pairing, for the popup: none to have here (null); the link build's is false or what it paired as. */
export const paired = async () => null;

/** Consoles this build refuses beyond the floor's own: none, zerod names its own. */
export const consoles = async () => [];

/** Whether the popup keeps blocked sites of its own: not here, Zero's Settings › Browsers keeps them. */
export const OWN_SITES = false;

/** A recording's bitrate: offscreen.js's own pick, by frame size; and no cap on its size as sent. */
export const recordBitrate = () => undefined;
export const RECORD_BYTES = Infinity;

/** Where a newer build of this extension is got, said in the popup: none here, Zero installs its own. */
export const UPDATES = null;
