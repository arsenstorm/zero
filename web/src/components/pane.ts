import { type KeyboardEvent, useEffect, useRef } from "react";

// A task's side pane (Details, Files): Escape inside it closes it, and the focus goes back to what opened it. Over the
// page on a phone, it takes the focus as it opens, as a sheet does. `shown`: for a pane kept mounted while hidden.
export function usePane(onClose: () => void, shown = true) {
  const ref = useRef<HTMLElement>(null);
  const opener = useRef<Element | null>(null);
  useEffect(() => {
    if (!shown) return;
    // A frame on: opened from a menu, the menu has given the focus back to its button by then, and that is the opener.
    const frame = requestAnimationFrame(() => {
      opener.current = document.activeElement;
      if (matchMedia("(max-width: 767px)").matches) ref.current?.querySelector<HTMLElement>("button")?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [shown]);
  const close = () => {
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
