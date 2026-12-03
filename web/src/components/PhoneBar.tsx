import { Link } from "@tanstack/react-router";
import { Icon } from "./ui/icon";
import type { ReactNode } from "react";
import { plain } from "../lib/plain";
import { Skeleton } from "./ui/skeleton";
import { useZero, zero } from "../lib/zero";

// A page's top line on a phone: back to the list, the title and its state. A wider screen has TopBar instead.
// `title` null: still loading, its place held. `lead`: on a worker's page, its lead's name before its own, quieter,
// whole up to 40% of the line (as TopBar's places), so the name is cut first. `actions`: at its end.
// `back`: where the phone's back arrow goes, when not to the tasks.
export function PhoneBar({
  title,
  lead,
  children,
  actions,
  back,
}: { title: string | null; lead?: string; children?: ReactNode; actions?: ReactNode; back?: { to: string; label: string } }) {
  // The machine out of reach a while (the list's line, hidden here): said, with a Retry, in the bar's own height.
  const lost = useZero((s) => s.status !== "ready" && (s.tries ?? 0) >= 4);
  return (
    <header
      className="flex h-[calc(56px+env(safe-area-inset-top))] shrink-0 items-center gap-1 border-b border-line px-2 pt-[env(safe-area-inset-top)] md:hidden"
    >
      <Link to={back?.to ?? "/"} aria-label={back?.label ?? "Tasks"} className="flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover">
        <Icon name="chevron-right" className="rotate-180 size-5" />
      </Link>
      <h1 className="flex min-w-0 flex-1 text-[15px] font-semibold" title={title === null ? undefined : lead ? `${lead} › ${title}` : title}>
        {lead && (
          <span className="flex max-w-[40%] shrink-0 font-normal text-muted">
            <span className="min-w-0 truncate">{plain(lead)}</span>
            {"\u00a0›\u00a0"}
          </span>
        )}
        <Skeleton data={title} sample="A task's name" label="Loading the name" className="min-w-0">
          {(name) => <span className="block truncate">{plain(name)}</span>}
        </Skeleton>
      </h1>
      {lost && (
        <button type="button" onClick={() => zero.retryNow()} title="Can't reach your machine" className="h-11 shrink-0 px-2 text-[13px] text-muted">
          Offline · <span className="font-medium text-ink">Retry</span>
        </button>
      )}
      {actions}
      {/* A 44 px slot, as the back button's at the other end, so its icon sits as far in. */}
      {children && <span className="flex size-11 shrink-0 items-center justify-center">{children}</span>}
    </header>
  );
}
