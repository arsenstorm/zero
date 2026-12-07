import type { AnyRouter, useNavigate } from "@tanstack/react-router";
import { haptic, openTarget, post } from "./app-shell";
import { keepClose } from "./closes";
import { pairing } from "./remote-link";
import { offered } from "./share";
import { hush, parentOf, phone, settle, slide } from "./stack";
import { errorText, zero } from "./zero";

// Zero for iPhone's own code, loaded only in the app (lib/app-shell's useAppShell, ui/dialog's sheets): no browser
// downloads it with the first load.

let told = false;
/** The app's `open` and `back` heard, then `ready` told (once a load): what useAppShell starts in the app. */
export function shell(
  navigate: ReturnType<typeof useNavigate>,
  router: AnyRouter
) {
  // No rubber band past the page's edge, nor an inner list's overscroll handed on to it (styles.css [data-app]).
  document.documentElement.dataset.app = "";
  // iOS draws :active under a finger only while some touchstart listener is there (styles.css's press fill).
  const touched = () => undefined;
  document.addEventListener("touchstart", touched, { passive: true });
  const open = (e: Event) => {
    const { detail } = e as CustomEvent<Shell>;
    if (detail?.type === "back") {
      return nativeBack(detail.phase, router);
    }
    if (detail?.type === "push" || detail?.type === "answer") {
      return detail.type === "push" ? pushed(detail) : answered(detail);
    }
    if (detail?.type === "reply") {
      return replied(detail);
    }
    if (detail?.type === "share") {
      return offered(detail);
    }
    const to = detail?.type === "open" && openTarget(detail.session);
    if (to) {
      navigate(to);
    }
  };
  const resolved = router.subscribe("onResolved", settle);
  const lists = keepScroll(router);
  addEventListener("zero-shell", open);
  const links = onLinks();
  if (!told) {
    told = true;
    post({ type: "ready" });
  }
  return () => {
    links();
    removeEventListener("zero-shell", open);
    document.removeEventListener("touchstart", touched);
    resolved();
    lists();
  };
}

// What the app tells the page ('zero-shell'): a notification tapped (`open`), a back swipe's step, its push token, an
// ask answered or a task replied to from a notification, and files from its share sheet (`share`, lib/share.ts).
interface Shell {
  ask?: unknown;
  id?: unknown;
  items?: unknown;
  note?: unknown;
  option?: unknown;
  phase?: unknown;
  session?: unknown;
  text?: unknown;
  token?: unknown;
  type?: string;
}

// The app's push token, kept for the page's life: each link that comes up (a reconnect, another machine's pairing in
// use) is told it, as each Mac keeps the token of the browser paired with it. A Mac that doesn't know the op refuses:
// nothing more to do there.
let push: { token: string; note: string } | null = null;
const tellPush = () =>
  push && zero.request("pushToken", push).catch(() => undefined);
function pushed({ token, note }: Shell) {
  if (typeof token !== "string" || !token || typeof note !== "string") {
    return;
  }
  push = { token, note };
  if (zero.state.status === "ready") {
    tellPush();
  }
}

/** The keys sorted, when they aren't the ones last told (null: none told yet); else null, nothing to tell. */
export function changedKeys(last: string[] | null, keys: string[]) {
  const sorted = [...new Set(keys)].sort();
  return last?.join() === sorted.join() ? null : sorted;
}
let toldMacs: string[] | null = null;
const tellMacs = () =>
  pairing.all().then(
    (kept) => {
      const keys = changedKeys(
        toldMacs,
        kept.map((p) => p.macKey)
      );
      if (keys) {
        toldMacs = keys;
        post({ type: "macs", keys });
      }
    },
    () => undefined
  );

// The Macs told again on each change of the link (a pairing made, forgotten or switched comes with one), and the token
// on each link up.
function onLinks() {
  let was = zero.state.status;
  tellMacs();
  if (was === "ready") {
    tellPush();
  }
  return zero.subscribe(() => {
    const now = zero.state.status;
    if (now === was) {
      return;
    }
    was = now;
    tellMacs();
    if (now === "ready") {
      tellPush();
    }
  });
}

