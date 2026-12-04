import { useEffect, useState } from "react";
import { useZero } from "../lib/zero";
import { markParts } from "./Logo";

// Zero's mark traced while the first data comes (dqnamo's logo trace loader, drawn here): its outline faint, a dash
// running round each of its four shapes, then the mark filled as the page fades in. In the prerendered shell, so it is
// the first paint, before any script; its first render reads nothing of the browser's, to hydrate as it was drawn.
const { viewBox, shape } = markParts;
// The rim and the three faces, each closed: a dash for each, all at one pace.
const shapes = shape.match(/M[^M]*/g) ?? [];

// Past this, the page shows as it is, its placeholders holding the places still to come.
const longest = 3000;

export function Splash() {
  const status = useZero((s) => s.status);
  const [phase, setPhase] = useState<"on" | "leaving" | "gone">("on");
  useEffect(() => {
    if (phase === "leaving") {
      // Its fade's end, should no transitionend come (a hidden tab).
      const gone = setTimeout(() => setPhase("gone"), 250);
      return () => clearTimeout(gone);
    }
    if (phase !== "on") {
      return;
    }
    // The account's page needs no zerod; pairing and offline have pages of their own.
    if (
      status !== "connecting" ||
      location.pathname === "/account" ||
      location.pathname === "/diag"
    ) {
      return setPhase("leaving");
    }
    const late = setTimeout(() => setPhase("leaving"), longest);
    return () => clearTimeout(late);
  }, [status, phase]);
  if (phase === "gone") {
    return null;
  }
  return (
    <div
      role="status"
      aria-label="Loading Zero"
      data-leaving={phase === "leaving" || undefined}
      onTransitionEnd={(e) => e.target === e.currentTarget && setPhase("gone")}
      className="group fixed inset-0 z-50 flex items-center justify-center bg-sidebar transition-opacity duration-200 ease-out data-leaving:pointer-events-none data-leaving:opacity-0 md:bg-shell"
    >
      <svg
        viewBox={viewBox}
        aria-hidden="true"
        className="size-12 text-ink"
        fill="none"
        stroke="currentColor"
        strokeLinejoin="round"
      >
        <path d={shape} strokeWidth={20} className="opacity-[0.18]" />
        {shapes.map((d, i) => (
          // Still for reduced motion: the mark alone, filled.
          <path
            key={i}
            d={d}
            pathLength={1}
            strokeWidth={30}
            strokeLinecap="round"
            className="splash-trace motion-reduce:hidden"
          />
        ))}
        <path
          d={shape}
          fillRule="evenodd"
          fill="currentColor"
          stroke="none"
          className="opacity-0 transition-opacity duration-150 group-data-leaving:opacity-100 motion-reduce:opacity-100"
        />
      </svg>
    </div>
  );
}
