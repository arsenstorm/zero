import { COLOR, NAME } from "./flavour.js";
import { held, heldTabs, holdOf } from "./control.js";
import { groupColor } from "./status.js";

// Each task's tabs: a tab group of its own, in a window its team shares, and any tab the user gave it from the popup.
// A tool may act only on those. Which group and window each task has is kept for the browser's session.

// Kept in local storage, so a reload of the extension remembers them; a group is trusted only if it still has its
// task's title (Chrome reuses ids after it restarts).
async function kept() {
  // The tabs the user gave too: an update of the extension reloads it, and they're still given after.
  const {
    groups = {},
    windows = {},
    titles = {},
    shared = {},
  } = await chrome.storage.local.get(["groups", "windows", "titles", "shared"]);
  return { groups, windows, titles, shared };
}

/** A task's group title: flavour.js's name, with the task's own name ("Zero · WEB-22340 verify"), else its work's reference, so two
 * tasks on one ticket (a worker and its verify) don't share a title. One another task has already gets a number. */
const title = (task, taken = []) => {
  const ticket = String(task.ticket || "").trim();
  const name = String(task.name || "").trim();
  const words = name && name !== "Zero" ? name : ticket;
  if (!words) return NAME;
  const named = `${NAME} · ${words}`;
  const base = named.length > 26 ? named.slice(0, 25) + "…" : named;
  let unique = base;
  for (let n = 2; taken.includes(unique); n++) unique = `${base} ${n}`;
  return unique;
};

// The task's state as its group's colour (status.js's groupColor), Chrome's own: grey working, blue needs the user (a
// question, an approval, an alert in one of its tabs), red blocked, purple done, cyan while the user has one of its
// tabs (control.js). Titles from before, with a state's emoji first, are still known as their task's.
const bare = (shown = "") =>
  shown.replace(/^(✋\s*)?(🚧|🙋|⛔|✅|🟡|🔴|🟢)?\s*/u, "");

/** The task's groups that still exist as its (one per window it has tabs in), the newest first. */
async function groupsOf(task, state) {
  const ids = [].concat(state.groups[task.group] ?? []);
  // An id another task lists too is no one's for sure (Chrome reuses ids after it restarts): never taken as this one's.
  const others = new Set(
    Object.entries(state.groups)
      .filter(([key]) => key !== task.group)
      .flatMap(([, list]) => [].concat(list))
  );
  const found = [];
  for (const id of ids) {
    if (others.has(id)) continue;
    const group = await exists((i) => chrome.tabGroups.get(i), id);
    if (group && bare(group.title) === state.titles[task.group])
      found.push(group);
  }
  return found.reverse();
}

/** The task's newest group, if it has one. */
async function groupOf(task, state) {
  return (await groupsOf(task, state))[0] || null;
}

/** A task's light, as zerod says it; a tab with an alert open shows its group's needs light until it's answered. */
const lights = new Map();
const alerting = new Set(); // tabs with a dialog open

export async function setLight(key, light) {
  if (light) lights.set(key, light);
  // For the popup's cards and the badge, which read them as the worker comes and goes.
  const area = chrome.storage.session ?? chrome.storage.local;
  if (light) await area.set({ lights: Object.fromEntries(lights) });
  const state = await kept();
  for (const group of await groupsOf({ group: key }, state)) {
    const tabs = await chrome.tabs.query({ groupId: group.id });
    const shown = tabs.some((t) => alerting.has(t.id))
      ? "needs"
      : lights.get(key);
    const taken = await heldTabs();
    const wanted = state.titles[key];
    const color = groupColor(
      shown,
      tabs.some((t) => taken[t.id]),
      COLOR
    );
    if (group.title !== wanted || group.color !== color)
      await chrome.tabGroups
        .update(group.id, { title: wanted, color })
        .catch(() => {});
  }
}

