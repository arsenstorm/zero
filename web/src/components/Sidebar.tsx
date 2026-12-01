import { Link, useRouterState } from "@tanstack/react-router";
import { Archive, Bookmark, ChevronDown, Inbox, Settings, SquarePen } from "lucide-react";
import { type FocusEvent, type PointerEvent, useRef, useState } from "react";
import { type BoardRow, type BoardState, nameOf, placeOf, stateTitle, type Summary, useZero, waiting, workersOf } from "../lib/zero";
import { Peek, type Seen } from "./Peek";
import { StateIcon } from "./StateIcon";

// How urgently each state wants the user (BoardRow.State.urgency): the list's order, newest first within one.
const urgency: Partial<Record<BoardState, number>> = { needsYou: 0, trouble: 1, blocked: 1, working: 2, inTerminal: 2, handed: 3, answered: 4, waiting: 5, done: 9 };
// By the team's state: a lead whose worker needs the user rises, though its own icon shows its own (board.rs `state`).
const rank = (row: BoardRow) => urgency[row.state] ?? 8;

const row = "flex h-11 items-center rounded-lg text-[15px] transition-colors duration-150 hover:bg-hover active:bg-selected data-[status=active]:bg-selected md:h-[31px] md:text-sm";
// A task's row: on a phone, two lines (its name, and where it is), every row the same height so none moves as a note
// comes or goes.
const taskRow = row.replace("h-11", "h-[60px]");

// What a lead's workers call for, beyond what the lead itself shows: "1 worker needs you" (the Mac's `calling`).
function calling(lead: BoardRow) {
  if (lead.state === lead.own || !(lead.state === "needsYou" || lead.state === "trouble")) return null;
  const count = (lead.team ?? []).filter((m) => m.state === lead.state).length;
  if (!count) return null;
  const what = lead.state === "needsYou" ? (count === 1 ? "needs you" : "need you") : "in trouble";
  return `${count} worker${count === 1 ? "" : "s"} ${what}`;
}

// A row's card: a lead's, or a worker's from its lead's team.
function seenOf(id: string, rows: BoardRow[], tasks: Summary[]): Seen | null {
  for (const lead of rows) {
    if (lead.session === id)
      return { title: lead.task, state: lead.own ?? lead.state, calling: calling(lead), now: lead.trouble ?? lead.now, needs: lead.needs, asks: lead.asks };
    const member = lead.team?.find((m) => m.session === id);
    if (member) {
      const task = tasks.find((t) => t.id === id);
      return { title: task ? nameOf(task) : "A worker", state: member.state, now: member.now, needs: member.needs, asks: member.asks ?? [] };
    }
  }
  return null;
}

// What a row says under its name on a phone: what it handed the user, else where it is, else its state.
const said = (seen: Seen | null) => seen?.needs || seen?.now || (seen ? stateTitle(seen.state) : "");

// Leads whose workers the user opened, kept in this browser; the rest stay folded, new ones included.
const OPENED = "zero.opened";
const readOpened = () => {
  try {
    return new Set<string>(JSON.parse(localStorage.getItem(OPENED) ?? "[]"));
  } catch {
    return new Set<string>();
  }
};

