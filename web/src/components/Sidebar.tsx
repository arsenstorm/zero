import { Link, useRouterState } from "@tanstack/react-router";
import { useShape } from "../lib/shape";
import { Icon } from "./ui/icon";
import { type FocusEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { machines, mirrored, useMacNames } from "../lib/network";
import { stamp } from "../lib/timeline";
import { bytes, type MemoryShortage, memoryLines, memoryTip } from "../lib/details";
import { type BoardRow, joinAgain, linkLost, nameOf, placeOf, stateTitle, type Summary, useInboxCount, useZero, workersOf, zero } from "../lib/zero";
import { fades } from "./fades";
import { Peek, type Seen } from "./Peek";
import { plain } from "../lib/plain";
import { StateIcon } from "./StateIcon";
import { TaskRowMenu } from "./TaskMenu";
import { TasksMenu } from "./TasksMenu";
import { byOrder, setSort, toggleFolded, toggleOpened, useView } from "../lib/order";
import { WorkspaceGlyph, WorkspaceMark } from "./WorkspaceMark";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "./ui/dropdown-menu";
import { fills, Skeleton, useRead } from "./ui/skeleton";
import {
  Sidebar as Column,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuAction,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
} from "./ui/sidebar";

// Until the board comes, Skullet draws four rows' bars in its shape, in the workspace shown (others' rows are hidden).
const sampleIn = (workspace: string, count: number): BoardRow[] =>
  Array.from({ length: count }, (_, i) => i + 1).map((n) => ({ session: `sample-${n}`, task: n % 2 ? "A task's name" : "A longer task's name", workspace, state: "idle", asks: [] }));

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


export function Sidebar() {
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const workspaces = useZero((s) => s.workspaces);
  const current = useZero((s) => s.workspace);
  const status = useZero((s) => s.status);
  const lost = useZero(linkLost);
  const join = useZero(joinAgain);
  const read = useRead();
  const asks = useInboxCount();
  const devices = useMacNames();
  const spaces = useZero((s) => s.macSpaces);
  // By state (the most urgent first, the newest within one), or by name: the Tasks menu's pick; what's folded or opened.
  // Shared with a task's top bar, which steps through the same list (lib/order.ts).
  const { sort, opened, folded } = useView();
  const byUrgency = byOrder(sort);
  // This Mac's tasks; then each other Mac's, under its own workspaces (lib/network.ts).
  const sorted = rows.filter((row) => !row.device).sort(byUrgency);
  const others = machines(rows, tasks, devices, spaces);
  // With the rail (a wider screen), the workspace shown and only its tasks; a phone has no rail, and lists them all.
  const shownSpace = workspaces.find((w) => w.id === current);
  const name = shownSpace?.name ?? "Zero";
  const elsewhere = (row: BoardRow) => (row.workspace ?? "zero") !== current;
  const here = sorted.filter((row) => !elsewhere(row)).length;
  const nameBone = useShape("workspace", read || workspaces.length ? name : null, "A workspace");
  const bones = Number(useShape(`tasks:${current}`, read || rows.length ? here : null, "4"));
  const toggle = toggleOpened;
  // A machine's label folds its tasks: its name, its state beside it. With the sidebar's icons, the short line alone.
  const machineLabel = (key: string, name: string, state?: string | null) => (
    <SidebarGroupLabel
      render={<button type="button" aria-expanded={!folded.has(key)} onClick={() => toggleFolded(key)} />}
      className="mt-3 h-11 w-full gap-1.5 rounded-md font-medium text-ink md:h-8 transition-colors duration-150 hover:bg-hover icons:pointer-events-none"
    >
      <span className="min-w-0 truncate">{name}</span>
      {state && <span className="shrink-0 font-normal text-muted">{state}</span>}
      <Icon name="chevron-down" className={`ml-auto size-3 shrink-0 text-muted transition-transform duration-150 icons:hidden ${folded.has(key) ? "-rotate-90" : ""}`} />
    </SidebarGroupLabel>
  );
  const awayLine = (mac: (typeof others)[number]) =>
    mac.away ? (mac.since ? `Offline since ${stamp(mac.since * 1000)}` : "Offline") : mac.limitedUntil ? `Paused until ${stamp(mac.limitedUntil * 1000)}` : null;
  // The task open: a worker's lead shows its workers while it is, without opening the lead for good.
  const open = useRouterState({ select: (s) => s.location.pathname.match(/^\/t\/([^/]+)/)?.[1] });
  const at = open ? placeOf(tasks, open) : null;
  // A task opened from elsewhere (the inbox, a link, a worker's page): its workspace is the one shown.
  const lead = at?.lead ?? open;
  // Another Mac's workspace isn't one here: its task leaves the workspace shown as it is.
  const placed = (lead && !mirrored(lead) && rows.find((r) => r.session === lead)?.workspace) || null;
  useEffect(() => {
    if (placed && placed !== zero.state.workspace) zero.showWorkspace(placed);
  }, [lead, placed]);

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
  const leadRow = (row: BoardRow, elsewhere: boolean, hide = false, away = false) => (
    <Lead
      key={row.session}
      elsewhere={elsewhere}
      hide={hide}
      away={away}
      lead={row}
      workers={workersOf(tasks, row.session)}
      shown={opened.has(row.session) || at?.lead === row.session}
      holder={at?.lead === row.session && at.holder !== open ? at.holder : null}
      holding={at?.lead === row.session && open !== row.session}
      toggle={() => toggle(row.session)}
      hover={hover}
      seen={seen}
    />
  );

  return (
    <Column
      collapsible="icon"
      render={<nav aria-label="Tasks" />}
      className="w-full shrink-0 overflow-hidden bg-sidebar pt-[env(safe-area-inset-top)] md:border-r md:border-stroke max-md:group-not-has-[[data-home]]/app:hidden"
    >
      <SidebarHeader>
        {/* Its name once zerod has listed the workspaces, not "Zero" first. */}
        <Skeleton data={read || workspaces.length ? name : null} sample={nameBone} label="Loading the workspace" className="min-w-0 max-md:hidden">
          {(shown) => <h1 className="truncate text-[15px] font-semibold">{shown}</h1>}
        </Skeleton>
        {/* A phone has no rail: the workspace shown is picked here, the list's head. */}
        <DropdownMenu>
          <DropdownMenuTrigger aria-label={`Workspace: ${name}`} className="-ml-1.5 flex h-11 min-w-0 items-center gap-2 rounded-lg px-1.5 text-[15px] font-semibold transition-colors duration-150 hover:bg-hover data-popup-open:bg-hover md:hidden">
            {shownSpace && <WorkspaceMark workspace={shownSpace} selected />}
            <span className="truncate">{name}</span>
            <Icon name="chevron-expand-y" className="size-3.5 shrink-0 text-muted" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="max-h-[60dvh] w-[calc(100vw-1.5rem)] max-w-80 overflow-y-auto">
            {workspaces.map((w) => (
              <DropdownMenuItem key={w.id} onClick={() => zero.showWorkspace(w.id)}>
                <WorkspaceGlyph glyph={w.glyph} fill="glyph" className="size-4 shrink-0 text-menu-icon" />
                <span className="truncate">{w.name}</span>
                {w.id === current && <Icon name="check" className="ml-auto" />}
              </DropdownMenuItem>
            ))}
            <DropdownMenuSeparator />
            <DropdownMenuItem render={<Link to="/workspaces/new" />}>
              <Icon name="plus" />
              New workspace
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        {lost ? (
          <span className="ml-auto flex items-center gap-1 text-[13px] text-muted">
            Can't reach your machine ·
            <button type="button" onClick={() => zero.retryNow()} className="font-medium text-ink">
              Retry
            </button>
            {join && (
              <>
                ·
                <Link to="/account" className="font-medium text-ink">
                  Join again
                </Link>
              </>
            )}
          </span>
        ) : (
          status === "offline" && <span className="ml-auto text-[13px] text-muted">Reconnecting…</span>
        )}
      </SidebarHeader>
      <SidebarGroup>
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton tooltip="New task" render={<Link to="/new" />} className="data-[status=active]:bg-transparent md:data-[status=active]:bg-selected md:group-has-[[data-home]]/app:bg-selected">
              <Icon name="compose" className="size-[17px]" />
              New task
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton tooltip="All tasks" render={<Link to="/board" />} className="data-[status=active]:bg-selected">
              <Icon name="list-checkbox" className="size-[17px]" />
              All tasks
            </SidebarMenuButton>
          </SidebarMenuItem>
          {/* On a phone, which has no rail: the Inbox among the places. */}
          <SidebarMenuItem className="md:hidden">
            <SidebarMenuButton render={<Link to="/inbox" />}>
              <Icon name="inbox" className="size-[17px]" />
              Inbox
            </SidebarMenuButton>
            {asks > 0 && <SidebarMenuBadge>{asks}</SidebarMenuBadge>}
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton tooltip="Later" render={<Link to="/later" />} className="data-[status=active]:bg-selected">
              <Icon name="bookmark" className="size-[17px]" />
              Later
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton tooltip="Scratchpads" render={<Link to="/pads" />} className="data-[status=active]:bg-selected">
              <Icon name="note-3" className="size-[17px]" />
              Scratchpads
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton tooltip="Loops" render={<Link to="/loops" />} className="data-[status=active]:bg-selected">
              <Icon name="repeat" className="size-[17px]" />
              Loops
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarGroup>
      <MemoryNotice />
      <SidebarGroup className="mt-3 mb-0.5">
        <SidebarGroupLabel>Tasks</SidebarGroupLabel>
        {/* The tasks it lists: the workspace shown, picked in the rail or, on a phone, at the list's head. */}
        <TasksMenu
          rows={sorted.filter((row) => !elsewhere(row))}
          sort={sort}
          setSort={setSort}
          className="absolute top-1.5 right-5 flex size-5 items-center justify-center rounded-[5px] text-muted transition-colors duration-150 before:absolute before:-inset-2.5 hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink icons:hidden"
        />
      </SidebarGroup>
      <Skeleton data={read || rows.length ? sorted : null} sample={sampleIn(current, bones)} label="Loading the tasks" className={fills}>
        {(list) => (
        <SidebarMenu ref={fades} aria-label="Tasks" className="fades min-h-0 flex-1 overflow-y-auto px-2.5 pb-3">
          {/* With the sidebar's icons, under Tasks' own line: one line for each other Mac. */}
          {others.length > 0 && <li className="icons:hidden">{machineLabel("here", "This machine")}</li>}
          {list.map((lead) => leadRow(lead, elsewhere(lead), others.length > 0 && folded.has("here")))}
          {read && !rows.length && !others.length && (
            <li className="px-3 py-2 text-sm text-muted icons:hidden">No tasks yet. Each task is an agent at work on one thing you asked.</li>
          )}
          {read && sorted.length > 0 && !here && !folded.has("here") && <li className="px-2.5 py-2 text-sm text-muted icons:hidden">No tasks in {name} yet.</li>}
          {/* Another Mac: its name (away, since when; over its day's budget, until when), its workspaces, its tasks. */}
          {others.map((mac) => (
            <li key={mac.key}>
              {machineLabel(mac.key, mac.name, awayLine(mac))}
              <SidebarMenu aria-label={mac.name} className={folded.has(mac.key) ? "hidden icons:flex" : undefined}>
                {mac.places.map((place) =>
                  place.name ? (
                    <li key={place.workspace}>
                      <SidebarGroupLabel render={<h3 />} className="h-7 gap-1.5 pl-5 text-xs icons:hidden">
                        {place.space?.glyph && <WorkspaceGlyph glyph={place.space.glyph} fill="outline" className="size-3.5" />}
                        {place.name}
                      </SidebarGroupLabel>
                      <SidebarMenu aria-label={`${mac.name} › ${place.name}`}>{[...place.leads].sort(byUrgency).map((row) => leadRow(row, false, false, mac.away))}</SidebarMenu>
                    </li>
                  ) : (
                    [...place.leads].sort(byUrgency).map((row) => leadRow(row, false, false, mac.away))
                  ),
                )}
              </SidebarMenu>
            </li>
          ))}
        </SidebarMenu>
        )}
      </Skeleton>
      {/* Agents (the usage ring) and Settings live in the rail; a phone, without one, keeps them at the list's foot. */}
      <SidebarFooter className="px-2.5 pt-1 pb-[max(8px,env(safe-area-inset-bottom))] md:hidden">
        <SidebarMenuButton render={<Link to="/agents" />}>
          <Icon name="robot" className="size-[17px]" />
          Agents
        </SidebarMenuButton>
        <SidebarMenuButton render={<Link to="/settings" />}>
          <Icon name="gear" className="size-[17px]" />
          Settings
        </SidebarMenuButton>
      </SidebarFooter>
      {peek && peeked && <Peek seen={peeked} top={peek.top} />}
    </Column>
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

function Lead({ lead, elsewhere, hide, away, workers, shown, holder, holding, toggle, hover, seen }: {
  lead: BoardRow;
  elsewhere: boolean;
  // Its machine folded: hidden, but with the sidebar's icons (no labels to unfold), shown.
  hide: boolean;
  // Its Mac is away: muted, as last seen.
  away: boolean;
  workers: Summary[];
  shown: boolean;
  holder: string | null;
  // One of its workers is open: with the sidebar's icons (workers hidden), the lead shows it.
  holding: boolean;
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
    <SidebarMenuItem className={hide ? (elsewhere ? "hidden" : "hidden icons:block") : elsewhere ? "hidden" : undefined}>
      <TaskRowMenu id={lead.session} name={lead.task} workers={workers.length}>
        <div className="relative" {...on(lead.session)}>
          <SidebarMenuButton
            size="task"
            render={<Link to="/t/$id" params={{ id: lead.session }} />}
            className={`data-[status=active]:bg-selected ${holding ? "icons:bg-selected" : ""} ${away ? "text-muted" : ""}`}
          >
            <Name name={lead.task} said={said(seen(lead.session))} />
            {workers.length > 0 && <span aria-hidden className="w-5 shrink-0 icons:hidden" />}
            <StateIcon state={lead.own ?? lead.state} />
          </SidebarMenuButton>
          {workers.length > 0 && (
            // In its room before the state, outside the row's link so its click is its own.
            <SidebarMenuAction
              aria-expanded={shown}
              aria-label={shown ? `Hide ${lead.task}'s workers` : `Show ${lead.task}'s workers`}
              title={shown ? "Hide its workers" : "Show its workers"}
              onClick={toggle}
              className="right-[42px]"
            >
              <Icon name="chevron-down" className={`size-3 transition-transform duration-150 ${shown ? "" : "-rotate-90"}`} />
            </SidebarMenuAction>
          )}
        </div>
      </TaskRowMenu>
      {/* With the sidebar's icons, leads alone: a worker shows on its lead's page. */}
      {shown && workers.length > 0 && (
        <SidebarMenu aria-label={`${lead.task}'s workers`} className="icons:hidden">
          {workers.map((worker, n) => (
            <SidebarMenuItem key={worker.id}>
              <TaskRowMenu id={worker.id} name={nameOf(worker)}>
                <SidebarMenuButton
                  size="task"
                  render={<Link to="/t/$id" params={{ id: worker.id }} />}
                  aria-current={holder === worker.id ? "true" : undefined}
                  className="gap-1.5 pl-0 data-[status=active]:bg-selected aria-[current=true]:bg-selected"
                  {...on(worker.id)}
                >
                  <Branch last={n === workers.length - 1} />
                  <Name name={nameOf(worker)} said={said(seen(worker.id))} />
                  <StateIcon state={lead.team?.find((m) => m.session === worker.id)?.state ?? "idle"} />
                </SidebarMenuButton>
              </TaskRowMenu>
            </SidebarMenuItem>
          ))}
        </SidebarMenu>
      )}
    </SidebarMenuItem>
  );
}

// A row's name; under it, what it says: shown on a phone, read out elsewhere (the card beside it is for the eye).
function Name({ name, said }: { name: string; said: string }) {
  return (
    <span className="flex min-w-0 flex-1 flex-col icons:sr-only">
      <span className="truncate">{plain(name)}</span>
      <span className="truncate text-[13px] text-muted md:sr-only">{plain(said)}</span>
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

// Atop the Tasks list while the machine is short of memory (zerod's `memory`, as the Mac's MemoryNotice): what holds it,
// by app, with its total. Read every 30 s, 10 s while short. Zero stops nothing itself.
function MemoryNotice() {
  const ready = useZero((s) => s.status === "ready");
  const [short, setShort] = useState<MemoryShortage | null>(null);
  useEffect(() => {
    if (!ready) return;
    let timer: ReturnType<typeof setTimeout>;
    let gone = false;
    const read = () =>
      zero.call("memory").then(
        (answer) => {
          if (gone) return;
          setShort(answer as MemoryShortage | null);
          timer = setTimeout(read, answer ? 10_000 : 30_000);
        },
        // Refused (a zero-beta from before the op) or the link gone: asked again later, at the same cost.
        () => !gone && (timer = setTimeout(read, 30_000)),
      );
    read();
    return () => ((gone = true), clearTimeout(timer));
  }, [ready]);
  if (!short) return null;
  return (
    <section aria-label="Memory is short" title={memoryTip(short)} className="mx-2.5 mt-3 flex flex-col rounded-lg bg-well px-2.5 py-1.5 text-[12px] icons:hidden">
      <h2 className="flex h-[18px] items-center gap-1.5 font-medium">
        <Icon name="triangle-warning" className={`size-3 ${short.critical ? "text-red" : "text-orange"}`} />
        Memory is short
      </h2>
      {memoryLines(short).map((g) => (
        <p key={g.name} title={g.processes === 1 ? "1 process" : `${g.processes} processes`} className="flex h-[18px] items-center gap-1.5 pl-[18px] text-[11px] text-muted">
          <span className="min-w-0 flex-1 truncate">{g.name}</span>
          <span className="shrink-0 tabular-nums">{bytes(g.memory)}</span>
        </p>
      ))}
    </section>
  );
}
