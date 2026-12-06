import {
  type ChangeEvent,
  memo,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from "react";
import { foundIn, workerCount } from "../lib/board";
import { useCount } from "../lib/shape";
import { stamp } from "../lib/words";
import { type Archived, useZero, zero } from "../lib/zero";
import { EmptyState, emptyAction } from "./empty-state";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { Icon } from "./ui/icon";
import { primary } from "./ui/look";
import { grows, Skeleton } from "./ui/skeleton";

// The tasks archived, newest first, as the Mac's Archived tasks: each with when it went, its workers and workspace, and
// Unarchive, which brings it back with the workers that went with it. A worker archived on its own is folded under its
// lead when that's archived too, or with the others whose lead is still here. Its search and its list: the page's
// (routes/archived.tsx, a phone's and a link's) and the dialog's (the Tasks menu's, as the Mac's ArchiveSheet).
// `fills`: in the dialog, the list scrolls under the search, which stays.
export function ArchivedTasks({ fills }: { fills?: boolean }) {
  const status = useZero((s) => s.status);
  const archived = useZero((s) => s.archived ?? null);
  // None the last time: until the list is read, the empty state's ghost alone, not bones of rows that may never come.
  const kept = useCount("archived", archived?.length);
  const [error, setError] = useState<string | null>(null);
  // A refused unarchive, said on its row (back in the list): kept here, as the row itself went and came back.
  const [refused, setRefused] = useState<Record<string, string>>({});
  const [search, setSearch] = useState("");
  useEffect(() => {
    // Read again each time the link is back: an error from before goes once the list lands.
    if (status === "ready") {
      zero.loadArchived().then(
        () => setError(null),
        (e: Error) => setError(e.message)
      );
    }
  }, [status]);
  const ops: Ops = useMemo(
    () => ({
      unarchive: (id) => {
        setRefused(({ [id]: _was, ...rest }) => rest);
        zero
          .unarchive(id)
          .catch((e: Error) =>
            setRefused((all) => ({ ...all, [id]: e.message }))
          );
      },
      refused: (id) => refused[id],
    }),
    [refused]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setSearch(e.target.value),
    []
  );
  const clear = useCallback(() => setSearch(""), []);

  return (
    <>
      <input
        aria-label="Search archived tasks"
        autoComplete="off"
        className="border-stroke bg-composer placeholder:text-faint focus-visible:border-muted h-11 rounded-xl border px-3.5 text-base outline-none md:h-9 md:text-sm pointer-coarse:text-base"
        data-1p-ignore
        onChange={type}
        placeholder="Search"
        spellCheck={false}
        type="search"
        value={search}
      />
      <div
        className={`flex flex-1 flex-col ${fills ? "-mx-1 min-h-0 overflow-y-auto px-1" : ""}`}
      >
        {error ? (
          <EmptyState
            detail={error}
            ghost="lines"
            role="alert"
            title="Zero couldn't list the archived tasks"
          />
        ) : null}
        {!(error || archived || kept) && (
          <EmptyState
            detail="Tasks you archive wait here, with their workers, until you unarchive them."
            ghost="lines"
            title="No archived tasks"
            waiting
          />
        )}
        {!error && (archived || kept) ? (
          <Skeleton
            className={grows}
            data={archived}
            label="Loading archived tasks"
            sample={sample}
          >
            {(list) => (
              <List
                archived={list}
                clear={clear}
                ops={ops}
                search={search.trim()}
              />
            )}
          </Skeleton>
        ) : null}
      </div>
    </>
  );
}

// Over the page, from the Tasks menu on a wider screen: 520 by 460, as the Mac's, the list scrolling in it.
export default function ArchivedDialog({
  finalFocus,
  onClose,
}: {
  finalFocus?: React.RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const openChange = useCallback((o: boolean) => !o && onClose(), [onClose]);
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent
        className="h-[min(460px,calc(100dvh-2rem))] w-[min(520px,calc(100vw-2rem))]"
        finalFocus={finalFocus}
      >
        <DialogTitle>Archived tasks</DialogTitle>
        <ArchivedTasks fills />
        <div className="flex justify-end">
          <DialogClose className={primary}>Done</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// Closed workers, folded away until asked for.
// Until the list comes, Skullet draws three rows' bars in its shape.
const sample: Archived[] = [1, 2, 3].map((n) => ({
  id: `${n}`,
  task: "An archived task's name",
  at: 0,
  workers: 0,
}));

// Unarchive goes at once (zero.guess); refused, the row comes back saying why.
interface Ops {
  refused: (id: string) => string | undefined;
  unarchive: (id: string) => void;
}

function List({
  archived,
  search,
  ops,
  clear,
}: {
  archived: Archived[];
  search: string;
  ops: Ops;
  clear: () => void;
}) {
  const shown = foundIn(archived, search);
  const leads = new Set(shown.filter((a) => !a.parent).map((a) => a.id));
  const orphans = shown.filter((a) => a.parent && !leads.has(a.parent));
  if (!shown.length) {
    return archived.length ? (
      <EmptyState
        detail="No archived task's name has these words."
        ghost="lines"
        title="No archived task matches"
      >
        <button className={emptyAction} onClick={clear} type="button">
          Clear search
        </button>
      </EmptyState>
    ) : (
      <EmptyState
        detail="Tasks you archive wait here, with their workers, until you unarchive them."
        ghost="lines"
        title="No archived tasks"
      />
    );
  }
  return (
    <ul
      aria-label="Archived tasks"
      className="divide-stroke border-stroke divide-y overflow-hidden rounded-2xl border"
    >
      {search
        ? shown.map((a) => <Row key={a.id} ops={ops} task={a} />)
        : shown
            .filter((a) => !a.parent)
            .map((a) => {
              const under = shown.filter((w) => w.parent === a.id);
              return (
                <li key={a.id}>
                  <Row bare ops={ops} task={a} />
                  {under.length > 0 && (
                    <div className="border-stroke border-t">
                      <Folded
                        ops={ops}
                        title={`${under.length} closed ${under.length === 1 ? "worker" : "workers"}`}
                        workers={under}
                      />
                    </div>
                  )}
                </li>
              );
            })}
      {!search && orphans.length > 0 && (
        <li>
          <Folded
            ops={ops}
            title={
              orphans.length === 1
                ? "1 worker of an open task"
                : `${orphans.length} workers of open tasks`
            }
            workers={orphans}
          />
        </li>
      )}
    </ul>
  );
}

function Folded({
  title,
  workers,
  ops,
}: {
  title: string;
  workers: Archived[];
  ops: Ops;
}) {
  const [open, setOpen] = useState(false);
  const toggle = useCallback(() => setOpen((was) => !was), []);
  return (
    <div>
      <button
        aria-expanded={open}
        className="text-muted hover:bg-hover active:bg-hover flex h-11 w-full items-center gap-1.5 px-4 text-[13px] transition-colors duration-150 md:h-8"
        onClick={toggle}
        type="button"
      >
        <Icon
          className={`size-3.5 transition-transform duration-150 ${open ? "rotate-90" : ""}`}
          name="chevron-right"
        />
        {title}
      </button>
      {open ? (
        <ul className="divide-stroke border-stroke divide-y border-t pl-5">
          {workers.map((w) => (
            <Row key={w.id} ops={ops} task={w} />
          ))}
        </ul>
      ) : null}
    </div>
  );
}

// One archived task: its name, when it went (or what it last heard while archived), and Unarchive.
const Row = memo(function ArchivedRow({
  task,
  ops,
  bare,
}: {
  task: Archived;
  ops: Ops;
  bare?: boolean;
}) {
  const workspaces = useZero((s) => s.workspaces);
  const error = ops.refused(task.id);
  const details = [
    stamp(task.at),
    task.workers ? workerCount(task.workers) : null,
    workspaces.find((w) => w.id === task.workspace)?.name,
  ]
    .filter(Boolean)
    .join(" · ");
  const unarchive = useCallback(() => ops.unarchive(task.id), [ops, task.id]);
  const Tag = bare ? "div" : "li";
  return (
    <Tag className="flex min-h-14 items-center gap-3 px-4 py-2">
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-[15px] font-medium md:text-sm">
          {task.task}
        </span>
        {error ? (
          <span className="text-red text-[13px]" role="alert">
            {error}
          </span>
        ) : (
          <span
            className="text-muted truncate text-[13px] tabular-nums"
            title={task.quiet ? details : undefined}
          >
            {task.quiet && task.quietAt
              ? `${task.quiet} · ${stamp(task.quietAt)}`
              : details || null}
          </span>
        )}
      </div>
      <button
        aria-label={`Unarchive ${task.task}`}
        className="border-stroke hover:bg-hover relative flex h-9 shrink-0 items-center justify-center rounded-lg border px-3 text-[13px] font-medium transition-colors duration-150 before:absolute before:-inset-1.5 md:h-7 md:before:-inset-2"
        onClick={unarchive}
        type="button"
      >
        Unarchive
      </button>
    </Tag>
  );
});
