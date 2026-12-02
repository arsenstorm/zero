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

$("unpair").addEventListener("click", async () => {
  await pairing.remove();
  await chrome.runtime.sendMessage({ type: "zero-reconnect" });
  $("state").textContent = "Unpaired. Remove it in zero-beta's Settings › Devices too.";
  draw();
});

draw();
