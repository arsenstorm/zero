import { useEffect, useState } from "react";
import { foundIn, workerCount } from "../lib/board";
import { stamp } from "../lib/timeline";
import { type Archived, useZero, zero } from "../lib/zero";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { Icon } from "./ui/icon";
import { primary } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// The tasks archived, newest first, as the Mac's Archived tasks: each with when it went, its workers and workspace, and
// Unarchive, which brings it back with the workers that went with it. A worker archived on its own is folded under its
// lead when that's archived too, or with the others whose lead is still here. Its search and its list: the page's
// (routes/archived.tsx, a phone's and a link's) and the dialog's (the Tasks menu's, as the Mac's ArchiveSheet).
// `fills`: in the dialog, the list scrolls under the search, which stays.
export function ArchivedTasks({ fills }: { fills?: boolean }) {
  const status = useZero((s) => s.status);
  const archived = useZero((s) => s.archived ?? null);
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
  const ops: Ops = {
    unarchive: (id) => {
      setRefused(({ [id]: _was, ...rest }) => rest);
      zero
        .unarchive(id)
        .catch((e: Error) =>
          setRefused((all) => ({ ...all, [id]: e.message }))
        );
    },
    refused: (id) => refused[id],
  };

  return (
    <>
      <input
        data-1p-ignore
        type="search"
        aria-label="Search archived tasks"
        placeholder="Search"
        value={search}
        onChange={(e) => setSearch(e.target.value)}
        spellCheck={false}
        autoComplete="off"
        className="h-11 rounded-xl border border-stroke bg-composer px-3.5 text-base outline-none placeholder:text-faint focus-visible:border-muted md:h-9 md:text-sm pointer-coarse:text-base"
      />
      <div
        className={
          fills ? "-mx-1 min-h-0 flex-1 overflow-y-auto px-1" : undefined
        }
      >
        {error ? (
          <p role="alert" className="text-sm text-red">
            Zero couldn't list them: {error}
          </p>
        ) : (
          <Skeleton
            data={archived}
            sample={sample}
            label="Loading archived tasks"
          >
            {(list) => (
              <List archived={list} search={search.trim()} ops={ops} />
            )}
          </Skeleton>
        )}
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
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent
        finalFocus={finalFocus}
        className="h-[min(460px,calc(100dvh-2rem))] w-[min(520px,calc(100vw-2rem))]"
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
type Ops = {
  unarchive: (id: string) => void;
  refused: (id: string) => string | undefined;
};

function List({
  archived,
  search,
  ops,
}: {
  archived: Archived[];
  search: string;
  ops: Ops;
}) {
  const shown = foundIn(archived, search);
  const leads = new Set(shown.filter((a) => !a.parent).map((a) => a.id));
  const orphans = shown.filter((a) => a.parent && !leads.has(a.parent));
  if (!shown.length) {
    return (
      <p className="pt-6 text-center text-sm text-faint">
        {archived.length ? "No archived task matches" : "Nothing archived"}
      </p>
    );
  }
  return (
    <ul
      aria-label="Archived tasks"
      className="divide-y divide-stroke overflow-hidden rounded-2xl border border-stroke"
    >
      {search
        ? shown.map((a) => <Row key={a.id} task={a} ops={ops} />)
        : shown
            .filter((a) => !a.parent)
            .map((a) => {
              const under = shown.filter((w) => w.parent === a.id);
              return (
                <li key={a.id}>
                  <Row task={a} ops={ops} bare />
                  {under.length > 0 && (
                    <div className="border-t border-stroke">
                      <Folded
                        title={`${under.length} closed ${under.length === 1 ? "worker" : "workers"}`}
                        workers={under}
                        ops={ops}
                      />
                    </div>
                  )}
                </li>
              );
            })}
      {!search && orphans.length > 0 && (
        <li>
          <Folded
            title={
              orphans.length === 1
                ? "1 worker of an open task"
                : `${orphans.length} workers of open tasks`
            }
            workers={orphans}
            ops={ops}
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
  return (
    <div>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="flex h-11 w-full items-center gap-1.5 px-4 text-[13px] text-muted transition-colors duration-150 hover:bg-hover active:bg-hover md:h-8"
      >
        <Icon
          name="chevron-right"
          className={`size-3.5 transition-transform duration-150 ${open ? "rotate-90" : ""}`}
        />
        {title}
      </button>
      {open && (
        <ul className="divide-y divide-stroke border-t border-stroke pl-5">
          {workers.map((w) => (
            <Row key={w.id} task={w} ops={ops} />
          ))}
        </ul>
      )}
    </div>
  );
}

// One archived task: its name, when it went (or what it last heard while archived), and Unarchive.
function Row({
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
  const Tag = bare ? "div" : "li";
  return (
    <Tag className="flex min-h-14 items-center gap-3 px-4 py-2">
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-[15px] font-medium md:text-sm">
          {task.task}
        </span>
        {error ? (
          <span role="alert" className="text-[13px] text-red">
            {error}
          </span>
        ) : (
          <span
            className="truncate text-[13px] text-muted tabular-nums"
            title={task.quiet ? details : undefined}
          >
            {task.quiet && task.quietAt
              ? `${task.quiet} · ${stamp(task.quietAt)}`
              : details}
          </span>
        )}
      </div>
      <button
        type="button"
        onClick={() => ops.unarchive(task.id)}
        aria-label={`Unarchive ${task.task}`}
        className="relative flex h-9 shrink-0 items-center justify-center rounded-lg border border-stroke px-3 text-[13px] font-medium transition-colors duration-150 before:absolute before:-inset-1.5 hover:bg-hover md:h-7 md:before:-inset-2"
      >
        Unarchive
      </button>
    </Tag>
  );
}
