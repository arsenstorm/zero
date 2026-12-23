import type { ReactNode } from "react";
import { Sidebar } from "./ui/sidebar";
import { UpdateCard } from "./update-pill";

// Every left sidebar's column (the tasks', Settings', the Inbox's, and Settings' frame while its code comes): the
// same surface, folding to icons, and at its foot the Update card when a newer build is live. One place, so no
// sidebar is ever without it.
const column =
  "border-stroke bg-sidebar w-full shrink-0 overflow-hidden border-r max-md:hidden";

export function SideColumn({
  label,
  className,
  children,
  foot,
}: {
  label: string;
  // Replaces the column's own classes (the tasks' sidebar also shows on a phone).
  className?: string;
  children: ReactNode;
  // Under the Update card: the phone drawer's account row.
  foot?: ReactNode;
}) {
  return (
    <Sidebar
      className={className ?? column}
      collapsible="icon"
      render={<nav aria-label={label} />}
    >
      {children}
      <UpdateCard />
      {foot}
    </Sidebar>
  );
}
