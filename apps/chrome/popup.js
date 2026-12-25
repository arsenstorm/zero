// The toolbar's popup: whether Zero is connected; each task using this Chrome, its state and last step, with Take over,
// Stop and Open in Zero; this tab given to a task (or taken back; the task is told); and this Chrome's agents switch.
// Read only may be turned on here (zerod keeps it: browserLookOnlyOn), never off: letting agents act again is the
// user's, in Zero's Settings › Browsers. Every word from a task or a page goes in as text.

import {
  NOT_CONNECTED,
  OWN_SITES,
  PAIR_PAGE,
  UPDATES,
  paired,
} from "./flavour.js";
import { openCounts, share, sharedWith } from "./tabs.js";
import { allowed, floor } from "./floor.js";
import { heldTabs } from "./control.js";
import { granted, lookOnly } from "./look.js";
import { activity } from "./status.js";
import { icon } from "./icons.js";

const $ = (id) => document.getElementById(id);
const area = chrome.storage.session ?? chrome.storage.local;

const ask = (op, fields = {}) =>
  chrome.runtime.sendMessage({ type: "zero-ask", op, fields }).then((r) => {
    if (!r?.ok) throw new Error(r?.error);
    return r.result;
  });

/** An element with its class and its words as text. */
function el(tag, className = "", words = "") {
  const made = document.createElement(tag);
  if (className) made.className = className;
  if (words) made.textContent = words;
  return made;
}

function button(words, kind, onClick) {
  const made = el("button", `btn ${kind}`.trim());
  made.type = "button";
  if (kind === "danger") made.innerHTML = icon("stop", 11);
  made.append(words);
  made.addEventListener("click", onClick);
  return made;
}