// Once the link is up: the app's events come before it is, from a notification that opened the app.
const linked = () =>
  new Promise<void>((resolve) => {
    if (zero.state.status === "ready") {
      return resolve();
    }
    const off = zero.subscribe(() => {
      if (zero.state.status === "ready") {
        off();
        resolve();
      }
    });
  });

/** A notification's answer as the card makes it: an option picked, an option's words, or a reply alone. */
export function answerCall(
  option: unknown,
  text: unknown
):
  | { op: "choose"; option: number }
  | { op: "answer"; option: number; text: string }
  | { op: "reply"; text: string }
  | null {
  const words = typeof text === "string" ? text.trim() : "";
  if (typeof option === "number" && Number.isInteger(option) && option >= 0) {
    return words
      ? { op: "answer", option, text: words }
      : { op: "choose", option };
  }
  return words ? { op: "reply", text: words } : null;
}

/** The id as this page knows it: a notification comes from the task's own Mac, the page may see it mirrored
 *  (`<id>@<that Mac>`) through another. */
export const pageId = (id: string, known: string[]) =>
  known.includes(id) ? id : (known.find((k) => k.startsWith(`${id}@`)) ?? id);

function sendAnswer(
  id: string,
  call: NonNullable<ReturnType<typeof answerCall>>
) {
  switch (call.op) {
    case "choose":
      return zero.choose(id, call.option);
    case "answer":
      return zero.answer(id, call.option, call.text);
    default:
      return zero.reply(id, call.text);
  }
}

async function answered({ ask, option, text }: Shell) {
  const call = answerCall(option, text);
  if (!(call && typeof ask === "string" && ask)) {
    return keepClose(
      `A notification's answer wasn't sent: no ask or answer in it`
    );
  }
  await linked();
  const id = pageId(
    ask,
    zero.state.asks.map((a) => a.id)
  );
  sendAnswer(id, call).then(
    () => haptic("success"),
    (e) =>
      keepClose(`A notification's answer to ${id} was refused: ${errorText(e)}`)
  );
}

async function replied({ session, text }: Shell) {
  const words = typeof text === "string" ? text.trim() : "";
  if (!(typeof session === "string" && session && words)) {
    return keepClose(
      `A notification's reply wasn't sent: no task or words in it`
    );
  }
  await linked();
  const { tasks, rows } = zero.state;
  const id = pageId(session, [
    ...tasks.map((t) => t.id),
    ...rows.map((r) => r.session),
  ]);
  zero.queue(id, words).then(
    () => haptic("success"),
    (e) =>
      keepClose(`A notification's reply to ${id} was refused: ${errorText(e)}`)
  );
}

// The app's back swipe is its own (UIKit's edge pan over a picture of the page), and the page follows its steps.
// peek: the parent shows at once under the picture: on a phone the root list is always there, under the page (the page
// is hidden); a deeper page's parent is opened. commit: the parent for good, replacing the page in history. cancel:
// the page again, and the app is told once it's drawn, so it can take its picture away.
let opened: string | null = null;
const root = () => document.documentElement;
const drawn = () =>
  requestAnimationFrame(() =>
    requestAnimationFrame(() => post({ type: "shown" }))
  );

export function nativeBack(phase: unknown, router: AnyRouter) {
  const { pathname, href } = router.state.location;
  if (phase === "peek") {
    const up = parentOf(pathname);
    if (!up) {
      return;
    }
    if (up === "/" && phone()) {
      root().dataset.peek = "";
      opened = null;
      return;
    }
    opened = href;
    hush();
    router.navigate({ to: up, replace: true });
  } else if (phase === "commit") {
    if (opened !== null) {
      opened = null;
      return;
    }
    const up = parentOf(pathname);
    if (!up) {
      delete root().dataset.peek;
      return;
    }
    hush();
    router
      .navigate({ to: up, replace: true })
      .finally(() => delete root().dataset.peek);
  } else if (phase === "cancel") {
    const back = opened;
    opened = null;
    delete root().dataset.peek;
    if (back === null) {
      return drawn();
    }
    hush();
    router.navigate({ href: back, replace: true }).finally(drawn);
  }
}

