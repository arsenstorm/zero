import { Link } from "@tanstack/react-router";
import { cn } from "cn";
import {
  type ChangeEvent,
  type ComponentProps,
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useState,
} from "react";
import { Icon } from "./ui/icon";
import { searchInput } from "./ui/look";

// A page's items as a list of rows or a grid of cards: the user's choice, kept in this browser, one for every such
// page; rows until they pick.
export type View = "grid" | "list";
const KEY = "zero.view";
export function useView() {
  const [view, set] = useState<View>(() =>
    localStorage.getItem(KEY) === "grid" ? "grid" : "list"
  );
  return [
    view,
    (next: View) => {
      localStorage.setItem(KEY, next);
      return set(next);
    },
  ] as const;
}

// A row's or a card's ⋯: a round 32 px button, shown under the pointer (always on a touch screen).
const dots =
  "after:absolute after:-inset-1.5 md:after:hidden absolute flex size-8 items-center justify-center rounded-full text-muted opacity-0 transition-opacity duration-150 group-hover/row:opacity-100 hover:bg-hover hover:text-ink focus-visible:opacity-100 data-popup-open:opacity-100 pointer-coarse:opacity-100 [&_svg]:size-[18px]";
const focus =
  "ring-(--focus) ring-inset has-[a:focus-visible,button[data-cover]:focus-visible]:ring-2";

// The same item in either view: its classes only. `cover` is the link or button over the whole item; `words` holds
// its title over its detail.
// The list is the redesign's ListsRow: 60 px (68 on a phone), a title 14/20 500 over its detail, a 5 % hairline under
// each but the last; under the pointer a 5 % fill, radius 12, and no hairline. The grid's cards: 132 px, radius 16, a
// 1 px border, four to a 768 px column.
export const views = {
  grid: {
    list: "grid grid-cols-[repeat(auto-fill,minmax(176px,1fr))] gap-3",
    item: `group/row relative flex h-[132px] flex-col gap-3 rounded-2xl border border-border p-4 transition-[background-color] duration-150 hover:bg-hover active:bg-hover ${focus}`,
    icon: "size-[18px] text-muted",
    words: "flex min-w-0 flex-col gap-0.5",
    title: "line-clamp-2 text-sm font-medium text-pretty",
    detail: "line-clamp-2 text-sm text-pretty text-faint",
    foot: "mt-auto truncate text-sm text-faint tabular-nums",
    dots: `${dots} top-3 right-3`,
    cover: "absolute inset-0 rounded-2xl outline-none",
  },
  list: {
    list: "flex flex-col",
    item: `group/row relative flex h-[68px] shrink-0 items-center gap-3 border-b border-border-subtle px-3 transition-[background-color] duration-150 last:border-b-0 hover:rounded-xl hover:border-transparent hover:bg-hover active:bg-hover has-data-popup-open:rounded-xl has-data-popup-open:border-transparent has-data-popup-open:bg-hover md:h-[60px] ${focus}`,
    icon: "size-5 text-muted",
    words: "flex min-w-0 flex-1 flex-col",
    title:
      "min-w-0 truncate text-base leading-[22px] font-medium md:text-sm md:leading-5",
    detail: "min-w-0 truncate text-sm text-muted",
    // At the row's end, where its ⋯ shows under the pointer in its place (beside it on a touch screen, where the ⋯ stays).
    foot: "ml-auto shrink-0 pl-3 text-sm text-faint tabular-nums group-hover/row:group-has-[[aria-haspopup]]/row:opacity-0 group-has-data-popup-open/row:opacity-0 pointer-coarse:mr-9 pointer-coarse:opacity-100!",
    dots: `${dots} top-1/2 right-3 -translate-y-1/2`,
    cover: "absolute inset-0 rounded-xl outline-none",
  },
};

// Grid or list: two icons in one round well, the one shown raised.
export function ViewToggle({
  view,
  set,
}: {
  view: View;
  set: (view: View) => void;
}) {
  return (
    <fieldset
      aria-label="View"
      className="bg-hover flex min-w-0 shrink-0 gap-0.5 rounded-full p-1"
    >
      {(["list", "grid"] as const).map((v) => (
        <ViewButton key={v} set={set} v={v} view={view} />
      ))}
    </fieldset>
  );
}

