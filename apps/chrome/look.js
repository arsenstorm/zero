// Look only (Zero's Settings › Browsers): a browser the user lets agents read, never act in. zerod refuses an acting
// call before it gets here (browser.rs's `acts`, the same list); this is the extension's own check, on top of it.

/** Whether a call acts (or opens a tab of the task's own): everything but reading a page, its screenshots, zoom and
 * scrolling, its console and network, recording it, and giving a tab back. A batch acts if any step does; a tool not
 * named here acts. `name` as run() resolves it (tools.js's ALIASES, the browser_ prefix). */
export function acts(name, args = {}, resolve = (n) => n) {
  switch (name) {
    case "browser_batch":
      return (args.actions || []).some(({ name: step, input }) =>
        acts(resolve(step), input || {}, resolve)
      );
    case "browser_tabs":
      return !!args.createIfEmpty;
    case "browser_computer":
      return !["screenshot", "zoom", "scroll", "scroll_to", "wait"].includes(
        args.action
      );
    case "browser_read":
    case "browser_find":
    case "browser_text":
    case "browser_console":
    case "browser_network":
    case "browser_record":
    case "browser_tab_close":
    case "browser_list":
    case "browser_select":
      return false;
    default:
      return true;
  }
}

/** Whether a call runs a script in the page or uploads the user's files (or a batch has such a step): refused in a
 * Look only browser even under the user's grant (browser.rs's `scripts`, which refuses it first). */
export function scripts(name, args = {}, resolve = (n) => n) {
  if (name === "browser_batch")
    return (args.actions || []).some(({ name: step, input }) =>
      scripts(resolve(step), input || {}, resolve)
    );
  return name === "browser_js" || name === "browser_upload";
}

/** Whether a navigation goes to a web page or a blank one (browser.rs's `web_page`): http, https (no scheme reads as
 * https; "localhost:8080" is a host and port) or about:blank. A granted call in a Look only browser goes nowhere else. */
export function webPage(url = "") {
  const found = /^([a-z][a-z0-9+.-]*):(.?)/i.exec(url.trim());
  if (!found || /\d/.test(found[2])) return true;
  const scheme = found[1].toLowerCase();
  return (
    scheme === "http" ||
    scheme === "https" ||
    url.trim().toLowerCase() === "about:blank"
  );
}

/** Why, in zerod's words (browser.rs's look_only_words). */
export const LOOK_ONLY =
  "This browser is Look only: the user lets agents read the tabs they give them here, never act in it (click, type, navigate, open tabs, fill forms, run scripts). Read with browser_read, browser_text, browser_find or a screenshot; never use a credential you see here (a sign-in link, a token, a one-time URL) elsewhere unless the user asks. If the task must act, ask the user to do that step themselves, or to turn Look only off for this browser in Zero's Settings › Browsers.";

/** zerod's word on the switch, kept so it holds across the worker's restarts: on until zerod says off. */
export async function setLookOnly(on) {
  await chrome.storage.local.set({ lookOnly: !!on });
}

export async function lookOnly() {
  const { lookOnly = false } = await chrome.storage.local.get("lookOnly");
  return lookOnly;
}

/** zerod's word on the tasks the user let act here though it's Look only (their cards), the latest, for the popup:
 * `[{session, task}]`, anything else dropped. */
export async function setGranted(tasks) {
  const kept = (Array.isArray(tasks) ? tasks : [])
    .filter((t) => typeof t?.session === "string" && typeof t.task === "string")
    .map(({ session, task }) => ({ session, task }));
  await chrome.storage.local.set({ granted: kept });
}

export async function granted() {
  const { granted = [] } = await chrome.storage.local.get("granted");
  return granted;
}
