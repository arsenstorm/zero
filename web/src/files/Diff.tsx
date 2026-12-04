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

const Pierre = lazy(() => import("./pierre"));

// Its height while the code loads (18 px lines, diffs.css; a header and padding): up to a compact box's 420 px, else a
// screenful, so nothing below jumps.
const rows = (shown: Shown) =>
  "file" in shown
    ? shown.file.contents.split("\n").length
    : "patch" in shown
      ? shown.patch.split("\n").length - 2
      : shown.new.contents.split("\n").length +
        shown.old.contents.split("\n").length;

export function Diff(props: ViewProps) {
  const lines = Math.min(rows(props.shown), props.compact ? 21 : 40);
  return (
    // A style set by React is CSSOM, which the console's CSP allows (a style="" in HTML it refuses).
    <Suspense
      fallback={<div aria-busy="true" style={{ height: lines * 18 + 44 }} />}
    >
      <Pierre {...props} />
    </Suspense>
  );
}
