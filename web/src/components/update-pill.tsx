import { dismiss, update, useUpdate } from "../lib/version";
import { Icon } from "./ui/icon";
import { primary } from "./ui/look";

// "Update": a newer build of the page is live (lib/version.ts). A click loads it; the page never reloads by itself.
// Never over a page's composer: the way down, "Rewound · Undo" and a docked card are there. A callout at the foot of
// the left sidebar on a wide screen (the user, 2026-12-04: not in the outer rail); on a phone a pill at the list's
// foot, placed by the caller.
const title = "A newer version of Zero is ready: load it";

/** At the sidebar's foot, under the task list: the list ends above it, so no row moves when it comes. */
export function UpdateCard() {
  if (!useUpdate()) {
    return null;
  }
  return (
    <section
      aria-label="Update available"
      className="border-stroke bg-raised icons:hidden relative mx-2.5 mt-2 mb-2.5 flex shrink-0 flex-col gap-2 rounded-xl border p-3 max-md:hidden"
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
        <h2 className="text-[13px] font-medium">Update available</h2>
        <p className="text-muted text-[12px] leading-4">
          A newer Zero is ready to load.
        </p>
      </div>
      <button
        className={`${primary} self-start`}
        onClick={update}
        title={title}
        type="button"
      >
        Update
      </button>
    </section>
  );
}

export function UpdatePill({ className = "" }: { className?: string }) {
  if (!useUpdate()) {
    return null;
  }
  return (
    <button
      className={`border-line bg-composer text-green shadow-card z-30 flex h-7 items-center gap-1 rounded-full border pr-3 pl-2 text-[13px] font-medium transition-colors duration-150 after:absolute after:-inset-x-3 after:-inset-y-2 ${className}`}
      onClick={update}
      title={title}
      type="button"
    >
      <Icon className="size-3.5 rotate-180" name="arrow-up" />
      Update
    </button>
  );
}
