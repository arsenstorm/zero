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
