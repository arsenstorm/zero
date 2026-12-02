// The beta build's pairing page. Pairing starts only here, from a link the user pasted: a web page never pairs this
// Chrome (it would pair it with its own daemon, which would then drive the user's sessions).

import { newKey } from "./link.js";
import { pairing, parseLink } from "./pairing.js";

const $ = (id) => document.getElementById(id);
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const status = () => chrome.runtime.sendMessage({ type: "zero-status" });

async function draw() {
  const kept = await pairing.get();
  $("form").hidden = !!kept;
  $("paired").hidden = !kept;
  if (!kept) {
    const { os } = await chrome.runtime.getPlatformInfo();
    $("name").value ||= `Chrome on ${{ mac: "macOS", win: "Windows", linux: "Linux", cros: "ChromeOS" }[os] || os}`;
    $("about").hidden = false;
    return;
  }
  $("about").hidden = true;
  const { connected, error } = await status();
  $("state").textContent = connected
    ? `Paired as “${kept.name}” with zero-beta. Its agents can use this Chrome.${kept.relay ? "" : " It reaches zero-beta on this machine only: for a Chrome elsewhere, start zero-beta with --relay and pair again."}`
    : `Paired as “${kept.name}”, not connected now. ${error || ""}`;
}

$("form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const link = parseLink($("link").value);
  const name = $("name").value.trim().replace(/\s+/g, " ");
  if (!link) return void ($("state").textContent = "That isn't a pair link from zero-beta's page: copy it again.");
  if (!name) return void ($("state").textContent = "Give this Chrome a name.");
  $("pair").disabled = true;
  $("state").textContent = "Pairing…";
  await pairing.put({ ...link, ...(await newKey()), name });
  await chrome.runtime.sendMessage({ type: "zero-reconnect" });
  for (let i = 0; i < 40; i++) {
    await sleep(250);
    const { connected, error } = await status();
    if (connected) break;
    if (error && !(await pairing.get())) {
      $("state").textContent = error;
      $("pair").disabled = false;
      return;
    }
  }
  $("pair").disabled = false;
  $("link").value = "";
  draw();
});

// zero-beta removes this Chrome's device, then the key is forgotten here. Removed, zero-beta closes the link at once,
// so its answer may not come: a link that was up going away is the removal.
$("unpair").addEventListener("click", async () => {
  const kept = await pairing.get();
  if (!kept) return draw();
  $("unpair").disabled = true;
  const { connected } = await status();
  const asked = connected
    ? await chrome.runtime.sendMessage({ type: "zero-ask", op: "removeDevice", fields: { key: kept.publicKey } })
    : { ok: false, error: "zero-beta isn't connected" };
  const removed = asked.ok || (connected && asked.error === "Zero went away");
  await pairing.remove();
  await chrome.runtime.sendMessage({ type: "zero-reconnect" });
  $("unpair").disabled = false;
  $("state").textContent = removed
    ? "Unpaired: zero-beta no longer lists this Chrome."
    : `Unpaired here only: ${asked.error}. Remove it in zero-beta's Settings › Devices.`;
  draw();
});

draw();
