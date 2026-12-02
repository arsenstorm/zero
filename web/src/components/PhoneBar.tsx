import { Link } from "@tanstack/react-router";
import { Icon } from "./ui/icon";
import type { ReactNode } from "react";
import { plain } from "../lib/plain";

// A page's top line: on a phone, back to the list, the title and its state. On a wider screen only a task's (`strip`)
// shows, in the strip above the card, as the Mac's title bar names only what has no title in its page; elsewhere the
// strip stays, empty. There it sits 20 px into the page as the Mac's title bar has it (the rail's 48 px, the card's edge, the
// sidebar's width and its edge), sliding with the sidebar as it snaps, never behind the pointer.
// `lead`: on a worker's page, its lead's name, before its own, quieter and cut first. `actions`: at its end, on every
// screen.
// `back`: where the phone's back arrow goes, when not to the tasks.
export function PhoneBar({
  title,
  lead,
  children,
  actions,
  strip,
  back,
}: { title: string; lead?: string; children?: ReactNode; actions?: ReactNode; strip?: boolean; back?: { to: string; label: string } }) {
  return (
    <header
      className={`${strip ? "" : "md:hidden "}flex h-14 shrink-0 items-center gap-1 border-b border-line px-2 pt-[env(safe-area-inset-top)] md:fixed md:top-0 md:z-20 md:right-1 md:left-[calc(var(--sidebar-width)+70px)] md:h-[38px] md:border-0 md:p-0 md:transition-[left] md:duration-200 md:ease-[cubic-bezier(0.215,0.61,0.355,1)] motion-reduce:transition-none md:group-data-resizing/sidebar-wrapper:transition-none`}
    >
      <Link to={back?.to ?? "/"} aria-label={back?.label ?? "Tasks"} className="flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover md:hidden">
        <Icon name="chevron-right" className="rotate-180 size-5" />
      </Link>
      <h1 className="flex min-w-0 flex-1 text-[15px] font-semibold md:text-[13px] md:font-medium" title={lead ? `${lead} › ${title}` : title}>
        {lead && (
          <span className="min-w-[4ch] truncate font-normal text-muted">
            {`${plain(lead)}\u00a0›\u00a0`}
          </span>
        )}
        {/* Cut last after a lead; alone, flex shrinks a factor under 1 only that much, so it would overflow. */}
        <span className={`min-w-0 truncate ${lead ? "shrink-[0.01]" : ""}`}>{plain(title)}</span>
      </h1>
      {actions}
      {/* A 44 px slot, as the back button's at the other end, so its icon sits as far in. */}
      {children && <span className="flex size-11 shrink-0 items-center justify-center md:hidden">{children}</span>}
    </header>
  );
}
