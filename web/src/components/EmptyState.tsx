import type { ReactNode } from "react";
import { Icon, type IconName } from "./ui/icon";

// Nothing to show, as the Mac's EmptyState: an icon in a soft circle, what would show here, and maybe the way to start one.
export function EmptyState({ icon, title, detail, children, className = "" }: { icon: IconName; title: string; detail?: string; children?: ReactNode; className?: string }) {
  return (
    <div className={`flex flex-1 flex-col items-center justify-center gap-3.5 px-6 pb-16 text-center ${className}`}>
      <span className="flex size-16 items-center justify-center rounded-full bg-selected text-muted">
        <Icon name={icon} className="size-[26px]" />
      </span>
      <div className="flex flex-col items-center gap-1.5">
        <h2 className="text-[17px] font-semibold">{title}</h2>
        {detail && <p className="max-w-[300px] text-[13px] text-pretty text-muted">{detail}</p>}
      </div>
      {children}
    </div>
  );
}
