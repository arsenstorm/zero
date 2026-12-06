import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useState,
} from "react";
import { EmptyState, emptyAction } from "../components/empty-state";
import { LaterRowMenu, NewNote } from "../components/later";
import { PhoneBar } from "../components/phone-bar";
import { Icon } from "../components/ui/icon";
import { field, ghost, iconButton } from "../components/ui/look";
import { grows, Skeleton } from "../components/ui/skeleton";
import { searchField } from "../components/view";
import { useCount } from "../lib/shape";
import { stamp } from "../lib/words";
import { type LaterItem, useZero, zero } from "../lib/zero";

export const Route = createFileRoute("/later/")({ component: LaterPage });

// Later, as the Mac's: what the user saved (notes, and tasks saved whole), open ones first, then the newest; done ones
// struck through and faded; what agents saved unasked folded at the foot, under Suggested by agents.
function LaterPage() {
  const status = useZero((s) => s.status);
  const items = useZero((s) => s.later);
  // As many bones as it had notes the last time; none then, and nothing is drawn until the list is read.
  const kept = useCount(
    "later",
    items?.filter((i) => !i.suggested || i.done).length
  );
  const [bones] = useState(() => sample.slice(0, kept));
  const [error, setError] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [unfolded, setUnfolded] = useState(false);
  const [writing, setWriting] = useState(false);
  const navigate = useNavigate();
  useEffect(() => {
    if (status === "ready") {
      zero.laterList().then(
        () => setError(null),
        (e: Error) => setError(e.message)
      );
    }
  }, [status]);
  const unfold = useCallback(() => setUnfolded((was) => !was), []);
  const write = useCallback(() => setWriting(true), []);
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setSearch(e.target.value),
    []
  );
  const clear = useCallback(() => setSearch(""), []);
  const key = useCallback(
    (e: KeyboardEvent<HTMLInputElement>) => e.key === "Escape" && setSearch(""),
    []
  );
  const saved = useCallback(
    (id: string) => navigate({ to: "/later/$id", params: { id } }),
    [navigate]
  );

  const words = search.trim().toLowerCase();
  let listing: ReactNode = null;
  if (error) {
    listing = (
      <EmptyState
        detail={error}
        ghost="lines"
        role="alert"
        title="Zero couldn't list Later"
      />
    );
  } else if (items || kept) {
    listing = (
      <Skeleton
        className={grows}
        data={items}
        label="Loading Later"
        sample={bones}
      >
        {(list) => (
          <Listed
            items={list}
            onClear={clear}
            onUnfold={unfold}
            onWrite={write}
            unfolded={unfolded}
            words={words}
          />
        )}
      </Skeleton>
    );
  } else {
    // None the last time: until the list is read, its ghost alone, the words held in their place.
    listing = <EmptyState ghost="lines" title="No notes yet" waiting />;
  }
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Later" />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex min-h-full max-w-[832px] flex-col gap-4 px-3 pt-4 pb-10 md:px-9 md:pt-10">
          <div className="flex items-center justify-between max-md:hidden">
            <h1 className="text-[28px] leading-tight font-semibold">Later</h1>
            <button className={ghost} onClick={write} type="button">
              <Icon className="size-4" name="compose" />
              New note
            </button>
          </div>
          {/* A phone's: the field and New note on one line, as Scratchpads' and Loops'. */}
          <div className="flex items-center gap-2 md:hidden">
            <label className={searchField}>
              <Icon className="size-3.5 shrink-0" name="magnifier" />
              <input
                aria-label="Search Later"
                autoComplete="off"
                className="text-ink placeholder:text-muted min-w-0 flex-1 bg-transparent text-base outline-none [&::-webkit-search-cancel-button]:hidden"
                data-1p-ignore
                onChange={type}
                onKeyDown={key}
                placeholder="Search Later"
                spellCheck={false}
                type="search"
                value={search}
              />
            </label>
            <button
              aria-label="New note"
              className={iconButton}
              onClick={write}
              title="New note"
              type="button"
            >
              <Icon className="size-4" name="compose" />
            </button>
          </div>
          <input
            aria-label="Search Later"
            autoComplete="off"
            className={`${field} max-md:hidden`}
            data-1p-ignore
            onChange={type}
            placeholder="Search"
            spellCheck={false}
            type="search"
            value={search}
          />
          {listing}
        </div>
      </div>
      <NewNote onOpenChange={setWriting} onSaved={saved} open={writing} />
    </div>
  );
}

