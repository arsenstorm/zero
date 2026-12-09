import { Link } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type ComponentProps,
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useState,
} from "react";
import { Icon } from "./ui/icon";
import { rowList, searchInput } from "./ui/look";

// A page's items as a grid of cards or a list of rows: the user's choice, kept in this browser, one for every such page.
export type View = "grid" | "list";
const KEY = "zero.view";
export function useView() {
  const [view, set] = useState<View>(() =>
    localStorage.getItem(KEY) === "list" ? "list" : "grid"
  );
  return [
    view,
    (next: View) => {
      localStorage.setItem(KEY, next);
      return set(next);
    },
  ] as const;
}

const dots =
  "after:absolute after:-inset-1.5 md:after:hidden absolute flex size-8 items-center justify-center rounded-md text-muted opacity-0 transition-opacity duration-150 group-hover/row:opacity-100 hover:bg-selected hover:text-ink focus-visible:opacity-100 data-popup-open:opacity-100 pointer-coarse:opacity-100 md:size-7";
const focus =
  "ring-(--focus) ring-inset has-[a:focus-visible,button[data-cover]:focus-visible]:ring-2";

// The same item in either view: its classes only. `cover` is the link or button over the whole item.
export const views = {
  grid: {
    list: "grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-3 md:-mx-4",
    item: `group/row relative flex h-[132px] flex-col rounded-2xl border border-stroke p-4 transition-[background-color] duration-150 hover:bg-hover active:bg-hover ${focus}`,
    icon: "size-5 text-muted",
    title: "mt-3 line-clamp-2 text-[15px] font-medium text-pretty md:text-sm",
    detail: "mt-0.5 line-clamp-2 text-[13px] text-pretty text-muted md:text-xs",
    foot: "mt-auto truncate text-[13px] text-muted tabular-nums md:text-xs",
    dots: `${dots} top-3 right-3`,
    cover: "absolute inset-0 rounded-2xl outline-none",
  },
  list: {
    list: `${rowList} md:-mx-4`,
    item: `group/row relative flex h-[52px] items-center gap-3 px-4 transition-[background-color] duration-150 hover:bg-hover active:bg-hover md:h-[41px] ${focus}`,
    icon: "size-4 text-muted",
    title: "min-w-0 truncate text-[15px] md:text-sm",
    detail: "min-w-0 flex-1 truncate text-[13px] text-muted md:text-xs",
    // At the row's end, where its ⋯ shows under the pointer in its place (beside it on a touch screen, where the ⋯ stays).
    foot: "ml-auto shrink-0 pl-3 text-[13px] text-muted tabular-nums group-hover/row:group-has-[[aria-haspopup]]/row:opacity-0 group-has-data-popup-open/row:opacity-0 pointer-coarse:mr-9 pointer-coarse:opacity-100! md:text-xs",
    dots: `${dots} top-1/2 right-2 -translate-y-1/2`,
    cover: "absolute inset-0 outline-none",
  },
};

// Grid or list: two icons in one well, the one shown raised.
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
      className="bg-well flex min-w-0 shrink-0 gap-0.5 rounded-lg p-0.5"
    >
      {(["grid", "list"] as const).map((v) => (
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
      className="text-muted hover:text-ink aria-pressed:bg-selected aria-pressed:text-ink relative flex size-10 items-center justify-center rounded-md transition-colors duration-150 max-md:after:absolute max-md:after:-inset-0.5 md:size-7"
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

// The search field at a page's top right: a magnifier and the words typed, its label its placeholder.
const searchField =
  "flex h-11 min-w-0 flex-1 items-center gap-2 rounded-lg bg-well px-3 text-muted has-disabled:opacity-50 has-focus-visible:ring-[1.5px] has-focus-visible:ring-ink/70 md:ml-auto md:h-8 md:w-[280px] md:flex-none";
export function SearchField({
  label,
  ...input
}: { label: string } & Omit<ComponentProps<"input">, "className">) {
  return (
    <label className={searchField}>
      <Icon className="size-3.5 shrink-0" name="magnifier" />
      <input
        aria-label={label}
        autoComplete="off"
        className={searchInput}
        data-1p-ignore
        placeholder={label}
        spellCheck={false}
        type="search"
        {...input}
      />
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
