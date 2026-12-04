import { useEffect, useState } from "react";
import { useZero } from "../lib/zero";
import { markParts } from "./Logo";

// Zero's mark traced while the first data comes (dqnamo's logo trace loader, drawn here): its outline faint, a dash
// running round each of its four shapes, then the mark filled as the page fades in. In the prerendered shell, so it is
// the first paint, before any script; its first render reads nothing of the browser's, to hydrate as it was drawn.
const { viewBox, shape } = markParts;
// The rim and the three faces, each closed: a dash for each, all at one pace.
const shapes = shape.match(/M[^M]*/gu) ?? [];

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
      aria-label="Loading Zero"
      className="group bg-sidebar md:bg-shell fixed inset-0 z-50 flex items-center justify-center transition-opacity duration-200 ease-out data-leaving:pointer-events-none data-leaving:opacity-0"
      data-leaving={phase === "leaving" || undefined}
      onTransitionEnd={(e) => e.target === e.currentTarget && setPhase("gone")}
      role="status"
    >
      <svg
        aria-hidden="true"
        className="text-ink size-12"
        fill="none"
        stroke="currentColor"
        strokeLinejoin="round"
        viewBox={viewBox}
      >
        <path className="opacity-[0.18]" d={shape} strokeWidth={20} />
        {shapes.map((d, i) => (
          // Still for reduced motion: the mark alone, filled.
          <path
            className="splash-trace motion-reduce:hidden"
            d={d}
            key={i}
            pathLength={1}
            strokeLinecap="round"
            strokeWidth={30}
          />
        ))}
        <path
          className="opacity-0 transition-opacity duration-150 group-data-leaving:opacity-100 motion-reduce:opacity-100"
          d={shape}
          fill="currentColor"
          fillRule="evenodd"
          stroke="none"
        />
      </svg>
    </div>
  );
}
