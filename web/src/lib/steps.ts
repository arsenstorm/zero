import type { RouterHistory as History } from "@tanstack/react-router";

// Zero for Mac's back and forward (its band's buttons, View › Back and Forward): history's, as a browser's. Back is
// there from the second entry on (the router numbers them); Forward from an entry gone back from, until a new page is
// opened. ponytail: a reload forgets what was ahead, as the router keeps no length; keep it in sessionStorage if missed.
let ahead = 0;
const at = (history: History) => history.location.state.__TSR_index;

/** Followed from the app's start: the furthest entry, which a new page cuts back to itself. */
export function follow(history: History) {
  ahead = at(history);
  return history.subscribe(({ action }) => {
    ahead = action.type === "PUSH" ? at(history) : Math.max(ahead, at(history));
  });
}

export const canBack = (history: History) => at(history) > 0;
export const canForward = (history: History) => at(history) < ahead;

/** One step back (-1) or forward (1); nothing where there's nowhere to go. */
export function step(history: History, by: -1 | 1) {
  if (by < 0 ? canBack(history) : canForward(history)) {
    history.go(by);
  }
}
