// Where a right-click gets the browser's own menu, not Zero's (ui/context-menu.tsx): on selected words, in a text
// field, and on a link, picture or video that isn't part of a row (a task's link is the task). Everywhere else a row's
// menu is Zero's, and outside a row the browser's again: Zero's shows only where it adds what the browser can't.

const FIELD =
  "input, textarea, [contenteditable]:not([contenteditable='false'])";
const MEDIA = "a[href], img, video";
// A row whose content is the row (a task, a workspace), not text a message or pad holds.
const ROW = "[data-row-menu='row']";
const TEXT_INPUT = /^(?:text|search|email|url|tel|password|number)$/u;

interface Spot {
  closest: (selector: string) => unknown;
}
interface Picked {
  getRangeAt: (index: number) => {
    getClientRects: () => Iterable<{
      left: number;
      right: number;
      top: number;
      bottom: number;
    }>;
  };
  isCollapsed: boolean;
  rangeCount: number;
  toString: () => string;
}

function onWords(selection: Picked | null, x: number, y: number) {
  if (!selection || selection.isCollapsed || !selection.toString().trim()) {
    return false;
  }
  for (let i = 0; i < selection.rangeCount; i += 1) {
    for (const r of selection.getRangeAt(i).getClientRects()) {
      if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) {
        return true;
      }
    }
  }
  return false;
}

/** The browser's menu for a right-click at (x, y) on `target`, with the page's selection as it was before the click. */
export function browserMenu(
  target: Spot,
  selection: Picked | null,
  x: number,
  y: number
) {
  if (onWords(selection, x, y)) {
    return true;
  }
  const field = target.closest(FIELD) as {
    tagName: string;
    type?: string;
  } | null;
  if (field) {
    return field.tagName !== "INPUT" || TEXT_INPUT.test(field.type ?? "");
  }
  return !target.closest(ROW) && !!target.closest(MEDIA);
}
