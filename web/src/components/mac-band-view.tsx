import { useRouter, useRouterState } from "@tanstack/react-router";
import { type CSSProperties, useCallback } from "react";
import { canBack, canForward, step } from "../lib/steps";
import { Icon } from "./ui/icon";

// Zero for Mac's band (components/mac-band.tsx): back and forward, then the slot the page's title bar draws in.
export default function MacBand({
  slot,
  rail,
}: {
  slot: (el: HTMLElement | null) => void;
  // Whether the rail is drawn beside the sidebar (Settings has none).
  rail: boolean;
}) {
  return (
    // Laid out from the window's own measures (styles.css --band, --lights-end, --lights-mid): the buttons 11 px after
    // the lights, everything centred on them.
    <div className="fixed inset-x-0 top-0 z-30 h-(--band)">
      <div className="absolute top-[calc(var(--lights-mid)-14px)] left-[calc(var(--lights-end)+11px)] flex gap-0.5">
        <Step by={-1} />
        <Step by={1} />
      </div>
      {/* From the page's left edge (the rail's 52 px, the sidebar with its line), clear of the buttons. */}
      <div
        className="absolute top-0 right-1 left-[max(calc(var(--lights-end)+77px),calc(var(--rail)+var(--sidebar-width)))] h-[calc(2*var(--lights-mid))] transition-[left] duration-200 ease-[cubic-bezier(0.215,0.61,0.355,1)] group-data-resizing/sidebar-wrapper:transition-none motion-reduce:transition-none"
        ref={slot}
        style={{ "--rail": rail ? "52px" : "0px" } as CSSProperties}
      />
    </div>
  );
}

// Back or forward: a 28 px soft square, as the Mac's HistoryButtons; dimmed with nowhere to go, the reason on hover.
function Step({ by }: { by: -1 | 1 }) {
  const { history } = useRouter();
  // Drawn again on each step, so it follows.
  useRouterState({ select: (s) => s.location.state.__TSR_index });
  const back = by < 0;
  const label = back ? "Back" : "Forward";
  const on = back ? canBack(history) : canForward(history);
  const go = useCallback(() => step(history, by), [history, by]);
  return (
    <button
      aria-disabled={!on}
      aria-label={label}
      className="text-muted hover:bg-hover hover:text-ink aria-disabled:hover:text-muted flex size-7 items-center justify-center rounded-[7px] transition-colors duration-150 aria-disabled:opacity-40 aria-disabled:hover:bg-transparent"
      data-key={back ? "⌘[" : "⌘]"}
      onClick={go}
      title={on ? label : `Nothing to go ${back ? "back" : "forward"} to`}
      type="button"
    >
      <Icon
        className="size-[15px]"
        name={back ? "arrow-left" : "arrow-right"}
      />
    </button>
  );
}
