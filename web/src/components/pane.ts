import { type KeyboardEvent, useEffect, useRef } from "react";

// A task's side pane (Details, Files): Escape inside it closes it, and the focus goes back to what opened it. Over the
// page on a phone, it acts as a sheet: it takes the focus as it opens, and what it covers (its siblings: the
// conversation and its bar) is inert until it closes. `shown`: for a pane kept mounted while hidden.
export function usePane(onClose: () => void, shown = true) {
  const ref = useRef<HTMLElement>(null);
  const opener = useRef<Element | null>(null);
  const covered = useRef<Element[]>([]);
  const uncover = () => {
    for (const el of covered.current) el.removeAttribute("inert");
    covered.current = [];
  };
  useEffect(() => {
    if (!shown) return;
    // A frame on: opened from a menu, the menu has given the focus back to its button by then, and that is the opener.
    // Read before the page goes inert, which would take the focus from it.
    const frame = requestAnimationFrame(() => {
      opener.current = document.activeElement;
      const pane = ref.current;
      if (!pane || !matchMedia("(max-width: 767px)").matches) return;
      covered.current = [...(pane.parentElement?.children ?? [])].filter((el) => el !== pane && !el.hasAttribute("inert"));
      for (const el of covered.current) el.setAttribute("inert", "");
      pane.querySelector<HTMLElement>("button")?.focus();
    });
    return () => (cancelAnimationFrame(frame), uncover());
  }, [shown]);
  const close = () => {
    uncover();
    onClose();
    const back = opener.current;
    if (back instanceof HTMLElement && back.isConnected) requestAnimationFrame(() => back.focus());
  };
  // A popup open inside it takes its own Escape first.
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Escape" || e.defaultPrevented || document.querySelector("[data-popup-open]")) return;
    e.preventDefault();
    close();
  };
  return { ref, onKeyDown, close };
}
