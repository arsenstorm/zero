import { useCallback, useState } from "react";
import { dismiss, update, useUpdate } from "../lib/version";
import { Icon } from "./ui/icon";

// "Update": a newer build of the page is live (lib/version.ts). A click loads it; the page never reloads by itself.
// Never over a page's composer: the way down, "Rewound · Undo" and a docked card are there. A callout at the foot of
// the left sidebar on a wide screen (the user, 2026-12-04: not in the outer rail); on a phone a pill at the list's
// foot, placed by the caller.
// The update under way: the new build's files are read, then the page reloads (lib/version update).
function useUpdating() {
  const [busy, setBusy] = useState(false);
  const go = useCallback(() => {
    setBusy(true);
    update();
  }, []);
  return { busy, go };
}

const title = "A newer version of Zero is ready: load it";

/** At the sidebar's foot, under the task list: the list ends above it, so no row moves when it comes. Drawn as the
 * dialogs are (the page's surface, the float shadow, 16 px corners), with Zero's green for the one way on; no icon, as a dialog has none. */
export function UpdateCard() {
  const { busy, go } = useUpdating();
  if (!useUpdate()) {
    return null;
  }
  return (
    <section
      aria-label="Update available"
      className="border-menu-stroke bg-page shadow-float icons:hidden relative mx-2.5 mt-auto mb-2.5 flex shrink-0 flex-col gap-3 rounded-2xl border p-3 max-md:hidden"
    >
      <button
        aria-label="Not now"
        className="text-muted hover:bg-hover hover:text-ink absolute top-2 right-2 flex size-6 items-center justify-center rounded-md transition-colors duration-150"
        onClick={dismiss}
        title="Not now"
        type="button"
      >
        <Icon className="size-3" name="xmark" />
      </button>
      <div className="flex flex-col gap-0.5 pr-6">
        <h2 className="text-[13px] leading-4 font-semibold">
          Update available
        </h2>
        <p className="text-muted text-[12px] leading-4">
          A newer Zero is ready.
        </p>
      </div>
      <button
        className="bg-green text-page relative h-8 rounded-lg text-[13px] font-medium transition-[scale,opacity] duration-150 hover:opacity-90 active:scale-[0.96]"
        disabled={busy}
        onClick={go}
        title={title}
        type="button"
      >
        {busy ? "Updating…" : "Update"}
      </button>
    </section>
  );
}

export function UpdatePill({ className = "" }: { className?: string }) {
  const { busy, go } = useUpdating();
  if (!useUpdate()) {
    return null;
  }
  return (
    <button
      className={`border-line bg-composer text-green shadow-card z-30 flex h-7 items-center gap-1 rounded-full border pr-3 pl-2 text-[13px] font-medium transition-colors duration-150 after:absolute after:-inset-x-3 after:-inset-y-2 ${className}`}
      disabled={busy}
      onClick={go}
      title={title}
      type="button"
    >
      <Icon className="size-3.5 rotate-180" name="arrow-up" />
      {busy ? "Updating…" : "Update"}
    </button>
  );
}
