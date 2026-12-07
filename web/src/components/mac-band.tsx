import { createContext, lazy, useSyncExternalStore } from "react";
import { inMac } from "../lib/app-shell";

// Zero for Mac's band: the window's 38 px compact toolbar, as ZeroApp's (Toolbar.swift). Back and forward beside the
// traffic lights; then, from where the page starts, the page's title bar (TopBar, drawn here through TitleSlot). Its
// empty places are the window's to move (the app's drag script). Full screen has no band: the title bar stays in the
// card, as in a browser.

/** Where a TopBar draws itself: the band's slot, or null for its place in the page. */
export const TitleSlot = createContext<HTMLElement | null>(null);

const watch = (tell: () => void) => {
  const seen = new MutationObserver(tell);
  seen.observe(document.documentElement, {
    attributeFilter: ["data-fullscreen"],
  });
  return () => seen.disconnect();
};
const banded = () =>
  inMac && !document.documentElement.hasAttribute("data-fullscreen");

/** Whether the band is drawn: in Zero for Mac, out of full screen. */
export const useBand = () => useSyncExternalStore(watch, banded, () => false);

/** The band itself, Zero for Mac's own code (components/mac-band-view.tsx): loaded only in its window, while its splash
 *  shows. */
export const MacBand = lazy(() => import("./mac-band-view"));
