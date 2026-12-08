// The toolbar's button: Chrome's badge (status.js's badgeOf) and its icon, the mark, the eye for Look only, or the
// mark dimmed while agents are off or Zero isn't connected. Its title says the same in words. Zero Browser has no
// toolbar: there it does nothing.

import { badgeOf } from "./status.js";
import { allowed, floor } from "./floor.js";
import { lookOnly } from "./look.js";
import { openCounts } from "./tabs.js";

const EYE =
  "M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0";

/** The icon at `size` px: the eye drawn, or the mark's own picture, dimmed. Null where there's no canvas. */
async function picture(kind, size) {
  if (typeof OffscreenCanvas === "undefined") return null;
  const canvas = new OffscreenCanvas(size, size);
  const g = canvas.getContext("2d");
  if (kind === "eye") {
    g.scale(size / 24, size / 24);
    g.strokeStyle = "#80868b"; // Chrome's own icon grey, seen on light and dark toolbars
    g.lineWidth = 2;
    g.lineCap = g.lineJoin = "round";
    g.stroke(new Path2D(EYE));
    g.beginPath();
    g.arc(12, 12, 3, 0, Math.PI * 2);
    g.stroke();
  } else {
    const bytes = await (
      await fetch(chrome.runtime.getURL(`icons/${size}.png`))
    ).blob();
    g.globalAlpha = 0.4;
    g.drawImage(await createImageBitmap(bytes), 0, 0, size, size);
  }
  return g.getImageData(0, 0, size, size);
}

const TITLES = {
  "!": "Zero: not connected",
  off: "Zero: agents are off in this Chrome",
};

let shown = null;
/** Draws the button as things are now; only what changed. */
export async function drawBadge(connected) {
  const action = chrome.action;
  if (!action?.setBadgeText) return;
  const kept = await floor();
  const look = await lookOnly();
  const area = chrome.storage.session ?? chrome.storage.local;
  const { lights = {} } = await area.get("lights");
  const counts = connected ? await openCounts() : {};
  const badge = badgeOf({
    connected,
    agents: allowed(kept),
    lookOnly: look,
    counts,
    lights,
  });
  const key = JSON.stringify(badge);
  if (key === shown) return;
  shown = key;
  await action.setBadgeText({ text: badge.text });
  if (badge.text) await action.setBadgeBackgroundColor({ color: badge.color });
  action.setBadgeTextColor?.({ color: "#ffffff" });
  const n = Number(badge.text) || 0;
  await action.setTitle({
    title:
      TITLES[badge.text] ||
      `Zero${look ? ": Look only" : ""}${n ? ` · ${n} ${n === 1 ? "task" : "tasks"} here` : ""}`,
  });
  if (badge.icon === "mark")
    await action.setIcon({ path: { 16: "icons/16.png", 32: "icons/32.png" } });
  else {
    const [small, large] = await Promise.all([
      picture(badge.icon, 16),
      picture(badge.icon, 32),
    ]);
    if (small) await action.setIcon({ imageData: { 16: small, 32: large } });
  }
}
