// Zero for Chrome's service worker: the connection to Zero (flavour.js: the native host, which is zerod, or the link
// build's link), and each call a task makes, run by tools.js. An open port keeps the worker alive; an alarm reconnects
// it if it ever drops.

import { letGo, run, stopped } from "./tools.js";
import { blocked, openCounts, sessionOf, setLight, tabsOf } from "./tabs.js";
import { event, useZero } from "./cdp.js";
import { open } from "./flavour.js";
import { floor, guarded } from "./floor.js";
import { heldTabs, holdOf, noted, setHeld, setStopped } from "./control.js";
import { lookOnly, setGranted, setLookOnly } from "./look.js";
import {
  noteRefused,
  noteStep,
  refusedWords,
  stepWords,
  zerodRefusedWords,
} from "./status.js";
import { drawBadge } from "./badge.js";

/** Which browser this is: Firefox has the extension too, its debugger commands done by Zero. */
const BROWSER = navigator.userAgent.includes("Firefox/") ? "Firefox" : "Chrome";

let port = null;
// Why the port last ended, as the link build's link says it (the native port says nothing); when Zero was last heard.
let lastError = null;
let lastHeard = 0;
const connected = () => !!port && port.up !== false;
const badge = () => drawBadge(connected()).catch(() => {});
let wait = 1000;
let asked = 0;
const replies = new Map();

async function deviceId() {
  const { device } = await chrome.storage.local.get("device");
  if (device) return device;
  const id = BROWSER.toLowerCase() + "-" + crypto.randomUUID().slice(0, 8);
  await chrome.storage.local.set({ device: id });
  return id;
}

/** The port gone: what waited on it fails. */
function dropped() {
  lastError = port?.error || null;
  port = null;
  toldTabs = null;
  for (const [, { fail }] of replies) fail(new Error("Zero went away"));
  replies.clear();
  badge();
}

async function connect() {
  if (port) return;
  let opened;
  try {
    opened = port = open();
  } catch (error) {
    port = null;
    return retry();
  }
  port.onMessage.addListener(received);
  port.onDisconnect.addListener(() => {
    // Read, so Chrome doesn't report it as unchecked: the host ending is expected (Zero restarting, Chrome reloading us).
    void chrome.runtime.lastError;
    dropped();
    retry();
  });
  const id = await deviceId();
  // A new connection: zerod tells its grants after the hello when there are any (a zerod restarted has none).
  await setGranted([]);
  // Its kept Look only: paired again (a new key), zerod has no word for it, and this keeps it on (it never turns it off).
  const kept = await lookOnly();
  // Ended (and maybe another opened) while the id was read.
  if (port !== opened) return;
  port.postMessage({
    type: "hello",
    id,
    name: BROWSER,
    version: chrome.runtime.getManifest().version,
    lookOnly: kept,
  });
  wait = 1000;
  countTabs();
  badge();
}

// How many tabs each task has open here, told to zerod after the hello and as they change, only when they do: the task
// page's strip shows this browser while the task has a tab in it.
let toldTabs = null;
let counting = null;
function countTabs() {
  clearTimeout(counting);
  counting = setTimeout(async () => {
    if (!port) return;
    const tabs = await openCounts();
    badge();
    const said = JSON.stringify(tabs);
    if (said !== toldTabs)
      ask("browserOpenTabs", { tabs }).then(
        () => (toldTabs = said),
        () => {}
      );
  }, 300);
}

function retry() {
  setTimeout(connect, wait);
  wait = Math.min(wait * 2, 30000);
}

