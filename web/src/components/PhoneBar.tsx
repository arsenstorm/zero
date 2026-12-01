import { Link } from "@tanstack/react-router";
import { ChevronLeft } from "lucide-react";
import type { ReactNode } from "react";

// A page's top line: on a phone, back to the list, the title and its state; on a wider screen, the title alone in the
// strip above the card, 20 px into the page as the Mac's title bar has it (the card's 4 px, its edge, the sidebar's
// 250 and its edge).
export function PhoneBar({ title, children, phoneOnly }: { title: string; children?: ReactNode; phoneOnly?: boolean }) {
  return (
    <header
      className={`${phoneOnly ? "md:hidden " : ""}flex h-14 shrink-0 items-center gap-1 border-b border-line px-2 pt-[env(safe-area-inset-top)] md:fixed md:top-0 md:right-1 md:left-[276px] md:h-[38px] md:border-0 md:p-0`}
    >
      <Link to="/" aria-label="Tasks" className="flex size-11 items-center justify-center rounded-lg hover:bg-hover md:hidden">
        <ChevronLeft aria-hidden className="size-5" />
      </Link>
      <h1 className="min-w-0 flex-1 truncate text-[15px] font-semibold md:text-[13px] md:font-medium" title={title}>
        {title}
      </h1>
      <span className="contents md:hidden">{children}</span>
    </header>
  );
}
