import { tipKey, tipLook } from "../components/ui/tooltip";

// A control's title= shown as Zero's one tooltip (ui/tooltip.tsx), not the browser's own in another look and later:
// above the control (under it where the window ends), its data-key as a key, after the Mac's rest, at once when moving
// on from another; gone as the pointer leaves, clicks, types or scrolls. The words move to data-tip as the pointer
// comes (so the browser's never shows) and stay the control's name or description. A title on plain text (a name cut
// short) keeps the browser's. A mouse's only: a finger has no hover.
const CONTROL =
  "button, a[href], summary, [role=button], [role=menuitem], [role=menuitemradio], [role=option], [role=tab], [role=switch]";

let tip: HTMLElement | null = null;
let owner: Element | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
let hiddenAt = 0;

/** The control's words, taken off its title= the first time the pointer comes. */
export function tipOf(el: Element) {
  const title = el.getAttribute("title");
  if (title !== null) {
    el.removeAttribute("title");
    el.setAttribute("data-tip", title);
    // Its name where it had none but the title (marked, as it's this one's, kept up as the title changes); else its
    // description, unless it says the same as the name.
    const ours = el.hasAttribute("data-tip-name");
    if (ours || !(el.hasAttribute("aria-label") || el.textContent?.trim())) {
      el.setAttribute("aria-label", title);
      el.setAttribute("data-tip-name", "");
    } else if (title === el.getAttribute("aria-label")) {
      el.removeAttribute("aria-description");
    } else {
      el.setAttribute("aria-description", title);
    }
  }
  return el.getAttribute("data-tip") ?? "";
}

function show(el: Element, words: string) {
  tip ??= document.body.appendChild(document.createElement("div"));
  tip.className = `${tipLook} pointer-events-none fixed top-0 left-0 z-[70] w-max`;
  tip.setAttribute("aria-hidden", "true");
  const key = el.getAttribute("data-key");
  tip.replaceChildren(words);
  if (key) {
    const k = document.createElement("kbd");
    k.className = tipKey;
    k.textContent = key;
    tip.append(k);
  }
  tip.hidden = false;
  const at = el.getBoundingClientRect();
  const { width, height } = tip.getBoundingClientRect();
  const above = at.top - height - 6;
  const left = Math.min(
    Math.max(at.left + at.width / 2 - width / 2, 4),
    innerWidth - width - 4
  );
  const top = above < 4 ? at.bottom + 6 : above;
  tip.style.translate = `${Math.round(left)}px ${Math.round(top)}px`;
}

function hide() {
  clearTimeout(timer);
  if (tip && !tip.hidden) {
    tip.hidden = true;
    hiddenAt = Date.now();
  }
  owner = null;
}

function over(e: PointerEvent) {
  if (e.pointerType !== "mouse") {
    return;
  }
  const el = (e.target as Element | null)?.closest?.("[title], [data-tip]");
  if (!el?.matches(CONTROL) || el === owner) {
    return;
  }
  hide();
  const words = tipOf(el);
  if (!words) {
    return;
  }
  owner = el;
  const recently = Date.now() - hiddenAt < 400;
  timer = setTimeout(
    () => el.isConnected && owner === el && show(el, words),
    recently ? 0 : 600
  );
}

function out(e: PointerEvent) {
  if (owner && !owner.contains(e.relatedTarget as Node | null)) {
    hide();
  }
}

const heard = [
  ["pointerover", over],
  ["pointerout", out],
  ["pointerdown", hide],
  ["keydown", hide],
  ["wheel", hide],
  ["scroll", hide],
] as const;

/** Listening (lib/tips-start.ts loads this on the first pointer move); what it returns stops. */
export function start() {
  for (const [type, to] of heard) {
    addEventListener(type, to as EventListener, true);
  }
  return () => {
    hide();
    for (const [type, to] of heard) {
      removeEventListener(type, to as EventListener, true);
    }
  };
}