// A list a page was opened from is drawn again when the page goes back up to it (only the root stays under every
// page): it comes back where it was scrolled. Each scrolled box in the page by its place among the page's elements,
// the same list drawing the same boxes. ponytail: a list still loading when it comes back starts at its top.
const scrolled = new Map<string, [number, number][]>();
export function keepScroll(router: AnyRouter) {
  const leaving = router.subscribe("onBeforeNavigate", (e) => {
    const from = e.fromLocation?.pathname;
    if (from && slide(from, e.toLocation.pathname, false) === "push") {
      const boxes = [...document.querySelectorAll("#page *")];
      scrolled.set(
        from,
        boxes.flatMap((box, i) =>
          box.scrollTop > 0 ? [[i, box.scrollTop]] : []
        )
      );
    }
  });
  const back = router.subscribe("onResolved", (e) => {
    const to = e.toLocation.pathname;
    const kept = scrolled.get(to);
    if (!kept || parentOf(e.fromLocation?.pathname ?? "") !== to) {
      return;
    }
    scrolled.delete(to);
    requestAnimationFrame(() => {
      const boxes = document.querySelectorAll("#page *");
      for (const [i, top] of kept) {
        boxes[i]?.scrollTo({ top });
      }
    });
  });
  return () => {
    leaving();
    back();
  };
}

// A finger dragging the sheet down from its top (its words scrolled to their start) moves it with the finger; let go
// past a third of its height or with a flick, it closes (the grabber's own close, so the dialog's state is the one
// that closes it), else it springs back. Touch events, so the drag can stop the page's scroll.
export function sheetDrag(
  el: HTMLDivElement,
  close: { current: HTMLButtonElement | null }
) {
  let start: { y: number; x: number; t: number } | null = null;
  let last = { y: 0, t: 0 };
  let speed = 0;
  let drag = false;
  const scrolledIn = (target: EventTarget | null) => {
    for (let n = target as HTMLElement | null; n && n !== el; ) {
      if (n.scrollTop > 0) {
        return true;
      }
      n = n.parentElement;
    }
    return el.scrollTop > 0;
  };
  const down = (e: TouchEvent) => {
    const [touch] = e.touches;
    start =
      e.touches.length === 1 && touch && !scrolledIn(e.target)
        ? { y: touch.clientY, x: touch.clientX, t: e.timeStamp }
        : null;
    drag = false;
    speed = 0;
  };
  const move = (e: TouchEvent) => {
    const [touch] = e.touches;
    if (!(start && touch)) {
      return;
    }
    const dy = touch.clientY - start.y;
    if (!drag) {
      if (Math.abs(touch.clientX - start.x) > Math.abs(dy) || dy < 0) {
        start = null;
        return;
      }
      if (dy < 8) {
        return;
      }
      drag = true;
      el.style.transition = "none";
    }
    e.preventDefault();
    speed = (touch.clientY - last.y) / Math.max(1, e.timeStamp - last.t);
    last = { y: touch.clientY, t: e.timeStamp };
    el.style.translate = `0 ${Math.max(0, dy)}px`;
  };
  const up = () => {
    if (!(drag && start)) {
      start = null;
      return;
    }
    const dy = last.y - start.y;
    start = null;
    drag = false;
    const shut = dy > el.offsetHeight * 0.3 || speed > 0.5;
    // On from where the finger left it: down and out (the dialog waits for it before it goes), or back up.
    el.style.transition = `translate ${shut ? 250 : 300}ms cubic-bezier(0.32, 0.72, 0, 1)`;
    el.style.translate = shut ? "0 100%" : "0 0";
    if (shut) {
      haptic("light");
      close.current?.click();
    } else {
      el.addEventListener(
        "transitionend",
        () => {
          el.style.transition = "";
          el.style.translate = "";
        },
        { once: true }
      );
    }
  };
  el.addEventListener("touchstart", down, { passive: true });
  el.addEventListener("touchmove", move, { passive: false });
  el.addEventListener("touchend", up);
  el.addEventListener("touchcancel", up);
  return () => {
    el.removeEventListener("touchstart", down);
    el.removeEventListener("touchmove", move);
    el.removeEventListener("touchend", up);
    el.removeEventListener("touchcancel", up);
  };
}
