// A scrolling list's soft edges (the Mac's scrollFades), as a ref: `data-above` / `data-below` on it while more is
// beyond that end, for styles.css's `.fades` mask. Kept as it scrolls, resizes or its rows change.
export function fades(el: HTMLElement | null) {
  if (!el) {
    return;
  }
  const update = () => {
    el.toggleAttribute("data-above", el.scrollTop > 0.5);
    el.toggleAttribute(
      "data-below",
      el.scrollTop + el.clientHeight < el.scrollHeight - 0.5
    );
  };
  update();
  el.addEventListener("scroll", update, { passive: true });
  const resized = new ResizeObserver(update);
  resized.observe(el);
  const changed = new MutationObserver(update);
  changed.observe(el, { childList: true, subtree: true });
  return () => {
    el.removeEventListener("scroll", update);
    resized.disconnect();
    changed.disconnect();
  };
}
