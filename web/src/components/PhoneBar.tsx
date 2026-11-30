import { Link } from "@tanstack/react-router";
import { ChevronLeft } from "lucide-react";
import type { ReactNode } from "react";

// A page's top line: on a phone, back to the list; on a wider screen, the title alone.
export function PhoneBar({ title, children, phoneOnly }: { title: string; children?: ReactNode; phoneOnly?: boolean }) {
  return (
    <header className={`${phoneOnly ? "md:hidden " : ""}flex h-14 shrink-0 items-center gap-1 border-b border-line px-2 pt-[env(safe-area-inset-top)] md:px-6 md:border-transparent`}>
      <Link to="/" aria-label="Tasks" className="flex size-11 items-center justify-center rounded-lg hover:bg-hover md:hidden">
        <ChevronLeft aria-hidden className="size-5" />
      </Link>
      <h1 className="min-w-0 flex-1 truncate text-[15px] font-semibold" title={title}>
        {title}
      </h1>
      {children}
    </header>
  );
}
