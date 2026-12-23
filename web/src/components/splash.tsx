import {
  type TransitionEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { inMac, PAIR_STEP } from "../lib/app-shell";
import { taskIn } from "../lib/task-path";
import { type Summary, useZero, zero } from "../lib/zero";
import { markParts } from "./logo";
import { skeletonsIn } from "./ui/skeleton";

// Zero's mark traced while the first data comes (dqnamo's logo trace loader, drawn here): its outline faint, a dash
// running round each of its four shapes, then the mark filled as the page fades in. In the prerendered shell, so it is
// the first paint, before any script; its first render reads nothing of the browser's, to hydrate as it was drawn.
const { viewBox, shape } = markParts;
// The rim and the three faces, each closed: a dash for each, all at one pace.
const shapes = shape.match(/M[^M]*/gu) ?? [];

// Past this, the page shows as it is, its placeholders holding the places still to come.
const longest = 3000;

// The task a task's page opens (by its code, once listed): the splash stays until its conversation is here, so the
// page goes from the splash to its words, with no skeleton between.
const opened = (tasks: Summary[]) =>
  typeof location === "undefined"
    ? undefined
    : taskIn(location.pathname, tasks);

export function Splash() {
  const status = useZero((s) => s.status);
  const [phase, setPhase] = useState<"on" | "leaving" | "gone">("on");
  const held = useZero((s) => {
    const id = opened(s.tasks);
    return !id || id in s.conversations;
  });
  // What the page showed last time, kept in this browser (lib/shown.ts): drawn at once while the link comes up.
  const shown = useZero((s) => s.rows.length > 0);
  const [refused, setRefused] = useState(false);
  // The page under it draws once Skullet is in (__root.tsx): held till then, so it never fades to an empty page.
  const [bones, setBones] = useState(false);
  useEffect(() => {
    skeletonsIn.then(() => setBones(true));
  }, []);
  // Zero for Mac pairing its page (components/pairing.tsx): held until paired or a pairing step shows.
  const [stepShown, setStepShown] = useState(!inMac);
  const since = useRef(Date.now());
  useEffect(() => {
    const no = () => setRefused(true);
    const step = () => setStepShown(true);
    zero.events.addEventListener("refused", no);
    addEventListener(PAIR_STEP, step);
    return () => {
      zero.events.removeEventListener("refused", no);
      removeEventListener(PAIR_STEP, step);
    };
  }, []);
  useEffect(() => {
    if (phase === "leaving") {
      // Its fade's end, should no transitionend come (a hidden tab).
      const gone = setTimeout(() => setPhase("gone"), 250);
      return () => clearTimeout(gone);
    }
    if (phase !== "on" || !bones || (status === "pairing" && !stepShown)) {
      return;
    }
    // The account's page needs no zerod; pairing and offline have pages of their own.
    if (
      (status !== "connecting" && (status !== "ready" || held || refused)) ||
      (status === "connecting" && shown && held) ||
      location.pathname === "/account" ||
      location.pathname === "/diag"
    ) {
      return setPhase("leaving");
    }
    const late = setTimeout(
      () => setPhase("leaving"),
      longest - (Date.now() - since.current)
    );
    return () => clearTimeout(late);
  }, [status, phase, held, refused, shown, stepShown, bones]);
  const faded = useCallback(
    (e: TransitionEvent) => e.target === e.currentTarget && setPhase("gone"),
    []
  );
  if (phase === "gone") {
    return null;
  }
  return (
    <div
      aria-label="Loading Zero"
      className="group bg-sidebar md:bg-shell-solid fixed inset-0 z-50 flex items-center justify-center transition-opacity duration-200 ease-out data-leaving:pointer-events-none data-leaving:opacity-0"
      data-leaving={phase === "leaving" || undefined}
      onTransitionEnd={faded}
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
        {shapes.map((d) => (
          // Still for reduced motion: the mark alone, filled.
          <path
            className="splash-trace motion-reduce:hidden"
            d={d}
            key={d}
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
