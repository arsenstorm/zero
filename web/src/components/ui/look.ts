// Every popup's one card, the redesign's Menu: radius 16, a 10 px inset, its rows 36 px with 12 px corners, the
// elevated fill at 90 % over a blur, a 0.5 px ring and a soft drop shadow; no entrance animation (it opens instantly).
// `floating` is that card's surface alone, for anything else that floats over the page (a peek, the @ suggestions, a
// notice over the composer).
export const floating =
  "rounded-2xl bg-menu/90 text-menu-text shadow-float ring-[0.5px] ring-menu-stroke backdrop-blur-sm";
export const card = `${floating} isolate z-50 max-h-(--available-height) min-w-(--anchor-width) overflow-y-auto overscroll-contain p-2.5 outline-none`;
// A row: its 18 px icon in a 20 px box, 10 px from its words, in the words' colour.
export const row =
  "relative flex h-9 w-full pointer-coarse:h-11 pointer-coarse:text-[15px] cursor-default items-center gap-2.5 rounded-xl px-2.5 text-sm whitespace-nowrap outline-none select-none data-disabled:opacity-40 data-highlighted:bg-menu-hover data-highlighted:text-menu-hot [&_svg]:mx-px [&_svg]:size-[18px] [&_svg]:shrink-0 [&_svg]:text-menu-icon";
export const line = "mx-2.5 my-1 h-px bg-menu-line";
// A selector's button in a toolbar (the composer's row): a quiet pill, its value and a chevron.
export const pill =
  "flex h-11 min-w-0 items-center gap-1 rounded-full px-3 text-sm text-muted transition-colors duration-150 select-none hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink md:h-9";

// The context over the composer's box, in its tray: a quiet chip, its icon and its name (`fact`), and as a pick (`chip`)
// a small chevron after them and a fill on hover.
export const fact =
  "flex h-7 min-w-0 items-center gap-1 rounded-full px-2 text-[13px] text-muted select-none md:h-6";
export const chip = `${fact} transition-colors duration-150 hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink [&>.inline-block:last-child]:size-2.5`;

// Buttons and fields, one of each role, for every page and dialog.
// A plain button (a dialog's Cancel): ink words, a fill on hover.
// A dialog's buttons: on a phone 44 px to hit around the same 36 px look, as `ghost`.
export const button =
  "relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden h-9 rounded-lg px-3.5 text-sm font-medium transition-[background-color] duration-150 hover:bg-hover active:brightness-90 disabled:opacity-40 md:h-8";
// The one main action of a view: filled.
export const primary =
  "relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden h-9 rounded-lg bg-knob px-3.5 text-sm font-medium text-on-knob transition-[filter] duration-150 active:brightness-90 disabled:opacity-40 md:h-8";
// A destructive dialog's confirm: filled red.
export const danger =
  "relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden h-9 rounded-lg bg-red px-3.5 text-sm font-medium text-white transition-[filter] duration-150 active:brightness-90 disabled:opacity-40 md:h-8";
// A page's destructive action in its last row: red words on a red tint.
export const dangerSoft =
  "relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden h-9 rounded-lg bg-red/10 px-3 text-sm font-medium text-red transition-[background-color] duration-150 hover:bg-red/15 active:brightness-90 disabled:opacity-40 md:h-8";
// A secondary action in a row or a heading: muted words, a fill on hover; on a phone, 44 px to hit, as often the row's
// only target, around the same 36 px look.
export const ghost =
  "relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden flex h-9 items-center gap-1.5 rounded-lg px-2.5 text-sm font-medium text-muted transition-[color,background-color] duration-150 hover:bg-hover hover:text-ink active:brightness-90 disabled:opacity-40 data-[popup-open]:bg-hover data-[popup-open]:text-ink md:h-8";
// A pick of a few drawn as buttons: a radio, hidden in its label, which shows the pick (has-checked:) and the focus.
export const radio =
  "cursor-default select-none has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-(--focus)";
// On a touch screen, 44 px to hit around small words.
export const hit =
  "relative pointer-coarse:after:absolute pointer-coarse:after:-inset-x-1 pointer-coarse:after:-inset-y-3";
// A section's or a row's action in words, as the Mac's plain buttons: a fill on hover.
export const textAction = `${hit} rounded-md px-1.5 text-muted transition-colors duration-150 hover:bg-hover hover:text-ink`;
// A button that is only its icon, in a row or at a page's top (a row's ⋯, Copy, New scratchpad): what it does on hover.
export const iconButton =
  "flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-[color,background-color] duration-150 hover:bg-hover hover:text-ink disabled:opacity-40 data-[popup-open]:bg-hover md:size-8";
// A page's top bar's icon button (its ⋯, a task's menu): 28 px on a desk, its hit 40 around it.
export const barButton =
  "text-muted hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink relative flex size-11 shrink-0 items-center justify-center rounded-lg transition-colors duration-150 md:size-7 md:rounded-[7px] md:before:absolute md:before:-inset-1.5";