/** A dialog opened or closed in a tab: its group's light follows. */
export async function alerted(tabId, open) {
  if (open) alerting.add(tabId);
  else alerting.delete(tabId);
  const key = await sessionOf(tabId);
  if (key) await setLight(key, null);
}

async function exists(get, id) {
  if (id == null) return null;
  try {
    return await get(id);
  } catch {
    return null;
  }
}

/** The task's tabs: its group's, then those the user gave it. */
export async function tabsOf(task) {
  const state = await kept();
  const { shared } = state;
  const own = [];
  for (const group of (await groupsOf(task, state)).reverse())
    own.push(...(await chrome.tabs.query({ groupId: group.id })));
  const given = [];
  for (const [id, session] of Object.entries(shared)) {
    if (session !== (task.session || "zero")) continue;
    const tab = await exists((i) => chrome.tabs.get(i), Number(id));
    if (tab) given.push({ ...tab, given: true });
  }
  // Look only: the tabs the user gave the task, none it opened (before the switch went on, say).
  return task.lookOnly ? given : [...own, ...given];
}

/** How many tabs each task has open here (its groups' and those given it), by session: zerod's strip shows a task's
 * browser while it has one. Zero's own group (no task) isn't counted. */
export async function openCounts() {
  const state = await kept();
  const counts = {};
  for (const group of Object.keys(state.groups)) {
    if (group === "zero") continue;
    let open = 0;
    for (const found of await groupsOf({ group }, state))
      open += (await chrome.tabs.query({ groupId: found.id })).length;
    if (open) counts[group] = open;
  }
  for (const [id, session] of Object.entries(state.shared))
    if (await exists((i) => chrome.tabs.get(i), Number(id)))
      counts[session] = (counts[session] || 0) + 1;
  return counts;
}

/** A tab of the task's, or why not. */
export async function own(task, tabId) {
  if (typeof tabId !== "number")
    throw new Error("Which tab? browser_tabs lists this task's tabs");
  const tab = (await tabsOf(task)).find((t) => t.id === tabId);
  if (!tab)
    throw new Error(
      `Tab ${tabId} isn't this task's: browser_tabs lists its tabs`
    );
  if (await holdOf(tab.id)) throw new Error(held(tab.id));
  return tab;
}

/** A new tab for the task, in the background so the user's view stays theirs: beside the task's other tabs; else in
 * a window its team asked for; else in the user's Chrome window, the one they used last. `window` asks for a window of
 * the team's own ("own", made behind the user's) or a private one ("incognito"), from now on. */
export async function newTab(task, url = "about:blank", window = "") {
  const state = await kept();
  const groups = await groupsOf(task, state);
  const teams = await exists(
    (id) => chrome.windows.get(id),
    state.windows[task.window]
  );
  // Its newest group's window, unless the team asked for one of its own since.
  const group = groups.find((g) => !teams || g.windowId === teams.id) || null;
  let windowId;
  if (window === "own" || window === "incognito") {
    if (
      window === "incognito" &&
      !(await chrome.extension.isAllowedIncognitoAccess())
    ) {
      throw new Error(
        "Zero for Chrome isn't allowed in Incognito: the user can turn on Allow in Incognito on its card in Chrome's Extensions page"
      );
    }
    const made = await chrome.windows.create({
      url: "about:blank",
      focused: false,
      incognito: window === "incognito",
      width: 1280,
      height: 900,
    });
    windowId = made.id;
    state.windows[task.window] = windowId;
    // The window's own first tab is the task's.
    const tab = made.tabs?.[0] || (await chrome.tabs.query({ windowId }))[0];
    if (url !== "about:blank") await chrome.tabs.update(tab.id, { url });
    return grouped(task, state, tab, null);
  }
  if (group) windowId = group.windowId;
  else if (teams) windowId = teams.id;
  else
    windowId = (
      await chrome.windows
        .getLastFocused({ windowTypes: ["normal"] })
        .catch(() => null)
    )?.id;
  const tab =
    windowId == null
      ? (await chrome.windows.create({ url, focused: false })).tabs[0]
      : await chrome.tabs.create({ windowId, url, active: false });
  return grouped(task, state, tab, group);
}

