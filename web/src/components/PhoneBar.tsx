import { Link } from "@tanstack/react-router";
import { Icon } from "./ui/icon";
import type { ReactNode } from "react";
import { plain } from "../lib/plain";

// A page's top line on a phone: back to the list, the title and its state. A wider screen has TopBar instead.
// `lead`: on a worker's page, its lead's name, before its own, quieter and cut first. `actions`: at its end, on every
// screen.
// `back`: where the phone's back arrow goes, when not to the tasks.
export function PhoneBar({
  title,
  lead,
  children,
  actions,
  back,
}: { title: string; lead?: string; children?: ReactNode; actions?: ReactNode; back?: { to: string; label: string } }) {
  return (
    <header
      className="flex h-14 shrink-0 items-center gap-1 border-b border-line px-2 pt-[env(safe-area-inset-top)] md:hidden"
    >
      <Link to={back?.to ?? "/"} aria-label={back?.label ?? "Tasks"} className="flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover">
        <Icon name="chevron-right" className="rotate-180 size-5" />
      </Link>
      <h1 className="flex min-w-0 flex-1 text-[15px] font-semibold" title={lead ? `${lead} › ${title}` : title}>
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
      {children && <span className="flex size-11 shrink-0 items-center justify-center">{children}</span>}
    </header>
  );
}
