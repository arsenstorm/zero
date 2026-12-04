import { useEffect, useState } from "react";

// A disabled control's reason is its title, shown on hover (the user's rule: disabled in place, the reason on hover,
// no line under it). A touch screen has no hover: a tap on a disabled control with a title shows the same words in
// place, as the tooltip looks, for a few seconds. Mounted once, for every page.
const DISABLED = '[disabled][title], [aria-disabled="true"][title]';
const SHOWN = 3500;

interface Said {
  text: string;
  x: number;
  y: number;
}

/** The disabled control with a reason at a point, if any (a disabled button gets no events of its own). */
export function reasonAt(
  target: Element | null
): { text: string; box: DOMRect } | null {
  const control = target?.closest(DISABLED);
  const text = control?.getAttribute("title")?.trim();
  return control && text
    ? { text, box: control.getBoundingClientRect() }
    : null;
}

export function TapReason() {
  const [said, setSaid] = useState<Said | null>(null);
  useEffect(() => {
    let gone: ReturnType<typeof setTimeout> | undefined;
    const up = (e: PointerEvent) => {
      if (e.pointerType !== "touch") {
        return;
      }
      const found = reasonAt(document.elementFromPoint(e.clientX, e.clientY));
      clearTimeout(gone);
      if (!found) {
        setSaid(null);
        return;
      }
      setSaid({
        text: found.text,
        x: found.box.left + found.box.width / 2,
        y: found.box.top,
      });
      gone = setTimeout(() => setSaid(null), SHOWN);
    };
    const away = () => setSaid(null);
    addEventListener("pointerup", up, true);
    addEventListener("scroll", away, true);
    return () => {
      clearTimeout(gone);
      removeEventListener("pointerup", up, true);
      removeEventListener("scroll", away, true);
    };
  }, []);
  if (!said) {
    return null;
  }
  return (
    <p
      className="border-menu-stroke bg-menu text-menu-text shadow-float pointer-events-none fixed z-50 max-w-[min(20rem,calc(100vw-1.5rem))] -translate-x-1/2 -translate-y-[calc(100%+6px)] rounded-lg border px-2 py-1 text-xs"
      role="status"
      style={{
        left: `clamp(10.5rem, ${said.x}px, calc(100vw - 10.5rem))`,
        top: said.y,
      }}
    >
      {said.text}
    </p>
  );
}