export function Sidebar() {
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const workspaces = useZero((s) => s.workspaces);
  const status = useZero((s) => s.status);
  const asks = useZero((s) => s.asks).filter(waiting).length;
  const sorted = [...rows].sort((a, b) => rank(a) - rank(b) || (b.at ?? 0) - (a.at ?? 0));
  const name = workspaces.length === 1 ? workspaces[0].name : "Zero";
  const [opened, setOpened] = useState(readOpened);
  const toggle = (lead: string) => {
    const next = new Set(opened);
    if (!next.delete(lead)) next.add(lead);
    localStorage.setItem(OPENED, JSON.stringify([...next]));
    setOpened(next);
  };
  // The task open: a worker's lead shows its workers while it is, without opening the lead for good.
  const open = useRouterState({ select: (s) => s.location.pathname.match(/^\/t\/([^/]+)/)?.[1] });
  const at = open ? placeOf(tasks, open) : null;

  // The card beside a row the pointer rests on: after 450 ms, at once while one shows; gone 200 ms after it leaves
  // (time to reach the next row warm), and as a row is pressed. A row reached by the keyboard shows it at once.
  const [peek, setPeek] = useState<{ id: string; top: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const hover = {
    enter: (e: PointerEvent<HTMLElement>, id: string) => {
      if (e.pointerType !== "mouse") return;
      clearTimeout(timer.current);
      const top = e.currentTarget.getBoundingClientRect().top;
      if (peek) setPeek({ id, top });
      else timer.current = setTimeout(() => setPeek({ id, top }), 450);
    },
    leave: () => {
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setPeek(null), 200);
    },
    press: () => {
      clearTimeout(timer.current);
      setPeek(null);
    },
    focus: (e: FocusEvent<HTMLElement>, id: string) => {
      if (!(e.target as HTMLElement).matches(":focus-visible")) return;
      clearTimeout(timer.current);
      setPeek({ id, top: e.currentTarget.getBoundingClientRect().top });
    },
  };
  const seen = (id: string) => seenOf(id, rows, tasks);
  const peeked = peek && seen(peek.id);

  return (
    <nav
      aria-label="Tasks"
      className="flex w-full shrink-0 flex-col overflow-hidden bg-sidebar pt-[env(safe-area-inset-top)] md:w-[250px] md:border-r md:border-stroke max-md:group-not-has-[[data-home]]/app:hidden"
    >
      <div className="flex h-14 items-center gap-2 px-5">
        <h1 className="truncate text-[15px] font-semibold">{name}</h1>
        {status === "offline" && <span className="ml-auto text-[13px] text-muted">Reconnecting…</span>}
      </div>
      <div className="px-2.5">
        <Link
          to="/new"
          className="flex h-11 items-center gap-3 rounded-lg px-2.5 text-[15px] transition-colors duration-150 hover:bg-hover active:bg-selected md:h-[31px] md:text-sm md:data-[status=active]:bg-selected md:group-has-[[data-home]]/app:bg-selected"
        >
          <SquarePen aria-hidden className="size-[17px]" />
          New task
        </Link>
        <Link to="/inbox" className={`${row} gap-3 px-2.5`}>
          <Inbox aria-hidden className="size-[17px]" />
          <span className="flex-1">Inbox</span>
          {asks > 0 && <span className="text-[13px] text-muted tabular-nums">{asks}</span>}
        </Link>
        <Link to="/later" className={`${row} gap-3 px-2.5`}>
          <Bookmark aria-hidden className="size-[17px]" />
          Later
        </Link>
      </div>
      <div className="flex items-center justify-between pt-5 pr-3.5 pb-1.5 pl-5">
        <h2 className="text-[13px] text-muted">Tasks</h2>
        <Link
          to="/archived"
          aria-label="Archived tasks"
          title="Archived tasks"
          className="relative flex size-6 items-center justify-center rounded-md text-muted transition-colors duration-150 before:absolute before:-inset-2.5 hover:bg-hover hover:text-ink data-[status=active]:text-ink"
        >
          <Archive aria-hidden className="size-[15px]" />
        </Link>
      </div>
      <ul className="min-h-0 flex-1 overflow-y-auto px-2.5 pb-3">
        {sorted.map((lead) => (
          <Lead
            key={lead.session}
            lead={lead}
            workers={workersOf(tasks, lead.session)}
            shown={opened.has(lead.session) || at?.lead === lead.session}
            holder={at?.lead === lead.session && at.holder !== open ? at.holder : null}
            toggle={() => toggle(lead.session)}
            hover={hover}
            seen={seen}
          />
        ))}
        {status === "ready" && !rows.length && (
          <li className="px-3 py-2 text-sm text-muted">No tasks yet. Each task is an agent at work on one thing you asked.</li>
        )}
      </ul>
      <div className="px-2.5 pt-1 pb-[max(8px,env(safe-area-inset-bottom))]">
        <Link to="/settings/accounts" className={`${row} gap-3 px-2.5`}>
          <Settings aria-hidden className="size-[17px]" />
          Settings
        </Link>
      </div>
      {peek && peeked && <Peek seen={peeked} top={peek.top} />}
    </nav>
  );
}

