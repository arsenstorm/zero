import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import { cn } from "cn";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { LaterRowMenu, NewNote } from "../components/later";
import { PhoneBar } from "../components/phone-bar";
import { Icon } from "../components/ui/icon";
import { button, ghost, iconButton } from "../components/ui/look";
import { Page } from "../components/ui/page";
import { grows, Skeleton } from "../components/ui/skeleton";
import {
  ListEmpty,
  ListFold,
  ListHead,
  listColumn,
  SearchField,
  useSearchWords,
  views,
} from "../components/view";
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
  const { search, change: type, clear, keys: key } = useSearchWords();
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
  const saved = useCallback(
    (id: string) => navigate({ to: "/later/$id", params: { id } }),
    [navigate]
  );

  const words = search.trim().toLowerCase();
  let listing: ReactNode = null;
  if (error) {
    listing = (
      <ListEmpty detail={error} role="alert" title="Zero couldn't list Later" />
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
    listing = <ListEmpty title="No notes yet" waiting />;
  }
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Later" />
      <Page className={`${listColumn} gap-2 md:gap-5`} width="list">
        <ListHead title="Later">
          <button className={ghost} onClick={write} type="button">
            <Icon name="compose" />
            New note
          </button>
        </ListHead>
        {/* A phone's: the field and New note on one line, as Scratchpads' and Loops'. */}
        <div className="flex items-center gap-2">
          <SearchField
            label="Search Later"
            onChange={type}
            onClear={clear}
            onKeyDown={key}
            value={search}
          />
          <button
            aria-label="New note"
            className={cn(
              iconButton,
              "text-ink rounded-full md:hidden md:size-9"
            )}
            onClick={write}
            title="New note"
            type="button"
          >
            <Icon className="size-5" name="compose" />
          </button>
        </div>
        {listing}
      </Page>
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
      <ListEmpty
        detail="Tasks you save for later wait here, paused, with the notes agents save for you."
        title="No notes yet"
      >
        <button className={button} onClick={onWrite} type="button">
          New note
        </button>
      </ListEmpty>
    );
  }
  if (!found.length) {
    return (
      <ListEmpty
        detail="No note or task in Later has these words."
        title="Nothing in Later matches"
      >
        <button className={button} onClick={onClear} type="button">
          Clear search
        </button>
      </ListEmpty>
    );
  }
  // Its own gap: inside Skullet's wrapper the page's doesn't reach these.
  return (
    <div className="flex flex-col gap-2 md:gap-5">
      {kept.length > 0 && <Items items={kept} label="Later" />}
      {suggested.length > 0 && (
        <section aria-label="Suggested by agents" className="flex flex-col">
          <ListFold
            count={suggested.length}
            label="Suggested by agents"
            onToggle={onUnfold}
            open={unfolded}
            title="Saved without you asking: keep the ones you want, the rest go a week after they were saved"
          />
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
  const look = views.list;
  return (
    <ul aria-label={label} className={look.list}>
      {items.map((item) => (
        <LaterRowMenu bare={sample.includes(item)} item={item} key={item.id}>
          <Link
            aria-label={item.note}
            className={look.cover}
            params={{ id: item.id }}
            to="/later/$id"
          />
          <span className={`${look.words} pr-9`}>
            <span
              className={cn(
                look.title,
                item.done && "text-faint decoration-faint line-through"
              )}
            >
              {item.note}
            </span>
            <span
              className={cn(
                look.detail,
                "tabular-nums",
                item.done && "text-faint"
              )}
            >
              {/* A saved task: Task while it waits, Resumed once it is (its name is the line above: C-3). */}
              {laterLine(item)}
            </span>
          </span>
        </LaterRowMenu>
      ))}
    </ul>
  );
}