/** The tab put in the task's group (made, named and lit, if it has none in that window). */
async function grouped(task, state, tab, group) {
  if (group && group.windowId === tab.windowId) {
    await chrome.tabs.group({ groupId: group.id, tabIds: [tab.id] });
  } else {
    const groupId = await chrome.tabs.group({
      tabIds: [tab.id],
      createProperties: { windowId: tab.windowId },
    });
    if (task.state) lights.set(task.group, task.state);
    // Named as the task's other groups are, so they're all known as its.
    state.titles[task.group] ??= title(
      task,
      Object.entries(state.titles)
        .filter(([key]) => key !== task.group)
        .map(([, shown]) => shown)
    );
    await chrome.tabGroups.update(groupId, {
      title: state.titles[task.group],
      color: groupColor(lights.get(task.group), false, COLOR),
    });
    state.groups[task.group] = []
      .concat(state.groups[task.group] ?? [])
      .slice(-8)
      .concat(groupId);
  }
  await chrome.storage.local.set({
    groups: state.groups,
    windows: state.windows,
    titles: state.titles,
  });
  return tab;
}

/** The task's first tab the user hasn't taken over, opened if it has none. */
export async function firstTab(task) {
  for (const tab of await tabsOf(task)) if (!(await holdOf(tab.id))) return tab;
  return newTab(task);
}

/** Gives the user's tab to a task (session), or takes it back (null). */
export async function share(tabId, session) {
  const { shared } = await kept();
  if (session) shared[tabId] = session;
  else delete shared[tabId];
  await chrome.storage.local.set({ shared });
}

export async function sharedWith(tabId) {
  return (await kept()).shared[tabId] || null;
}

/** The session driving a tab, for the page's Stop button: its group's, or the one it was given to. */
export async function sessionOf(tabId) {
  const { groups, shared } = await kept();
  if (shared[tabId]) return shared[tabId];
  const tab = await exists((i) => chrome.tabs.get(i), tabId);
  if (!tab || tab.groupId < 0) return null;
  return (
    Object.entries(groups).find(([, ids]) =>
      [].concat(ids).includes(tab.groupId)
    )?.[0] ?? null
  );
}

/** Whether the user blocked this URL's site: "bank.com" and "*.bank.com" both cover bank.com and its subdomains; a
 * pattern's port, if it names one, must be the URL's (a scheme's own when the URL names none), as zerod matches it. */
export function blocked(url, patterns = []) {
  let host, port;
  try {
    const parsed = new URL(url);
    host = parsed.hostname.toLowerCase();
    port =
      parsed.port ||
      { "http:": "80", "ws:": "80", "https:": "443", "wss:": "443" }[
        parsed.protocol
      ] ||
      "";
  } catch {
    return false;
  }
  return patterns.some((pattern) => {
    const [site, wanted] = String(pattern)
      .toLowerCase()
      .trim()
      .replace(/^\*\./, "")
      .replace(/^[a-z][a-z0-9+.-]*:\/\//, "")
      .replace(/\/.*$/, "")
      .split(":");
    return (
      site &&
      (host === site || host.endsWith("." + site)) &&
      (wanted === undefined || wanted === port)
    );
  });
}

/** Why no tool may open, read or act on Zero's own pages, said after the console's name. */
export const ZERO_PAGES =
  "a Zero console: Zero's browser tools never open, read or act on Zero's own pages, so what only the user may do there stays theirs";

/** This URL's host, if it's one of Zero's own consoles (`task.zero`, from zerod). */
export function zeroConsole(url, task) {
  return blocked(url, task.zero) ? new URL(url).host : null;
}

chrome.tabs.onRemoved.addListener((tabId) => share(tabId, null));
