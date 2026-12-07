import type { AnyRouter, useNavigate } from "@tanstack/react-router";
import { haptic, openTarget, post } from "./app-shell";
import { hush, parentOf, phone, settle, slide } from "./stack";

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
    const { detail } = e as CustomEvent<{
      type?: string;
      session?: unknown;
      phase?: unknown;
    }>;
    if (detail?.type === "back") {
      return nativeBack(detail.phase, router);
    }
    const to = detail?.type === "open" && openTarget(detail.session);
    if (to) {
      navigate(to);
    }
  };
  const resolved = router.subscribe("onResolved", settle);
  const lists = keepScroll(router);
  addEventListener("zero-shell", open);
  if (!told) {
    told = true;
    post({ type: "ready" });
  }
  return () => {
    removeEventListener("zero-shell", open);
    document.removeEventListener("touchstart", touched);
    resolved();
    lists();
  };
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
