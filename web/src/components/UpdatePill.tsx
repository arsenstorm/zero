import { useLayoutEffect, useRef, useState } from "react";
import { update, useUpdate } from "../lib/version";
import { Icon } from "./ui/icon";

// "Update": a newer build of the page is live (lib/version.ts). A small quiet pill, centred just above the composer
// where the page has one, else at the page's foot; over the page, so nothing moves when it comes. A click loads the new
// build. Drawn once, by the root, inside the page's own box (`within`: its id).
export function UpdatePill({ within, path }: { within: string; path: string }) {
  const there = useUpdate();
  const pill = useRef<HTMLButtonElement>(null);
  // Its distance from the page's top when a composer is there: just above it. Null: the page's foot.
  const [top, setTop] = useState<number | null>(null);
  useLayoutEffect(() => {
    if (!there) return;
    const page = document.getElementById(within);
    if (!page) return;
    const place = () => {
      // The composer: the page's last form with a text box in it.
      const box = [...page.querySelectorAll("form")].reverse().find((form) => form.querySelector("textarea"));
      const at = box ? box.getBoundingClientRect().top - page.getBoundingClientRect().top - 28 - 10 : null;
      setTop(at !== null && at > 0 ? Math.round(at) : null);
    };
    place();
    // The composer grows with its words, and comes and goes with the page.
    const sizes = new ResizeObserver(place);
    sizes.observe(page);
    for (const form of page.querySelectorAll("form")) sizes.observe(form);
    const comes = new MutationObserver(place);
    comes.observe(page, { childList: true, subtree: true });
    return () => (sizes.disconnect(), comes.disconnect());
  }, [there, within, path]);
  if (!there) return null;
  return (
    <button
      ref={pill}
      type="button"
      title="A newer version of Zero is ready: load it"
      onClick={update}
      style={top === null ? undefined : { top }}
      className={`absolute left-1/2 z-30 flex h-7 -translate-x-1/2 items-center gap-1 rounded-full border border-line bg-composer pr-3 pl-2 text-[13px] font-medium text-green shadow-card transition-colors duration-150 hover:bg-hover pointer-coarse:after:absolute pointer-coarse:after:-inset-x-3 pointer-coarse:after:-inset-y-2 ${top === null ? "bottom-[calc(24px+env(safe-area-inset-bottom))]" : ""}`}
    >
      <Icon name="arrow-up" className="size-3.5 rotate-180" />
      Update
    </button>
  );
}