// A lead and, shown, its workers, a row each on a branch from under its title. `holder`: the worker row that holds a
// worker's worker open (it has no row of its own).
type Hover = {
  enter: (e: PointerEvent<HTMLElement>, id: string) => void;
  leave: () => void;
  press: () => void;
  focus: (e: FocusEvent<HTMLElement>, id: string) => void;
};

function Lead({ lead, workers, shown, holder, toggle, hover, seen }: {
  lead: BoardRow;
  workers: Summary[];
  shown: boolean;
  holder: string | null;
  toggle: () => void;
  hover: Hover;
  seen: (id: string) => Seen | null;
}) {
  const on = (id: string) => ({
    onPointerEnter: (e: PointerEvent<HTMLElement>) => hover.enter(e, id),
    onPointerLeave: hover.leave,
    onPointerDown: hover.press,
    onFocus: (e: FocusEvent<HTMLElement>) => hover.focus(e, id),
    onBlur: hover.leave,
  });
  return (
    <li>
      <div className="relative" {...on(lead.session)}>
        <Link to="/t/$id" params={{ id: lead.session }} className={`${taskRow} gap-3 px-2.5`}>
          <Name name={lead.task} said={said(seen(lead.session))} />
          {workers.length > 0 && <span aria-hidden className="w-5 shrink-0" />}
          <StateIcon state={lead.own ?? lead.state} />
        </Link>
        {workers.length > 0 && (
          // In its room before the state, outside the row's link so its click is its own.
          <button
            type="button"
            aria-expanded={shown}
            aria-label={shown ? `Hide ${lead.task}'s workers` : `Show ${lead.task}'s workers`}
            title={shown ? "Hide its workers" : "Show its workers"}
            onClick={toggle}
            className="absolute top-1/2 right-[42px] flex size-5 -translate-y-1/2 items-center justify-center rounded-[5px] text-muted transition-colors duration-150 before:absolute before:-inset-3 hover:bg-hover md:before:-inset-2"
          >
            <ChevronDown aria-hidden className={`size-3 transition-transform duration-150 ${shown ? "" : "-rotate-90"}`} strokeWidth={2.25} />
          </button>
        )}
      </div>
      {shown && workers.length > 0 && (
        <ul aria-label={`${lead.task}'s workers`}>
          {workers.map((worker, n) => (
            <li key={worker.id}>
              <Link
                to="/t/$id"
                params={{ id: worker.id }}
                aria-current={holder === worker.id ? "true" : undefined}
                className={`${taskRow} gap-1.5 pr-2.5 aria-[current=true]:bg-selected`}
                {...on(worker.id)}
              >
                <Branch last={n === workers.length - 1} />
                <Name name={nameOf(worker)} said={said(seen(worker.id))} />
                <StateIcon state={lead.team?.find((m) => m.session === worker.id)?.state ?? "idle"} />
              </Link>
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}

// A row's name; under it, what it says: shown on a phone, read out elsewhere (the card beside it is for the eye).
function Name({ name, said }: { name: string; said: string }) {
  return (
    <span className="flex min-w-0 flex-1 flex-col">
      <span className="truncate">{name}</span>
      <span className="truncate text-[13px] text-muted md:sr-only">{said}</span>
    </span>
  );
}

// The line from under the lead's title down to this worker and across to its title; it runs on past one not last.
function Branch({ last }: { last: boolean }) {
  return (
    <span aria-hidden className="relative h-full w-7 shrink-0">
      <span className={`absolute left-3.5 top-0 w-px bg-muted/35 ${last ? "h-1/2" : "h-full"}`} />
      <span className="absolute top-1/2 left-3.5 h-px w-2.5 bg-muted/35" />
    </span>
  );
}
