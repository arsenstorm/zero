// The toolbar's popup: whether Zero is connected, and the user's tab given to a task (or taken back). The task is told.

import { NOT_CONNECTED, PAIR_PAGE } from "./flavour.js";
import { share, sharedWith } from "./tabs.js";

const ask = (op, fields = {}) =>
  chrome.runtime.sendMessage({ type: "zero-ask", op, fields }).then((r) => {
    if (!r?.ok) throw new Error(r?.error);
    return r.result;
  });

async function draw() {
  const { connected } = await chrome.runtime.sendMessage({
    type: "zero-status",
  });
  const state = document.getElementById("state");
  state.textContent = connected ? "Connected" : "Not connected";
  state.className = "state " + (connected ? "on" : "off");
  const about = document.getElementById("about");
  if (PAIR_PAGE) {
    const pair = document.getElementById("pair");
    pair.hidden = false;
    pair.textContent = connected ? "Pairing…" : "Pair with Zero…";
    pair.onclick = () => chrome.tabs.create({ url: PAIR_PAGE });
  }
  if (!connected) {
    about.textContent = NOT_CONNECTED;
    return;
  }
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab || !/^https?:/.test(tab.url || "")) {
    about.textContent =
      "Agents use their own tabs. Open a web page to give one to a task.";
    return;
  }
  const given = await sharedWith(tab.id);
  // The open tasks, each its session and name: zerod says nothing more to the extension.
  const rows = await ask("browserTasks");
  about.textContent = given
    ? "A task can use this tab. Pick it again to take the tab back."
    : "A task you pick can use this tab, and is told so.";
  document.getElementById("heading").hidden = false;
  const list = document.getElementById("tasks");
  list.replaceChildren(
    ...rows.map((row) => {
      const button = document.createElement("button");
      button.className = "task";
      button.innerHTML = `<span class="title"></span>${row.session === given ? '<span class="tick">✓</span>' : ""}`;
      button.querySelector(".title").textContent = row.name;
      button.addEventListener("click", async () => {
        if (row.session === given) {
          await share(tab.id, null);
        } else {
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
      return button;
    })
  );
  if (!rows.length) about.textContent = "No tasks are open in Zero.";
}

draw();