function ViewButton({
  v,
  view,
  set,
}: {
  v: View;
  view: View;
  set: (view: View) => void;
}) {
  const pick = useCallback(() => set(v), [set, v]);
  return (
    <button
      aria-label={v === "grid" ? "Grid" : "List"}
      aria-pressed={view === v}
      className="text-faint hover:text-ink aria-pressed:bg-elevated-2 aria-pressed:text-ink relative flex h-9 w-10 items-center justify-center rounded-full transition-colors duration-150 aria-pressed:shadow-[0_0_0_0.5px_rgb(0_0_0/0.1),0_1px_2px_rgb(0_0_0/0.08)] md:h-7 md:w-8"
      onClick={pick}
      title={v === "grid" ? "Grid" : "List"}
      type="button"
    >
      <Icon
        className="size-4"
        name={v === "grid" ? "grid" : "unordered-list"}
      />
    </button>
  );
}

/** A search field's words: what's typed, `change` for its input, `clear`, and `keys` for its keys (Escape clears). */
export function useSearchWords() {
  const [search, setSearch] = useState("");
  const change = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setSearch(e.target.value),
    []
  );
  const clear = useCallback(() => setSearch(""), []);
  const keys = useCallback(
    (e: KeyboardEvent<HTMLInputElement>) => e.key === "Escape" && setSearch(""),
    []
  );
  return { search, change, clear, keys };
}

// A list's search field: a 36 px pill (40 on a phone) with a 15 % border, the magnifier and the words typed, its label
// its placeholder; focused, its border darker. `onClear`: with words in it, a button at its end that clears them.
// `className`: its width where it isn't the line's (a heading's).
const searchField =
  "flex h-10 min-w-0 flex-1 items-center gap-2 rounded-full border border-border-strong px-3 text-faint transition-colors duration-150 has-disabled:opacity-50 has-focus-visible:border-faint md:h-9 [&>svg]:size-[18px]";
export function SearchField({
  label,
  onClear,
  className,
  ...input
}: {
  label: string;
  onClear?: () => void;
  className?: string;
} & Omit<ComponentProps<"input">, "className">) {
  return (
    <label className={cn(searchField, className)}>
      <Icon className="size-[18px] shrink-0" name="magnifier" />
      <input
        aria-label={label}
        autoComplete="off"
        className={cn(searchInput, "placeholder:text-faint md:text-sm")}
        data-1p-ignore
        placeholder={label}
        spellCheck={false}
        type="search"
        {...input}
      />
      {onClear && input.value ? (
        <button
          aria-label="Clear search"
          className="hover:text-ink -mr-1 flex size-7 shrink-0 items-center justify-center rounded-full transition-colors duration-150"
          onClick={onClear}
          type="button"
        >
          <Icon className="size-[18px]" name="circle-xmark" />
        </button>
      ) : null}
    </label>
  );
}

// A page's name where its heading was, as the first of a trail.
export const crumbs =
  "flex h-8 min-w-0 items-center gap-1.5 text-[15px] font-medium";
export const crumb =
  "truncate rounded text-muted transition-colors duration-150 hover:text-ink";

// A page's heading, the same on every page, as Scratchpads': small and quiet, "Place › Page" (a top-level page its name
// alone), the page's h1. `up`: the place it is in, a link. `children`: the page's actions at the line's end. A phone's
// bar says the name instead, so the line is a wider screen's.
export function PageHead({
  title,
  up,
  children,
}: {
  title: string;
  up?: { to: string; label: string };
  children?: ReactNode;
}) {
  return (
    <div className="flex min-w-0 items-center justify-between gap-2 max-md:hidden">
      <nav aria-label="Where it is" className={crumbs}>
        {up ? (
          <>
            <Link className={`${crumb} shrink-0`} to={up.to}>
              {up.label}
            </Link>
            <Icon className="text-faint size-3 shrink-0" name="chevron-right" />
          </>
        ) : null}
        <h1 className="truncate">{title}</h1>
      </nav>
      {children}
    </div>
  );
}

