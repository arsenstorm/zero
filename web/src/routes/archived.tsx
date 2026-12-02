import { createFileRoute } from "@tanstack/react-router";
import { Icon } from "../components/ui/icon";
import { useEffect, useState } from "react";
import { Skeleton } from "../components/ui/skeleton";
import { PhoneBar } from "../components/PhoneBar";
import { workerCount } from "../lib/board";
import { stamp } from "../lib/timeline";
import { type Archived, useZero, zero } from "../lib/zero";

export const Route = createFileRoute("/archived")({ component: ArchivedPage });

// The tasks archived, newest first, as the Mac's Archived tasks: each with when it went, its workers and workspace, and
// Unarchive, which brings it back with the workers that went with it. A worker archived on its own is folded under its
// lead when that's archived too, or with the others whose lead is still here.
function ArchivedPage() {
  const status = useZero((s) => s.status);
  const [archived, setArchived] = useState<Archived[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  useEffect(() => {
    if (status === "ready") zero.archived().then(setArchived, (e: Error) => setError(e.message));
  }, [status]);
  const gone = (id: string) => setArchived((all) => all?.filter((a) => a.id !== id) ?? null);

  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Archived tasks" />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-[832px] flex-col gap-4 px-3 pt-4 pb-10 md:px-9 md:pt-10">
          <h1 className="text-[28px] leading-tight font-semibold max-md:hidden">Archived tasks</h1>
          <input data-1p-ignore
            type="search"
            aria-label="Search archived tasks"
            placeholder="Search"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            spellCheck={false}
            autoComplete="off"
            className="h-11 rounded-xl border border-stroke bg-composer px-3.5 text-base outline-none placeholder:text-faint focus-visible:border-muted md:h-9 md:text-sm"
          />
          {error ? (
            <p role="alert" className="text-sm text-red">
              Zero couldn't list them: {error}
            </p>
          ) : (
            <Skeleton data={archived} sample={sample} label="Loading archived tasks">
              {(list) => <List archived={list} search={search} gone={gone} />}
            </Skeleton>
          )}
        </div>
      </div>
    </div>
  );
}

// Closed workers, folded away until asked for.
// Until the list comes, Skullet draws three rows' bars in its shape.
const sample: Archived[] = [1, 2, 3].map((n) => ({ id: `${n}`, task: "An archived task's name", at: 0, workers: 0 }));

function List({ archived, search, gone }: { archived: Archived[]; search: string; gone: (id: string) => void }) {
  const shown = archived.filter((a) => !search || a.task.toLowerCase().includes(search.toLowerCase()));
  const leads = new Set(shown.filter((a) => !a.parent).map((a) => a.id));
  const orphans = shown.filter((a) => a.parent && !leads.has(a.parent));
  if (!shown.length) return <p className="pt-6 text-center text-sm text-faint">{archived.length ? "No archived task matches" : "Nothing archived"}</p>;
  return (
    <ul aria-label="Archived tasks" className="divide-y divide-stroke overflow-hidden rounded-2xl border border-stroke">
      {search
        ? shown.map((a) => <Row key={a.id} task={a} gone={gone} />)
        : shown
            .filter((a) => !a.parent)
            .map((a) => {
              const under = shown.filter((w) => w.parent === a.id);
              return (
                <li key={a.id}>
                  <Row task={a} gone={gone} bare />
                  {under.length > 0 && (
                    <div className="border-t border-stroke">
                      <Folded title={`${under.length} closed ${under.length === 1 ? "worker" : "workers"}`} workers={under} gone={gone} />
                    </div>
                  )}
                </li>
              );
            })}
      {!search && orphans.length > 0 && (
        <li>
          <Folded title={orphans.length === 1 ? "1 worker of an open task" : `${orphans.length} workers of open tasks`} workers={orphans} gone={gone} />
        </li>
      )}
    </ul>
  );
}

function Folded({ title, workers, gone }: { title: string; workers: Archived[]; gone: (id: string) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex h-11 w-full items-center gap-1.5 px-4 text-[13px] text-muted transition-colors duration-150 hover:bg-hover md:h-8">
        <Icon name="chevron-right" className={`size-3.5 transition-transform duration-150 ${open ? "rotate-90" : ""}`} />
        {title}
      </button>
      {open && (
        <ul className="divide-y divide-stroke border-t border-stroke pl-5">
          {workers.map((w) => (
            <Row key={w.id} task={w} gone={gone} />
          ))}
        </ul>
      )}
    </div>
  );
}

// One archived task: its name, when it went (or what it last heard while archived), and Unarchive.
function Row({ task, gone, bare }: { task: Archived; gone: (id: string) => void; bare?: boolean }) {
  const workspaces = useZero((s) => s.workspaces);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const details = [
    stamp(task.at),
    task.workers ? workerCount(task.workers) : null,
    workspaces.find((w) => w.id === task.workspace)?.name,
  ].filter(Boolean).join(" · ");
  async function unarchive() {
    setBusy(true);
    setError(null);
    try {
      await zero.unarchive(task.id);
      gone(task.id);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  }
  const Tag = bare ? "div" : "li";
  return (
    <Tag className="flex min-h-14 items-center gap-3 px-4 py-2">
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-[15px] font-medium md:text-sm">{task.task}</span>
        {error ? (
          <span role="alert" className="text-[13px] text-red">
            {error}
          </span>
        ) : (
          <span className="truncate text-[13px] text-muted tabular-nums" title={task.quiet ? details : undefined}>
            {task.quiet && task.quietAt ? `${task.quiet} · ${stamp(task.quietAt)}` : details}
          </span>
        )}
      </div>
      <button
        type="button"
        disabled={busy}
        onClick={unarchive}
        aria-label={`Unarchive ${task.task}`}
        className="relative flex h-9 shrink-0 items-center justify-center rounded-lg border border-stroke px-3 text-[13px] font-medium transition-colors duration-150 before:absolute before:-inset-1.5 hover:bg-hover disabled:opacity-60 md:h-7 md:before:-inset-2"
      >
        {busy ? <Icon name="loader" label="Unarchiving" className="size-3.5 animate-spin" /> : "Unarchive"}
      </button>
    </Tag>
  );
}