// A strip's action in words over the composer (Open, Stop): 24 px on a desk, 44 to hit on a phone.
export const stripAction =
  "text-ink hover:bg-hover relative h-11 rounded-md px-2.5 transition-colors duration-150 md:h-6 md:px-1.5 md:before:absolute md:before:-inset-y-0.5";
// A list of rows on a page or a sheet, bordered, its rows divided by hairlines.
export const rowList =
  "divide-stroke border-stroke divide-y overflow-hidden rounded-2xl border";
// A settings group (and any card on a settings page): one raised surface on the page, as the Mac's grouped settings,
// its rows divided by hairlines. A row's text is 16 px in from the card's edges unless the row sets its own padding
// (`:where` weighs nothing, so any padding class on the li wins); a lit row is square, the card's corners clip it.
// It bleeds past the column by its rows' 16 px, so its text lines up with the headings over it (not on a phone, where
// the column's own margin is less than that).
export const surface = "rounded-2xl bg-raised md:-mx-4";
export const group = `${surface} overflow-hidden divide-y divide-line [:where(&>li)]:px-4 [&>.lit]:rounded-none`;
// A row's words (a setting, an account, a device, a card's): its name over a quieter line, the stack taking the room
// left by the row's controls. Add `truncate` or `text-pretty` for how a row cuts or wraps its words.
export const rowText = "flex min-w-0 flex-1 flex-col gap-0.5";
export const rowName = "text-[15px] font-medium md:text-sm";
export const rowDetail = "text-muted text-[13px] md:text-xs";
// A row of a settings list (a project, a device, an account): 52 px on a desk, 60 on a phone; its padding is its own.
export const settingRow = "flex h-[60px] items-center gap-3 md:h-[52px]";
// A small tag beside a row's name (Default, Expired, a key's state): a pill on the well, muted unless it says more.
export const tag = "bg-well rounded-full px-2 py-0.5 text-xs font-medium";
// A setting's control at the end of its row (a choice, Change…): a round pill tinted from the card's fill, flat, so it
// reads as a control and not as words; its hover a tint over its own fill; on a phone 44 px to hit around a 36 px look.
export const control =
  "relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden inline-flex h-9 shrink-0 items-center gap-1.5 rounded-full bg-[color-mix(in_oklab,var(--raised),var(--ink)_9%)] px-3.5 text-sm font-medium text-ink duration-150 select-none before:pointer-events-none before:absolute before:inset-0 before:rounded-[inherit] before:bg-hover before:opacity-0 before:transition-opacity before:duration-150 hover:before:opacity-100 disabled:opacity-40 disabled:before:opacity-0 data-[popup-open]:before:opacity-100 md:h-[30px] md:px-[13px] md:text-[13px]";

// A text field: 16 px on a phone, so iOS doesn't zoom; `area` for several lines. In Zero for Mac, the Mac's focus ring
// whenever it has the focus, as a Mac field's.
const well =
  "w-full rounded-xl border border-stroke bg-composer px-3.5 text-base outline-none placeholder:text-faint focus-visible:border-muted disabled:opacity-50 md:text-sm pointer-coarse:text-base mac:focus:[outline:auto_3px_-webkit-focus-ring-color] mac:focus:outline-offset-0";
export const field = `${well} h-11 md:h-9`;
// A field's name over it, the whole a label: `<label className={fieldLabel}>Name<input className={field} /></label>`.
export const fieldLabel = "flex flex-col gap-1.5 text-sm font-medium";
export const area = `${well} py-2`;

// A page's words, one of each role. A thing's own title, 28 px: a pad's, a note's, a loop's, and a step's outside the
// app's frame (Pairing, Zero account); a page's heading is view.tsx's PageHead, small and quiet.
export const pageTitle = "text-[28px] leading-tight font-semibold";
// A section's heading in a page or a step (Zero account, Join, Pairing).
export const heading = "text-[15px] font-semibold";
// Muted words under a heading, or a dialog's description.
export const hint = "text-muted text-sm text-pretty";
// What went wrong, in a page's or a step's words.
export const fault = "text-red text-sm text-pretty";

// The words typed in a search field (a page's, Settings'): no field of their own, the field is around them.
export const searchInput =
  "text-ink placeholder:text-muted min-w-0 flex-1 bg-transparent text-base outline-none md:text-[13px] pointer-coarse:text-base [&::-webkit-search-cancel-button]:hidden";

// A link in a property's words (AGENTS.md): medium weight on a dashed underline, no icon, no blue.
export const propertyLink =
  "font-medium underline decoration-dashed decoration-faint underline-offset-4 transition-colors duration-150 hover:decoration-muted";
// The same in a conversation's or a card's smaller words: ink, its underline closer and darker.
export const wordLink =
  "text-ink decoration-muted hover:decoration-ink font-medium underline decoration-dashed underline-offset-[3px] transition-colors duration-150";