// A list page's column (Inbox, Later, Loops, Scratchpads, Archived tasks): 768 px, under the 52 px of a top bar on a
// desk, 16 px in on a phone. `Page width="list"` with this as its className.
export const listColumn = "max-w-[840px] px-4 pt-2 md:pt-[72px]";

// A list page's head (the redesign's ListsHead): its title 24/29, a line under it when it says what the page is, and
// the page's actions at the right. A phone's bar says the name, so the head is a wider screen's.
export function ListHead({
  title,
  subtitle,
  children,
}: {
  title: string;
  subtitle?: string;
  children?: ReactNode;
}) {
  return (
    <div className="flex min-h-10 min-w-0 items-center gap-3 max-md:hidden">
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <h1 className="truncate text-2xl leading-[29px] font-normal">
          {title}
        </h1>
        {subtitle ? (
          <p className="text-muted text-base text-pretty">{subtitle}</p>
        ) : null}
      </div>
      {children ? (
        <div className="flex shrink-0 items-center gap-2">{children}</div>
      ) : null}
    </div>
  );
}

// A folded part of a list (Suggested by agents, Trash, a lead's closed workers): its chevron, its name 14/18 500 in
// secondary ink and its count at the right end. `indent`: inside a list, under a lead.
export function ListFold({
  label,
  count,
  open,
  onToggle,
  title,
  indent,
}: {
  label: string;
  count?: number;
  open: boolean;
  onToggle: () => void;
  title?: string;
  indent?: boolean;
}) {
  return (
    <button
      aria-expanded={open}
      className={`text-muted hover:text-ink flex h-11 shrink-0 items-center gap-1.5 pr-3 text-sm leading-[18px] font-medium transition-colors duration-150 md:h-10 ${indent ? "pl-3" : ""}`}
      onClick={onToggle}
      title={title}
      type="button"
    >
      <Icon
        className={`size-3 transition-transform duration-150 ${open ? "" : "-rotate-90"}`}
        name="chevron-down"
      />
      <span className="flex-1 text-left">{label}</span>
      {count === undefined ? null : (
        <span className="text-faint font-normal tabular-nums">{count}</span>
      )}
    </button>
  );
}

// The ghost rows over an empty list's words: two bars each (12 px in the chip fill, 10 px in the hover fill), fading.
const ghostRows = [
  ["w-[46%]", "w-[28%]", "opacity-100"],
  ["w-[62%]", "w-[22%]", "opacity-70"],
  ["w-[38%]", "w-[30%]", "opacity-45"],
  ["w-[54%]", "w-[26%]", "opacity-15"],
];

// An empty list (the redesign's ListsEmpty): its ghost rows, then what is missing 16/24 500, why or where it may be,
// and its one way on (`children`, a button). `waiting`: a list read empty the last time, until it's read again: its
// ghost alone, the words held in their place. `rows`: 0 for none (a card's).
export function ListEmpty({
  title,
  detail,
  children,
  rows = 3,
  role,
  waiting,
}: {
  title: string;
  detail?: ReactNode;
  children?: ReactNode;
  rows?: number;
  role?: "alert" | "status";
  waiting?: boolean;
}) {
  return (
    <div className="flex flex-col items-center gap-7 pt-6 pb-10" role={role}>
      {rows ? (
        <div aria-hidden className="flex flex-col self-stretch">
          {ghostRows.slice(0, rows).map(([a, b, fade]) => (
            <div
              className={`border-border-subtle flex h-[60px] flex-col justify-center gap-2 border-b pl-3 ${fade}`}
              key={a}
            >
              <span className={`bg-chip h-3 rounded-md ${a}`} />
              <span className={`bg-hover h-2.5 rounded-md ${b}`} />
            </div>
          ))}
        </div>
      ) : null}
      <div
        aria-hidden={waiting}
        className={`flex max-w-[380px] flex-col items-center gap-1 text-center ${waiting ? "invisible" : ""}`}
      >
        <h2 className="text-base font-medium text-balance">{title}</h2>
        {detail ? (
          <p className="text-muted text-sm text-pretty wrap-anywhere">
            {detail}
          </p>
        ) : null}
        {children ? (
          <div className="mt-6 flex flex-wrap items-center justify-center gap-2">
            {children}
          </div>
        ) : null}
      </div>
    </div>
  );
}
