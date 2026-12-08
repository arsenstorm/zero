// What the device and the user ask of the page, read when it matters (never kept: a window moves between screens).
// Where a change has to be followed, use the MediaQueryList itself.
const matches = (query: string) =>
  typeof window !== "undefined" && matchMedia(query).matches;

/** The user asked for less motion. */
export const reducedMotion = () => matches("(prefers-reduced-motion: reduce)");
/** A touch screen's pointer. */
export const coarsePointer = () => matches("(pointer: coarse)");
/** A phone's width: under Tailwind's `md` (768 px). */
export const narrow = () => matches("(max-width: 767px)");
