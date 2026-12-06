import { createFileRoute, Link } from "@tanstack/react-router";
import { EmptyState } from "../components/empty-state";
import { PhoneBar } from "../components/phone-bar";
import { StatePill } from "../components/state-icon";
import { TaskMenu, TaskRowMenu } from "../components/task-menu";
import { primary } from "../components/ui/look";
import { Skeleton } from "../components/ui/skeleton";
import {
  needsOf,
  placeLine,
  sections,
  shownState,
  workersLine,
} from "../lib/board";
import { firstLine, plain } from "../lib/plain";
import { type BoardRow, useZero } from "../lib/zero";

export const Route = createFileRoute("/board")({ component: Board });

const sample: BoardRow[] = [1, 2, 3, 4].map((n) => ({
  session: `s${n}`,
  task: n % 2 ? "A task's title" : "A longer task's title",
  state: "idle",
  asks: [],
  now: "Where the agent is now, in a line",
}));

// Every task of the workspace at once, as the Mac's BoardView: Running, then Not running, each a table on a card (its
// columns headed once, on the first card); a row opens its task, its ⋯ is the task's menu.
function Board() {
  const status = useZero((s) => s.status);
  const rows = useZero((s) => s.rows);
  const workspace = useZero((s) => s.workspace);
  const { running, offline, places } = sections(rows, workspace);
  const ready = status === "ready" || rows.length > 0;
  const empty = ready && !running.length && !offline.length;
  return (
    <div className="relative flex h-full flex-col">
      <PhoneBar title="All tasks" />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex min-h-full max-w-[1040px] flex-col gap-8 px-3 pt-4 pb-10 md:px-9 md:pt-10">
          <h1 className="text-[28px] leading-tight font-semibold max-md:hidden">
            All tasks
          </h1>
          {!empty && (
            <Skeleton
              data={ready ? running : null}
              label="Loading the tasks"
              sample={sample}
            >
              {(shown) => (
                <Table head places={places} rows={shown} title="Running" />
              )}
            </Skeleton>
          )}
          {/* No tasks at all: in the rest of the page, under the table's ghost. */}
          {empty ? (
            <EmptyState
              detail="Each task is an agent at work on one thing you asked."
              ghost="rows"
              title="No tasks yet"
            >
              <Link className={primary} to="/new">
                New task
              </Link>
            </EmptyState>
          ) : null}
          {offline.length > 0 && (
            <Table
              head={!running.length}
              places={places}
              rows={offline}
              title="Not running"
            />
          )}
        </div>
      </div>
    </div>
  );
}

// The columns: the task (never under 180), its state's fixed column, what it does now (not on a phone), the ⋯.
const columns =
  "grid grid-cols-[minmax(0,1fr)_112px_44px] items-center gap-x-4 md:grid-cols-[minmax(180px,1fr)_150px_minmax(0,1fr)_28px]";

function Table({
  title,
  rows,
  places,
  head,
}: {
  title: string;
  rows: BoardRow[];
  places: boolean;
  head: boolean;
}) {
  return (
    <section aria-label={title} className="flex flex-col gap-2">
      <h2 className="pl-1 text-[15px] font-semibold">{title}</h2>
      <div className="border-stroke overflow-hidden rounded-2xl border">
        {head && rows.length > 0 && (
          <div
            className={`${columns} border-stroke text-muted border-b px-4 py-[7px] text-[12px] font-medium`}
          >
            <span>Task</span>
            <span>State</span>
            <span className="max-md:hidden">Latest</span>
            <span />
          </div>
        )}
        {rows.length ? (
          <ul aria-label={title} className="divide-stroke divide-y">
            {rows.map((row) => (
              <Row key={row.session} places={places} row={row} />
            ))}
          </ul>
        ) : (
          <p className="text-muted flex h-10 items-center px-4 text-[13px]">
            Nothing is running
          </p>
        )}
      </div>
    </section>
  );
}

// One task: its title's first line (its folder and workers under it when the tasks run in several places, so the rows
// keep one height), its state (what it waits on in the pill's tip), what it does now, and its ⋯ over the row's end.
function Row({ row, places }: { row: BoardRow; places: boolean }) {
  const state = shownState(row);
  const needs = needsOf(row);
  return (
    <TaskRowMenu id={row.session} name={row.task} workers={row.workers ?? 0}>
      <li className="group/row relative">
        <Link
          className={`${columns} hover:bg-hover active:bg-hover min-h-[60px] px-4 py-2.5 text-[13px] md:min-h-10`}
          params={{ id: row.session }}
          to="/t/$id"
        >
          <span className="flex min-w-0 flex-col gap-px">
            <span className="flex min-w-0 items-baseline gap-1.5">
              <span
                className="truncate text-[15px] font-medium md:text-[13px]"
                title={row.task.includes("\n") ? row.task : undefined}
              >
                {plain(firstLine(row.task))}
              </span>
              {!places && row.workers ? (
                <span className="text-muted shrink-0 max-md:hidden">
                  {workersLine(row)}
                </span>
              ) : null}
            </span>
            {places ? (
              <span className="text-muted truncate text-[12px]">
                {placeLine(row) || " "}
              </span>
            ) : null}
          </span>
          <span className="flex" title={needs ?? undefined}>
            <StatePill state={state} />
          </span>
          <span className="text-muted truncate max-md:hidden">
            {plain(row.now ?? "")}
          </span>
          <span />
        </Link>
        <span className="absolute top-1/2 right-2 -translate-y-1/2 md:right-3">
          <TaskMenu
            id={row.session}
            name={row.task}
            workers={row.workers ?? 0}
          />
        </span>
      </li>
    </TaskRowMenu>
  );
}
