import { type KeyboardEvent, useCallback, useEffect, useRef } from "react";
import { keys, pressed } from "../lib/keys";

// A task's side pane (Details, Files): Escape inside it closes it, and the focus goes back to what opened it. Over the
// page on a phone, it acts as a sheet: it takes the focus as it opens, and what it covers (its siblings: the
// conversation and its bar) is inert until it closes. `shown`: for a pane kept mounted while hidden.
export function usePane(onClose: () => void, shown = true) {
  const ref = useRef<HTMLElement | null>(null);
  const opener = useRef<Element | null>(null);
  const covered = useRef<Element[]>([]);
  const uncover = useCallback(() => {
    for (const el of covered.current) {
      el.removeAttribute("inert");
    }
    covered.current = [];
  }, []);
  useEffect(() => {
    if (!shown) {
      return;
    }
    // Over the page only while the window is phone-wide: a tablet turned to landscape makes it a side pane again.
    const phone = matchMedia("(max-width: 767px)");
    const cover = () => {
      const pane = ref.current;
      if (!(pane && phone.matches) || covered.current.length) {
        return;
      }
      covered.current = [...(pane.parentElement?.children ?? [])].filter(
        (el) => el !== pane && !el.hasAttribute("inert")
      );
      for (const el of covered.current) {
        el.setAttribute("inert", "");
      }
      if (!pane.contains(document.activeElement)) {
        pane.querySelector<HTMLElement>("button")?.focus();
      }
    };
    const change = () => (phone.matches ? cover() : uncover());
    // A frame on: opened from a menu, the menu has given the focus back to its button by then, and that is the opener.
    // Read before the page goes inert, which would take the focus from it.
    const frame = requestAnimationFrame(() => {
      opener.current = document.activeElement;
      cover();
      phone.addEventListener("change", change);
    });
    return () => {
      cancelAnimationFrame(frame);
      phone.removeEventListener("change", change);
      uncover();
    };
  }, [shown, uncover]);
  const close = () => {
    uncover();
    onClose();
    const back = opener.current;
    if (back instanceof HTMLElement && back.isConnected) {
      requestAnimationFrame(() => back.focus());
    }
  };
  // A popup open inside it takes its own Escape first.
  const onKeyDown = (e: KeyboardEvent) => {
    if (
      !pressed(e, keys.closePane.chord) ||
      e.defaultPrevented ||
      document.querySelector("[data-popup-open]")
    ) {
      return;
    }
    e.preventDefault();
    close();
  };
  return { ref, onKeyDown, close };
}
