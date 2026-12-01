import { forgetShapes } from "skullet";
import { Skeleton as Skullet } from "skullet/react";

// Skullet's Skeleton, the one way in. Skullet keeps each shape it drew (in localStorage, by page) and redraws it next
// time from saved HTML with style attributes, which the console's CSP (style-src 'self') refuses; the sample draws the
// first skeleton instead.
// ponytail: forgets every shape before each mount, as 0.0.3 has no switch; use remember={false} once Skullet ships it.
export const Skeleton = ((props) => {
  forgetShapes();
  return <Skullet {...props} />;
}) as typeof Skullet;

// For a list that scrolls inside a flex column: Skullet's two wrappers pass the column's height down to it.
export const fills = "flex min-h-0 flex-1 flex-col [&>[skullet-pane]]:flex! [&>[skullet-pane]]:min-h-0 [&>[skullet-pane]]:flex-1 [&>[skullet-pane]]:flex-col";
