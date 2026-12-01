// The Mac's SelectorView, shared by every popup: one card (radius 14, a 6 px inset, so a row's 8 px corners are
// concentric with it), 32 px rows, a check on the current one, no entrance animation (it opens instantly).
export const card =
  "isolate z-50 max-h-(--available-height) min-w-(--anchor-width) overflow-y-auto overscroll-contain rounded-[14px] border border-menu-stroke bg-menu p-1.5 text-menu-text shadow-float outline-none";
export const row =
  "relative flex h-8 w-full pointer-coarse:h-11 pointer-coarse:text-[15px] cursor-default items-center gap-2 rounded-lg pr-3 pl-2 text-[13px] font-[450] whitespace-nowrap outline-none select-none data-disabled:opacity-40 data-highlighted:bg-menu-hover data-highlighted:text-menu-hot [&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:text-menu-icon";
export const line = "-mx-1.5 mt-1.5 mb-[5px] h-px bg-menu-line";
// A selector's button in a toolbar (the composer's row): a quiet pill, its value and a chevron.
export const pill =
  "flex h-11 min-w-0 items-center gap-1 rounded-full px-3 text-sm text-muted transition-colors duration-150 select-none hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink md:h-9";
