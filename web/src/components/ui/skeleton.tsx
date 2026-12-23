import type { ReactNode } from "react";
import type { SkeletonBox as Box, Skeleton as Skullet } from "skullet/react";
import { must } from "../../lib/must";
import { useZero } from "../../lib/zero";
import { pageTitle, pill } from "./look";

// Skullet is out of the first load: asked for as the page's script starts. The app mounts once it is in, under the
// splash, which waits for it too (__root.tsx, splash.tsx): no skeleton draws before it.
let skullet: [typeof import("skullet"), typeof import("skullet/react")] | null =
  null;
export const skeletonsIn = Promise.all([
  import("skullet"),
  import("skullet/react"),
]).then((both) => {
  skullet = both;
});
const loaded = () => must(skullet, "Skullet");

// Skullet's Skeleton, the one way in. Skullet keeps each shape it drew (in localStorage, by page) and redraws it next
// time from saved HTML with style attributes, which the console's CSP (style-src 'self') refuses; the sample draws the
// first skeleton instead.
// ponytail: forgets every shape before each mount, as 0.0.3 has no switch; use remember={false} once Skullet ships it.
// Nor does it save one: patches/skullet@0.0.3.patch drops the saver, which measured the whole content as it mounted,
// 250 ms after each change (each streamed word) and as it left (190 ms to leave a day's lead).
export const Skeleton = ((props) => {
  const [{ forgetShapes }, { Skeleton: Drawn }] = loaded();
  forgetShapes();
  return <Drawn {...props} />;
}) as typeof Skullet;

export const SkeletonBox = ((props) => {
  const [, { SkeletonBox: Drawn }] = loaded();
  return <Drawn {...props} />;
}) as typeof Box;

// The skeletons inside give way to what they stood for in one frame. Skullet's own reveal fades the bars out over the
// text as it comes in, and in a long text the two read as one another's ghosts. Held back as long as its own.
const atOnce = { hold: 150, duration: 0 };
export function AtOnce({ children }: { children: ReactNode }) {
  const [, { SkulletProvider }] = loaded();
  return <SkulletProvider reveal={atOnce}>{children}</SkulletProvider>;
}

// Whether zerod's first read is in, since the page opened: after it, what was read stays (an empty list says so), not
// a placeholder again while offline or reconnecting.
let read = false;
export const useRead = () =>
  useZero((s) => {
    read ||= s.status === "ready";
    return read;
  });

// For a list that scrolls inside a flex column: Skullet's two wrappers pass the column's height down to it.
export const fills =
  "flex min-h-0 flex-1 flex-col [&>[skullet-pane]]:flex! [&>[skullet-pane]]:min-h-0 [&>[skullet-pane]]:flex-1 [&>[skullet-pane]]:flex-col";

// For a list on a page that scrolls: Skullet's two wrappers grow to the rest of the page, so an empty state inside
// them sits in its middle.
export const grows =
  "flex flex-1 flex-col [&>[skullet-pane]]:flex! [&>[skullet-pane]]:flex-1 [&>[skullet-pane]]:flex-col";

// A page (a scratchpad, a loop) until its list is read and the first opens: its title, the line under it, its text.
export function PageSkeleton({
  label,
  className = "",
}: {
  label: string;
  className?: string;
}) {
  return (
    <Skeleton
      className={className}
      data={null}
      label={label}
      sample={[
        "A line of text, about as long as one is.",
        "A longer line of text, which runs on for a while before it ends.",
        "A shorter line.",
      ]}
    >
      {(lines) => (
        <article className="mx-auto flex w-full max-w-[760px] flex-col gap-4 px-4 pt-5 md:px-6 md:pt-9">
          <header className="flex flex-col gap-1.5">
            <h1 className={pageTitle}>A page's title</h1>
            <p className="text-muted h-[22px] text-[13px]">
              Edited Nov 30, 11:00 AM
            </p>
          </header>
          {lines.map((line) => (
            <p className="text-[15px]" key={line}>
              {line}
            </p>
          ))}
        </article>
      )}
    </Skeleton>
  );
}

// A composer's chips until what they show is read: a pill of each sample's words, where the chips will be.
export function ChipsSkeleton({
  sample,
  label,
}: {
  sample: string[];
  label: string;
}) {
  return (
    <Skeleton className="min-w-0" data={null} label={label} sample={sample}>
      {(chips) => (
        <div className="flex items-center gap-1">
          {chips.map((chip) => (
            <span className={pill} key={chip}>
              {chip}
            </span>
          ))}
        </div>
      )}
    </Skeleton>
  );
}
