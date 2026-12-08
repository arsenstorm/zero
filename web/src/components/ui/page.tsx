import { cn } from "cn";
import type { ReactNode } from "react";

// A page's column, as every page's: a list's 832 px (Inbox, Later, Archived tasks), a grid's 1040 (All tasks,
// Scratchpads, Loops), one thing's 760 (a note, a loop). `className` adds its gap or changes a padding.
const widths = {
  list: "max-w-[832px] px-3 pt-4 md:px-9 md:pt-10",
  wide: "max-w-[1040px] px-3 pt-4 md:px-9 md:pt-10",
  detail: "max-w-[760px] px-4 pt-5 md:px-6 md:pt-9",
};
export type PageWidth = keyof typeof widths;

/** The column's classes, for a page whose scroll holds something else around it (a skeleton). */
export const pageColumn = (width: PageWidth, className?: string) =>
  cn("mx-auto flex min-h-full flex-col pb-10", widths[width], className);

/** A page's scroll, under its bars, and its column. */
export function Page({
  width,
  className,
  children,
}: {
  width: PageWidth;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className={pageColumn(width, className)}>{children}</div>
    </div>
  );
}