async function received(message) {
  lastHeard = Date.now();
  if (message.type === "call") {
    const { call, tool, args = {}, task = {} } = message;
    const key = task.group || task.session;
    const name = tool?.startsWith("browser_") ? tool : `browser_${tool}`;
    try {
      const result = await run(tool, args, await guarded(task));
      const step = stepWords(name, args);
      await noteStep(key, task.name, step).catch(() => {});
      if (step && typeof args.tabId === "number") tell(args.tabId, { step });
      port?.postMessage({ type: "answer", call, result });
    } catch (error) {
      const refused = refusedWords(error);
      await noteRefused(key, task.name, refused).catch(() => {});
      if (typeof args.tabId === "number") tell(args.tabId, { refused });
      port?.postMessage({
        type: "answer",
        call,
        error: String(error?.message || error),
      });
    }
  } else if (message.type === "cdp") {
    event(message.tabId, message.method, message.params);
  } else if (message.type === "state") {
    setLight(message.session, message.state).then(badge, () => {});
  } else if (message.type === "refused") {
    // A call zerod refused before it came here: on its task's card.
    noteRefused(message.session, null, zerodRefusedWords(message)).catch(
      () => {}
    );
  } else if (message.type === "control") {
    controlled(message.session, message.action).catch(() => {});
  } else if (message.type === "lookOnly") {
    setLookOnly(message.on).then(badge, () => {});
  } else if (message.type === "granted") {
    setGranted(message.tasks).catch(() => {});
  } else if (message.type === "reply") {
    const waiting = replies.get(message.id);
    replies.delete(message.id);
    if (!waiting) return;
    if (message.ok) waiting.done(message.result);
    else waiting.fail(new Error(message.error || "Zero refused"));
  }
}

/** One request to zerod (its socket's ops: board, interrupt, notify…). */
export function ask(op, fields = {}) {
  return new Promise((done, fail) => {
    if (!port) return fail(new Error("Zero isn't connected"));
    const id = ++asked;
    replies.set(id, { done, fail });
    port.postMessage({ type: "request", id, request: { op, ...fields } });
  });
}

useZero(ask);

// From the popup and the page's Stop button.
chrome.runtime.onMessage.addListener((message, sender, answer) => {
  if (message.type === "zero-status") {
    // A link still shaking hands isn't connected yet (`up`); Chrome's native port has no such state.
    answer({ connected: connected(), error: lastError, lastHeard });
    return;
  }
  // The link build's pairing page: paired (or unpaired) just now, so the link starts again at once.
  if (message.type === "zero-reconnect") {
    port?.disconnect();
    port = null;
    wait = 1000;
    connect();
    answer(true);
    return;
  }
  if (message.type === "zero-ask") {
    ask(message.op, message.fields).then(
      (result) => answer({ ok: true, result }),
      (error) => answer({ ok: false, error: String(error.message) })
    );
    return true;
  }
  if (message.type === "zero-stop" && sender.tab) {
    stopped(sender.tab.id).then((session) => session && stopTask(session));
  }
  if (message.type === "zero-take" && sender.tab) takeOver(sender.tab.id);
  // The popup's buttons on a task's card: Take over (all its tabs), Hand back, Stop.
  if (
    message.type === "zero-task" &&
    !sender.tab &&
    ["hold", "release", "stop"].includes(message.action)
  )
    controlled(message.session, message.action).then(
      () => answer(true),
      () => answer(false)
    );
  if (message.type === "zero-task") return true;
  if (message.type === "zero-handback" && sender.tab) handBack(sender.tab.id);
});

// Stop and Take over (control.js): here first, so they hold with Zero away; then Zero is told, in its own words.

/** A site the user blocks in this browser: nothing of it is told to a task. */
async function hiding() {
  const patterns = (await floor()).blocked || [];
  return (url) => blocked(url, patterns);
}

async function stopTask(session) {
  await setStopped(session, true);
  for (const tab of await tabsOf({ session, group: session })) {
    await letGo(tab.id);
    chrome.tabs
      .sendMessage(tab.id, { type: "zero-driving", name: null })
      .catch(() => {});
  }
  ask("browserStop", { session }).catch(() => {});
}

async function takeOver(tabId) {
  const session = await sessionOf(tabId);
  if (!session || (await holdOf(tabId))) return;
  await setHeld(tabId, { session, at: Date.now(), visited: [], opened: [] });
  await letGo(tabId);
  chrome.tabs
    .sendMessage(tabId, { type: "zero-held", on: true })
    .catch(() => {});
  setLight(session, null).catch(() => {});
  const tab = await chrome.tabs.get(tabId).catch(() => null);
  const shown =
    tab && !(await hiding())(tab.url) ? { title: tab.title, url: tab.url } : {};
  ask("browserHeld", { session, tab: tabId, ...shown }).catch(() => {});
}