// Until the list comes, Skullet draws its rows' bars in its shape.
const sample: LaterItem[] = [1, 2, 3, 4, 5, 6, 7, 8].map((n) => ({
  id: `${n}`,
  note: "A note saved for later",
  task: "The task it came from",
  links: [],
  files: [],
  created: 0,
  done: false,
  suggested: false,
  link: "",
}));

function Listed({
  items,
  words,
  unfolded,
  onUnfold,
  onWrite,
  onClear,
}: {
  items: LaterItem[];
  words: string;
  unfolded: boolean;
  onUnfold: () => void;
  onWrite: () => void;
  onClear: () => void;
}) {
  const found = items.filter(
    (i) => !words || `${i.note}\n${i.task ?? ""}`.toLowerCase().includes(words)
  );
  const suggested = found.filter((i) => i.suggested && !i.done);
  const kept = found.filter((i) => !i.suggested || i.done);
  if (!items.length) {
    return (
      <EmptyState
        detail="Tasks you save for later wait here, paused, with the notes agents save for you."
        ghost="lines"
        title="No notes yet"
      >
        <button className={emptyAction} onClick={onWrite} type="button">
          New note
        </button>
      </EmptyState>
    );
  }
  if (!found.length) {
    return (
      <EmptyState
        detail="No note or task in Later has these words."
        ghost="lines"
        title="Nothing in Later matches"
      >
        <button className={emptyAction} onClick={onClear} type="button">
          Clear search
        </button>
      </EmptyState>
    );
  }
  // Its own gap: inside Skullet's wrapper the page's doesn't reach these.
  return (
    <div className="flex flex-col gap-4">
      {kept.length > 0 && <Items items={kept} label="Later" />}
      {suggested.length > 0 && (
        <section
          aria-label="Suggested by agents"
          className="flex flex-col gap-2"
        >
          <button
            aria-expanded={unfolded}
            className="text-muted hover:text-ink flex h-11 items-center gap-2 rounded-lg px-1 text-[13px] transition-colors duration-150 md:h-8"
            onClick={onUnfold}
            title="Saved without you asking: keep the ones you want, the rest go a week after they were saved"
            type="button"
          >
            <Icon
              className={`size-3.5 transition-transform duration-150 ${unfolded ? "" : "-rotate-90"}`}
              name="chevron-down"
            />
            <span className="flex-1 text-left">Suggested by agents</span>
            <span className="tabular-nums">{suggested.length}</span>
          </button>
          {unfolded ? (
            <Items items={suggested} label="Suggested by agents" />
          ) : null}
        </section>
      )}
    </div>
  );
}

// Each item a row: its note, then the task it came from (or that it is one, or when it was saved); done ones struck
// through and faded.
// An item's second line: a saved task's state (its name is the line above), else what it came from or when.
function laterLine(item: LaterItem) {
  if (item.resume) {
    return item.done ? "Resumed" : "Task";
  }
  return item.task ?? `Saved ${stamp(item.created * 1000)}`;
}

function Items({ label, items }: { label: string; items: LaterItem[] }) {
  return (
    <ul
      aria-label={label}
      className="divide-stroke border-stroke divide-y overflow-hidden rounded-2xl border"
    >
      {items.map((item) => (
        <li key={item.id}>
          <LaterRowMenu item={item}>
            <Link
              className={`hover:bg-hover active:bg-hover flex h-[60px] flex-col justify-center gap-0.5 px-4 transition-colors duration-150 md:h-[52px] ${item.done ? "opacity-55" : ""}`}
              params={{ id: item.id }}
              to="/later/$id"
            >
              <span
                className={`truncate text-[15px] md:text-sm ${item.done ? "decoration-muted line-through" : ""}`}
              >
                {item.note}
              </span>
              <span className="text-muted truncate text-[13px] leading-4 tabular-nums md:text-xs">
                {/* A saved task: Task while it waits, Resumed once it is (its name is the line above: C-3). */}
                {laterLine(item)}
              </span>
            </Link>
          </LaterRowMenu>
        </li>
      ))}
    </ul>
  );
}
