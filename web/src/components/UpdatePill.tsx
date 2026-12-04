import { update, useUpdate } from "../lib/version";
import { Icon } from "./ui/icon";
import { SidebarMenuButton } from "./ui/sidebar";

// "Update": a newer build of the page is live (lib/version.ts). A click loads it; the page never reloads by itself.
// Never over a page's composer: the way down, "Rewound · Undo" and a docked card are there. In the rail's foot on a
// wide screen; on a phone a pill at the list's foot, placed by the caller.
const title = "A newer version of Zero is ready: load it";

/** In the rail's foot, above the accounts' ring: its room is the rail's own, so nothing moves when it comes. */
export function RailUpdate() {
  if (!useUpdate()) {
    return null;
  }
  return (
    <SidebarMenuButton
      aria-label="Update Zero"
      onClick={update}
      size="rail"
      tooltip="Update Zero"
    >
      <Icon className="size-[15px] rotate-180 text-green" name="arrow-up" />
    </SidebarMenuButton>
  );
}

export function UpdatePill({ className = "" }: { className?: string }) {
  if (!useUpdate()) {
    return null;
  }
  return (
    <button
      className={`z-30 flex h-7 items-center gap-1 rounded-full border border-line bg-composer pr-3 pl-2 text-[13px] font-medium text-green shadow-card transition-colors duration-150 after:absolute after:-inset-x-3 after:-inset-y-2 ${className}`}
      onClick={update}
      title={title}
      type="button"
    >
      <Icon className="size-3.5 rotate-180" name="arrow-up" />
      Update
    </button>
  );
}
