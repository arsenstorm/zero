import { useEffect } from "react";

/** Zero's tooltip for a control's title= (lib/tips.ts), loaded as a mouse first moves: none of it on the first load. */
export function useTips() {
  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    const first = () =>
      import("./tips").then((tips) => {
        if (!gone) {
          off = tips.start();
        }
      });
    addEventListener("pointermove", first, { once: true });
    return () => {
      gone = true;
      removeEventListener("pointermove", first);
      off?.();
    };
  }, []);
}
