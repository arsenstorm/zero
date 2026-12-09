// This Chrome's own floor (build-dev/web/remote-browser.md, item 4): kept in the extension's storage, set only in its
// popup. Every call passes it first, whatever Zero sends: the user's switch for agents, the user's blocked sites here,
// and the consoles this extension always refuses. Zero's lists only add to it.

import { consoles } from "./flavour.js";
import { lookOnly } from "./look.js";

/** Zero's hosted console: refused in every build, as the extension's own pages are. */
export const CONSOLES = ["console.withzero.dev"];

export const OFF =
  "The user turned agents off in this Chrome (the Zero extension's popup). Don't retry: ask the user to turn them on if the task needs this browser.";

/** The floor as kept: `agents` true (the default), false, or on until a time (ms); `blocked`, the user's sites. */
export async function floor() {
  const { floor = {} } = await chrome.storage.local.get("floor");
  return floor;
}

export function allowed(kept, now = Date.now()) {
  const agents = kept.agents ?? true;
  return agents === true || (typeof agents === "number" && now < agents);
}

/** The task as a call runs it: refused while agents are off; Zero's lists with the floor's added. */
export async function guarded(task) {
  const kept = await floor();
  if (!allowed(kept)) throw new Error(OFF);
  // The extension's own pages by their host: Chrome's is its id, Firefox's an id of its own making.
  const pages = new URL(chrome.runtime.getURL("")).host;
  const own = [...CONSOLES, ...(pages ? [pages] : []), ...(await consoles())];
  return {
    ...task,
    // Look only as zerod said it with the call, or as it said it last: either one holds, unless zerod says the user let
    // this task act here (`granted`, its card), for this call alone.
    lookOnly: task.lookOnly === true || (!task.granted && (await lookOnly())),
    blocked: [...(task.blocked || []), ...(kept.blocked || [])],
    zero: [...(task.zero || []), ...own],
  };
}