async function handBack(tabId, closed = false) {
  const hold = await holdOf(tabId);
  if (!hold) return;
  await setHeld(tabId, null);
  setLight(hold.session, null).catch(() => {});
  const tab = closed ? null : await chrome.tabs.get(tabId).catch(() => null);
  if (tab)
    chrome.tabs
      .sendMessage(tabId, { type: "zero-held", on: false })
      .catch(() => {});
  const shown =
    tab && !(await hiding())(tab.url) ? { title: tab.title, url: tab.url } : {};
  const { visited = [], opened = [] } = hold;
  ask("browserHandBack", {
    session: hold.session,
    tab: tabId,
    ...shown,
    visited,
    opened,
    closed,
  }).catch(() => {});
}

/** The task page's strip, through zerod: Stop, Take over (all the task's tabs), Hand back, and the user's own message
 * after a Stop (`resume`). */
async function controlled(session, action) {
  if (action === "resume") return setStopped(session, false);
  if (action === "stop") return stopTask(session);
  if (action === "hold")
    for (const tab of await tabsOf({ session, group: session }))
      await takeOver(tab.id);
  if (action === "release")
    for (const [id, hold] of Object.entries(await heldTabs()))
      if (hold.session === session) await handBack(Number(id));
}

// Where a held tab goes, for its hand back; its pill shown again on each page; the hold ends when the tab closes.
// Zero Browser's tools page has no webNavigation: there the summary is the tab's last page only.
chrome.webNavigation?.onCommitted.addListener(
  async ({ tabId, frameId, url }) => {
    if (frameId === 0 && (await holdOf(tabId)))
      noted(tabId, "visited", url, await hiding());
  }
);
chrome.webNavigation?.onCompleted.addListener(async ({ tabId, frameId }) => {
  if (frameId === 0 && (await holdOf(tabId)))
    chrome.tabs
      .sendMessage(tabId, { type: "zero-held", on: true })
      .catch(() => {});
});
chrome.webNavigation?.onCreatedNavigationTarget.addListener(
  async ({ sourceTabId, url }) => {
    if (await holdOf(sourceTabId))
      noted(sourceTabId, "opened", url, await hiding());
  }
);
chrome.tabs.onRemoved?.addListener(
  (tabId) => (handBack(tabId, true), countTabs())
);
chrome.tabs.onCreated?.addListener(countTabs);
chrome.tabs.onUpdated?.addListener(
  (tabId, change) => "groupId" in change && countTabs()
);
chrome.storage.onChanged?.addListener((changes) => {
  if (changes.groups || changes.shared) countTabs();
  if (changes.floor || changes.lookOnly) badge();
});

/** The page's card in a tab: the task's last step there, or what was refused. */
function tell(tabId, words) {
  chrome.tabs
    ?.sendMessage(tabId, { type: "zero-step", ...words })
    .catch(() => {});
}

// An unpacked extension isn't reloaded when its files change: when Zero installs a newer one, it reloads itself.
async function updated() {
  try {
    const onDisk = await (
      await fetch(chrome.runtime.getURL("manifest.json"), { cache: "no-store" })
    ).json();
    if (onDisk.version !== chrome.runtime.getManifest().version)
      chrome.runtime.reload();
  } catch {}
}

// A link not up since the last alarm is dropped and started again, whatever it waits on (the native port has no `up`).
let notUp = null;
chrome.alarms.create("zero-reconnect", { periodInMinutes: 1 });
chrome.alarms.onAlarm.addListener(() => {
  if (port && port.up === false && port === notUp) {
    port.disconnect();
    dropped();
    wait = 1000;
  }
  notUp = port?.up === false ? port : null;
  connect();
  updated();
});
chrome.runtime.onStartup.addListener(connect);
chrome.runtime.onInstalled.addListener(connect);
connect();
