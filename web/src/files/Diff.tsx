// The one diff view of the app (diffs.com's @pierre/diffs), and its file view: loaded only when one is drawn, a
// placeholder of the same height until then.
import { lazy, Suspense } from "react";
import type { Range } from "./lines";
import type { DiffInput } from "./patch";

export type Shown = DiffInput | { file: { name: string; contents: string } };
export interface ViewProps {
  shown: Shown;
  split?: boolean;
  // Selecting lines (a diff's or a file's), for "Send to the task"; null when cleared.
  onSelect?: (range: Range | null) => void;
  // The lines to keep selected, as drawn after a reload of the same file.
  selected?: Range | null;
  // In a conversation: a short placeholder while its code loads.
  compact?: boolean;
}

const load = () => import("./pierre");
const Pierre = lazy(load);
// Read before it's needed (a group about to open, the page idle): the first diff then draws at once.
export const readAhead = () => {
  load().catch(() => undefined);
};

const HEADER_LINE = /^(?:diff --git|index |--- |\+\+\+ )/u;
// Its lines as they'll read, plain, while the code view loads: the box never shows blank.
const plain = (shown: Shown) => {
  if ("file" in shown) {
    return shown.file.contents;
  }
  return "patch" in shown
    ? shown.patch
        .split("\n")
        .filter((l) => !HEADER_LINE.test(l))
        .join("\n")
    : shown.new.contents || shown.old.contents;
};

// Its height while the code loads (18 px lines, diffs.css; a header and padding): up to a compact box's 420 px, else a
// screenful, so nothing below jumps.
const rows = (shown: Shown) => {
  if ("file" in shown) {
    return shown.file.contents.split("\n").length;
  }
  return "patch" in shown
    ? shown.patch.split("\n").length - 2
    : shown.new.contents.split("\n").length +
        shown.old.contents.split("\n").length;
};

export function Diff(props: ViewProps) {
  const lines = Math.min(rows(props.shown), props.compact ? 21 : 40);
  return (
    // A style set by React is CSSOM, which the console's CSP allows (a style="" in HTML it refuses).
    <Suspense
      fallback={
        <div
          aria-busy="true"
          className="text-faint overflow-hidden pt-[44px] font-mono text-[12px] leading-[18px] whitespace-pre"
          style={{ height: lines * 18 + 44 }}
        >
          {plain(props.shown).split("\n").slice(0, lines).join("\n")}
        </div>
      }
    >
      <Pierre {...props} />
    </Suspense>
  );
}
