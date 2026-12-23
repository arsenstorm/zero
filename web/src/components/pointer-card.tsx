import type { ReactNode } from "react";
import { floating, rowText } from "./ui/look";

/** New task's pointer to a step not taken yet (an agent's account, a Zero account): a card in the selector's look,
 * its name over a line, its actions at the end. */
export function PointerCard({
  title,
  detail,
  children,
}: {
  title: string;
  detail: string;
  children: ReactNode;
}) {
  return (
    <div className={`${floating} flex items-center gap-3 py-2.5 pr-2.5 pl-4`}>
      <div className={rowText}>
        <span className="text-menu-hot text-[15px] font-medium md:text-[13px]">
          {title}
        </span>
        <span className="text-muted text-[13px] text-pretty md:text-xs">
          {detail}
        </span>
      </div>
      {children}
    </div>
  );
}