const clock = (at) =>
  new Date(at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

function ago(at) {
  const minutes = Math.round((Date.now() - at) / 60000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min`;
  return clock(at);
}

function state(words, tone) {
  const pill = $("state");
  pill.className = `pill ${tone}`;
  pill.innerHTML =
    tone === "teal" ? icon("eye", 12) : '<span class="dot"></span>';
  pill.append(words);
}

let links = {};

/** Zero's page at Settings › Browsers, in a tab: where the user lets agents act again, or takes back a task's leave
 * to act here. A Zero that gives no link: its own app's link to that row. */
function openSettings() {
  chrome.tabs.create({
    url: links.settings || "zero://settings/agentBrowsers",
  });
  window.close();
}

async function draw() {
  $("mark").innerHTML = icon("mark", 16, 2);
  $("version").textContent = chrome.runtime.getManifest().version;
  const [status, pairing, look] = await Promise.all([
    chrome.runtime.sendMessage({ type: "zero-status" }),
    paired(),
    lookOnly(),
  ]);
  $("who").textContent = pairing?.name || "Zero for Chrome";
  await drawSwitch(status.connected, look);
  if (!status.connected) return drawAway(status, pairing);
  state(look ? "Read only" : "Connected", look ? "teal" : "green");
  $("here").hidden = false;
  // zerod's links into its page (browserLinks) and each task's (browserTasks' `link`): a Zero without them gives none.
  const [rows, linked, grants] = await Promise.all([
    ask("browserTasks").catch(() => []),
    ask("browserLinks").catch(() => ({})),
    look ? granted() : [],
  ]);
  links = linked || {};
  const [carded] = await Promise.all([
    drawTasks(rows, look, grants),
    drawTab(rows, look),
  ]);
  drawGrants(grants, carded);
  if (UPDATES) await drawUpdate();
}

/** Not connected: why, and the one thing to do. The link build unpaired: pairing. */
function drawAway(status, pairing) {
  const away = $("away");
  away.hidden = false;
  const openPairing = () => chrome.tabs.create({ url: PAIR_PAGE });
  const retry = async () => {
    await chrome.runtime.sendMessage({ type: "zero-reconnect" });
    setTimeout(() => location.reload(), 1200);
  };
  if (pairing === false) {
    state("Not paired", "");
    away.append(
      notice(
        "unlinked",
        "",
        "Pair this Chrome with Zero",
        "Copy a link in Zero's Settings › Browsers › Add a Chrome, then paste it on the pairing page.",
        [button("Pair", "fill", openPairing)]
      )
    );
  } else if (pairing) {
    state("Offline", "orange");
    const when = status.lastHeard
      ? `Last heard from at ${clock(status.lastHeard)}. Agents wait until it's back.`
      : status.error || "Agents wait until it's back.";
    away.append(
      notice("power", "orange", "Zero isn't answering", when, [
        button("Try again", "", retry),
        button("Pairing", "", openPairing),
      ])
    );
  } else {
    state("Not connected", "red");
    away.append(
      notice(
        "unlinked",
        "red",
        "Zero isn't running on this Mac",
        NOT_CONNECTED,
        [button("Try again", "", retry)]
      )
    );
  }
}

/** A card with an icon, a heading, a sentence and its buttons. */
function notice(mark, tone, heading, words, buttons) {
  const made = el("div", "task");
  const top = el("div", "t1");
  top.append(markOf(mark, tone), el("span", "grow", heading));
  const why = el("p", "say", words);
  why.style.padding = "4px 0 0 22px";
  made.append(top, why);
  if (buttons.length) {
    const acts = el("div", "acts");
    acts.append(...buttons);
    made.append(acts);
  }
  return made;
}

function markOf(name, tone) {
  const made = el("span", `mark ${tone}`);
  made.innerHTML = icon(name, 14);
  return made;
}

const LIGHT = {
  needs: ["Needs you", "blue"],
  blocked: ["Blocked", "red"],
  done: ["Done", "purple"],
};

/** "In this Chrome": each task with tabs here, or a tab the user took from it. Those it drew a card for, by session. */
async function drawTasks(rows, look, grants) {
  const [all, held, done, { lights = {} }, { shared = {} }] = await Promise.all(
    [
      openCounts(),
      heldTabs(),
      activity(),
      area.get("lights"),
      chrome.storage.local.get("shared"),
    ]
  );
  // Read only: a task reads only the tabs the user gave it, so only those count.
  const counts = look ? {} : all;
  if (look)
    for (const session of Object.values(shared))
      counts[session] = (counts[session] || 0) + 1;
  const holding = new Set(Object.values(held).map((hold) => hold.session));
  const keys = [...new Set([...Object.keys(counts), ...holding])];
  const byKey = Object.fromEntries(rows.map((row) => [row.session, row]));
  const mayAct = new Set(grants.map((g) => g.session));
  const list = $("tasks");
  list.replaceChildren(
    ...keys.map((key) =>
      card(key, {
        row: byKey[key],
        tabs: counts[key] || 0,
        light: lights[key],
        noted: done[key] || {},
        held: holding.has(key),
        look,
        acts: mayAct.has(key),
      })
    )
  );
  $("none").hidden = keys.length > 0;
  return new Set(keys);
}

/** What a grant leaves barred: zerod refuses scripts and uploads under it (its card says so too). */
const GRANT_LIMIT = "no scripts or uploads";

/** Read only, the tasks the user let act here: a line on each one's card, and here those without one; taken back only
 * on Zero's page (the user's op), so a link there. */
function drawGrants(grants, carded) {
  const part = $("granted");
  part.hidden = !grants.length;
  if (!grants.length) return;
  const lines = grants
    .filter((g) => !carded.has(g.session))
    .map((g) => {
      const line = el("div", "grant");
      line.append(el("span", "grow", g.task), ` may act here, ${GRANT_LIMIT}`);
      return line;
    });
  const change = el("button", "link", "Change in Settings");
  change.type = "button";
  change.addEventListener("click", openSettings);
  part.replaceChildren(...lines, change);
}

function card(key, { row, tabs, light, noted, held, look, acts: mayAct }) {
  const made = el("div", "task");
  const top = el("div", "t1");
  if (held) top.append(markOf("hand", ""));
  else if (look) top.append(markOf("eye", "teal"));
  else if (light === "needs") top.append(markOf("hand", "blue"));
  else if (light === "working" || !light) top.append(el("span", "spin"));
  else top.append(markOf("mark", light === "blocked" ? "red" : ""));
  top.append(el("span", "grow", row?.name || noted.name || "A task"));
  const [words, tone] = held
    ? ["You have a tab", ""]
    : LIGHT[light] || [`${tabs} ${tabs === 1 ? "tab" : "tabs"}`, ""];
  top.append(el("span", `pill ${tone}`, words));
  made.append(top);
  const refusedLast =
    noted.refused && (noted.refusedAt || 0) >= (noted.at || 0);
  const line = el("div", `step${refusedLast ? " bad" : ""}`);
  if (refusedLast)
    line.textContent = `${noted.refused} · ${ago(noted.refusedAt)}`;
  else if (noted.step) line.textContent = `${noted.step} · ${ago(noted.at)}`;
  else
    line.textContent =
      light === "needs"
        ? "Waiting for you in Zero"
        : look
          ? "Reading"
          : "Working";
  made.append(line);
  if (look && mayAct)
    made.append(el("div", "step", `May act here, ${GRANT_LIMIT}`));
  const acts = el("div", "acts");
  const control = (action) => async () => {
    await chrome.runtime.sendMessage({
      type: "zero-task",
      session: key,
      action,
    });
    window.close();
  };
  if (light === "needs" && row?.link)
    acts.append(
      button("Open in Zero", "fill", () =>
        chrome.tabs.create({ url: row.link })
      )
    );
  if (held) acts.append(button("Hand back", "fill", control("release")));
  else {
    if (!look) acts.append(button("Take over", "", control("hold")));
    acts.append(button("Stop", "danger", control("stop")));
  }
  made.append(acts);
  return made;
}

/** "This tab": one selector of the open tasks; a check on the one that has the tab. */
async function drawTab(rows, look) {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const web = !!tab && /^https?:/.test(tab.url || "");
  $("not-web").hidden = web;
  if (!web) return;
  const given = await sharedWith(tab.id);
  const pick = $("pick");
  const has = rows.find((row) => row.session === given);
  pick.hidden = false;
  pick.innerHTML = icon("globe", 16);
  pick.append(
    el(
      "span",
      "grow",
      has
        ? `${has.name} ${look ? "reads" : "has"} it`
        : "Give this tab to a task"
    )
  );
  pick.insertAdjacentHTML("beforeend", icon("chevron", 12));
  const list = $("rows");
  if (!rows.length) {
    pick.disabled = true;
    pick.dataset.tip = "No tasks are open in Zero";
    return;
  }
  list.replaceChildren(
    ...rows.map((row) => {
      const option = el("button", "row");
      option.type = "button";
      const tick = el("span", "tick");
      if (row.session === given) tick.innerHTML = icon("check", 16);
      option.append(tick, el("span", "grow", row.name));
      option.addEventListener("click", async () => {
        if (row.session === given) await share(tab.id, null);
        else {
          await share(tab.id, row.session);
          // zerod words it for the task: the page's title and address are only shown, never taken as words to it.
          await ask("browserGiveTab", {
            session: row.session,
            tab: tab.id,
            title: tab.title,
            url: tab.url,
          }).catch(() => {});
        }
        window.close();
      });
      return option;
    })
  );
  pick.onclick = () => {
    const open = pick.getAttribute("aria-expanded") !== "true";
    pick.setAttribute("aria-expanded", String(open));
    list.hidden = !open;
  };
}

/** Whether zerod has a newer version of this extension than this one: then where to get it. */
async function drawUpdate() {
  const { version } = await ask("extensionVersion").catch(() => ({}));
  const parts = (v) =>
    String(v || "")
      .split(".")
      .map(Number);
  const [theirs, ours] = [
    parts(version),
    parts(chrome.runtime.getManifest().version),
  ];
  const newer = theirs.findIndex((n, i) => n !== (ours[i] || 0));
  if (!version || newer < 0 || theirs[newer] < (ours[newer] || 0)) return;
  $("update").replaceChildren(
    notice("update", "", `Version ${version} is ready`, UPDATES, [])
  );
  $("update").hidden = false;
}

const ACT_REASON = "Let agents act from Zero's Settings › Browsers";
const LOOK_REASON = "Turn on Read only in Zero's Settings › Browsers";

/** This Chrome's switch. Off is the floor's own (floor.js); Read only is zerod's, on from here only; Act again only
 * from Zero's page. "For 1 hour": agents act until a time, then the floor turns them off. */
async function drawSwitch(connected, look) {
  const kept = await floor();
  const save = (change) =>
    chrome.storage.local
      .set({ floor: { ...kept, ...change } })
      .then(() => location.reload());
  const on = allowed(kept);
  const picked = on ? (look ? "look" : "act") : "off";
  const [act, eye, off] = [$("act"), $("look"), $("off")];
  eye.innerHTML = icon("eye", 12, 2);
  eye.append("Read only");
  for (const [b, name] of [
    [act, "act"],
    [eye, "look"],
    [off, "off"],
  ])
    b.setAttribute("aria-pressed", String(picked === name));
  if (look) {
    act.setAttribute("aria-disabled", "true");
    act.dataset.tip = ACT_REASON;
    act.setAttribute("aria-label", `Act: ${ACT_REASON}`);
    act.onclick = openSettings;
  } else act.onclick = () => save({ agents: true });
  off.onclick = () => save({ agents: false });
  eye.onclick = async () => {
    if (look) return on ? null : save({ agents: true });
    if (!connected) return void (eye.dataset.tip = LOOK_REASON);
    try {
      await ask("browserLookOnlyOn");
      if (!on)
        await chrome.storage.local.set({ floor: { ...kept, agents: true } });
      // zerod's word comes back as browserLookOnly (look.js): the popup draws again when it's kept.
      chrome.storage.onChanged.addListener(
        (changes) => changes.lookOnly && location.reload()
      );
    } catch {
      eye.dataset.tip = LOOK_REASON;
      openSettings();
    }
  };
  const hour = $("hour");
  const until =
    typeof kept.agents === "number" && on ? new Date(kept.agents) : null;
  hour.innerHTML = icon("clock", 12, 2);
  if (until) hour.append(`Until ${clock(until)}`);
  hour.setAttribute("aria-pressed", String(!!until));
  hour.dataset.tip = until ? "Keep agents on" : "Act for 1 hour, then off";
  hour.setAttribute("aria-label", hour.dataset.tip);
  hour.hidden = !!look;
  hour.onclick = () => save({ agents: until ? true : Date.now() + 3600_000 });
  if (!OWN_SITES) return;
  const blocked = $("blocked");
  $("sites").hidden = false;
  blocked.value = (kept.blocked || []).join("\n");
  blocked.onchange = () =>
    chrome.storage.local.set({
      floor: { ...kept, blocked: blocked.value.split(/\s+/).filter(Boolean) },
    });
}

draw()
  .catch(() => {})
  .finally(() => document.body.classList.add("drawn"));
