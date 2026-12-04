import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import { useShape } from "../lib/shape";
import { Icon } from "./ui/icon";
import {
  type FocusEvent,
  lazy,
  type PointerEvent,
  type ReactNode,
  type RefObject,
  Suspense,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { machines, useMacNames } from "../lib/network";
import { stamp } from "../lib/words";
import {
  bytes,
  type MemoryShortage,
  memoryLines,
  memoryTip,
} from "../lib/details";
import {
  type BoardRow,
  joinAgain,
  linkLost,
  nameOf,
  placeOf,
  stateTitle,
  type Summary,
  useInboxCount,
  useZero,
  workersOf,
  zero,
} from "../lib/zero";
import { fades } from "./fades";
import { needsYouIn } from "../lib/rail";
import { usePick } from "../lib/places";
import type { Seen } from "./Peek";
import { glide } from "../lib/marquee";
import { plain } from "../lib/plain";
import { shownState } from "../lib/board";
import { glidePlan, why, workerState } from "../lib/sidebar";
import { StateIcon } from "./StateIcon";
import { TaskRowMenu } from "./TaskMenu";
import { TasksMenu } from "./TasksMenu";
import {
  byOrder,
  leadsHere,
  setSort,
  toggleFolded,
  toggleOpened,
  useView,
} from "../lib/order";
import { WorkspaceGlyph, WorkspaceMark } from "./WorkspaceMark";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Skeleton, useRead } from "./ui/skeleton";
import {
  Sidebar as Column,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuAction,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
} from "./ui/sidebar";

// The card beside a row the pointer rests on: out of the first load, read once the page is idle, long before a
// pointer has rested 450 ms on a row.
const peekCard = () => import("./Peek");
const Peek = lazy(peekCard);
if (typeof window !== "undefined") {
  (window.requestIdleCallback ?? ((run: () => void) => setTimeout(run, 1)))(
    () => void peekCard()
  );
}

// Until the board comes, Skullet draws four rows' bars in its shape, in the workspace shown (others' rows are hidden).
const sampleIn = (workspace: string, count: number): BoardRow[] =>
  Array.from({ length: count }, (_, i) => i + 1).map((n) => ({
    session: `sample-${n}`,
    task: n % 2 ? "A task's name" : "A longer task's name",
    workspace,
    state: "idle",
    asks: [],
  }));

// What a lead's workers call for, beyond what the lead itself shows: "1 worker needs you" (the Mac's `calling`).
function calling(lead: BoardRow) {
  if (
    lead.state === lead.own ||
    !(lead.state === "needsYou" || lead.state === "trouble")
  ) {
    return null;
  }
  const count = (lead.team ?? []).filter((m) => m.state === lead.state).length;
  if (!count) {
    return null;
  }
  const what =
    lead.state === "needsYou"
      ? count === 1
        ? "needs you"
        : "need you"
      : "in trouble";
  return `${count} worker${count === 1 ? "" : "s"} ${what}`;
}

// A row's card: a lead's, or a worker's from its lead's team.
function seenOf(id: string, rows: BoardRow[], tasks: Summary[]): Seen | null {
  for (const lead of rows) {
    if (lead.session === id) {
      return {
        title: lead.task,
        state: shownState(lead),
        calling: calling(lead),
        now: lead.now,
        needs: lead.needs,
        asks: lead.asks,
        queued: lead.queued?.length,
        held: lead.held,
        wakes: lead.wakes,
      };
    }
    const member = lead.team?.find((m) => m.session === id);
    if (member) {
      const task = tasks.find((t) => t.id === id);
      return {
        title: task ? nameOf(task) : "A worker",
        state: workerState(lead, member),
        now: member.now,
        needs: member.needs,
        asks: member.asks ?? [],
        queued: member.queued?.length,
        held: member.held,
      };
    }
  }
  return null;
}

// What a row says under its name on a phone: what it handed the user, else where it is, else its state. A lead in
// trouble says what went wrong first (a phone has no hover for the icon's tip).
const said = (seen: Seen | null) =>
  seen?.needs || seen?.now || (seen ? stateTitle(seen.state) : "");

export function Sidebar() {
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const workspaces = useZero((s) => s.workspaces);
  const current = useZero((s) => s.workspace);
  const read = useRead();
  const asks = useInboxCount();
  const devices = useMacNames();
  const spaces = useZero((s) => s.macSpaces);
  // By state (the most urgent first, the newest within one), or by name: the Tasks menu's pick; what's folded or opened.
  // Shared with a task's top bar, which steps through the same list (lib/order.ts).
  const { sort, opened, folded } = useView();
  const byUrgency = byOrder(sort);
  // The task open: a worker's lead shows its workers while it is, without opening the lead for good.
  const open = useRouterState({
    select: (s) => s.location.pathname.match(/^\/t\/([^/]+)/)?.[1],
  });
  const at = open ? placeOf(tasks, open) : null;
  // This Mac's tasks: the workspace shown first, the open task's row held where it was when it opened (lib/order.ts);
  // then each other Mac's, under its own workspaces (lib/network.ts).
  const sorted = [
    ...leadsHere(rows, current, sort, at?.lead ?? open),
    ...rows
      .filter((row) => !row.device && (row.workspace ?? "zero") !== current)
      .sort(byUrgency),
  ];
  const others = machines(rows, tasks, devices, spaces);
  // With the rail (a wider screen), the workspace shown and only its tasks; a phone has no rail, and lists them all.
  const shownSpace = workspaces.find((w) => w.id === current);
  const name = shownSpace?.name ?? "Zero";
  const elsewhere = (row: BoardRow) => (row.workspace ?? "zero") !== current;
  const here = sorted.filter((row) => !elsewhere(row)).length;
  const nameBone = useShape(
    "workspace",
    read || workspaces.length ? name : null,
    "A workspace"
  );
  const bones = Number(
    useShape(`tasks:${current}`, read || rows.length ? here : null, "4")
  );
  const toggle = toggleOpened;
  // A machine's label folds its tasks: its name first and whole, its state beside it cut to the room left (the whole
  // on hover). With the sidebar's icons, the short line alone.
  const machineLabel = (key: string, name: string, state?: string | null) => (
    <SidebarGroupLabel
      render={
        <button
          type="button"
          aria-expanded={!folded.has(key)}
          onClick={() => toggleFolded(key)}
        />
      }
      title={state ? `${name} · ${state}` : undefined}
      className="mt-3 h-11 w-full gap-1.5 rounded-md font-medium text-ink md:h-8 transition-colors duration-150 hover:bg-hover icons:pointer-events-none"
    >
      <span className="max-w-[calc(100%-18px)] shrink-0 truncate">{name}</span>
      {state && (
        <span className="min-w-0 truncate font-normal text-muted">{state}</span>
      )}
      <Icon
        name="chevron-down"
        className={`ml-auto size-3 shrink-0 text-muted transition-transform duration-150 icons:hidden ${folded.has(key) ? "-rotate-90" : ""}`}
      />
    </SidebarGroupLabel>
  );
  const awayLine = (mac: (typeof others)[number]) =>
    mac.away
      ? mac.since
        ? `Offline since ${stamp(mac.since * 1000)}`
        : "Offline"
      : mac.limitedUntil
        ? `Paused until ${stamp(mac.limitedUntil * 1000)}`
        : null;
  // A task opened from elsewhere (the inbox, a link, a worker's page) shows its own workspace: lib/places.
  const pick = usePick();
  const navigate = useNavigate();

  // The card beside a row the pointer rests on: after 450 ms, at once while one shows; gone 200 ms after it leaves
  // (time to reach the next row warm, or the card itself, which stays while the pointer is on it), and as a row is
  // pressed. A row reached by the keyboard shows it at once.
  const [peek, setPeek] = useState<{ id: string; top: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  // The row's name, when it is cut, glides to its end meanwhile (lib/marquee.ts).
  const gliding = useRef(() => {});
  const hover = {
    enter: (e: PointerEvent<HTMLElement>, id: string) => {
      if (e.pointerType !== "mouse") {
        return;
      }
      gliding.current();
      gliding.current = glide(
        e.currentTarget.querySelector<HTMLElement>("[data-name]")
      );
      clearTimeout(timer.current);
      const top = e.currentTarget.getBoundingClientRect().top;
      if (peek) {
        setPeek({ id, top });
      } else {
        timer.current = setTimeout(() => setPeek({ id, top }), 450);
      }
    },
    leave: () => {
      gliding.current();
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setPeek(null), 200);
    },
    press: () => {
      gliding.current();
      clearTimeout(timer.current);
      setPeek(null);
    },
    focus: (e: FocusEvent<HTMLElement>, id: string) => {
      if (!(e.target as HTMLElement).matches(":focus-visible")) {
        return;
      }
      clearTimeout(timer.current);
      setPeek({ id, top: e.currentTarget.getBoundingClientRect().top });
    },
  };
  // The task open, however it was opened (a link, the Inbox, a workspace picked): its row brought into view, no
  // further than needed and clear of the list's soft ends (the rows' scroll margins). A worker's worker has no row: the worker that holds it.
  const openRow = at?.holder ?? open;
  useEffect(() => {
    if (openRow) {
      document
        .querySelector(
          `nav[aria-label="Tasks"] a[href="/t/${CSS.escape(openRow)}"]`
        )
        ?.scrollIntoView({ block: "nearest" });
    }
  }, [openRow, current, read]);
  const seen = (id: string) => seenOf(id, rows, tasks);
  const peeked = peek && seen(peek.id);
  const leadRow = (
    row: BoardRow,
    elsewhere: boolean,
    hide = false,
    away = false
  ) => (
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
      className="w-full shrink-0 overflow-hidden bg-sidebar max-md:relative pt-[env(safe-area-inset-top)] md:border-r md:border-stroke max-md:group-not-has-[[data-home]]/app:hidden"
    >
      <SidebarHeader>
        {/* Its name once zerod has listed the workspaces, not "Zero" first. */}
        <Skeleton
          data={read || workspaces.length ? name : null}
          sample={nameBone}
          label="Loading the workspace"
          className="min-w-0 max-md:hidden"
        >
          {(shown) => (
            <h1 className="truncate text-[15px] font-semibold">{shown}</h1>
          )}
        </Skeleton>
        {/* A phone has no rail: the workspace shown is picked here, the list's head. */}
        <Skeleton
          data={read || workspaces.length ? name : null}
          sample={nameBone}
          label="Loading the workspace"
          className="min-w-0 md:hidden"
        >
          {(shown) => (
            <DropdownMenu>
              <DropdownMenuTrigger
                aria-label={`Workspace: ${shown}`}
                className="-ml-1.5 flex h-11 min-w-0 items-center gap-3 rounded-lg px-1.5 text-[15px] font-semibold transition-colors duration-150 hover:bg-hover data-popup-open:bg-hover"
              >
                {/* Its tile always, so the name doesn't move as the list comes; a dot when another workspace needs you. */}
                <span className="relative shrink-0">
                  <WorkspaceMark workspace={shownSpace ?? {}} selected />
                  {workspaces.some(
                    (w) => w.id !== current && needsYouIn(rows, w.id)
                  ) && (
                    <span
                      aria-label="Another workspace needs you"
                      className="absolute -top-px -right-px size-3 rounded-full border-2 border-sidebar bg-blue"
                    />
                  )}
                </span>
                <span className="truncate">{shown}</span>
                <Icon
                  name="chevron-expand-y"
                  className="size-3.5 shrink-0 text-muted"
                />
              </DropdownMenuTrigger>
              <DropdownMenuContent
                align="start"
                className="max-h-[60dvh] w-[calc(100vw-1.5rem)] max-w-80 overflow-y-auto"
              >
                {workspaces.map((w) => (
                  <DropdownMenuItem key={w.id} onClick={() => pick(w.id)}>
                    <WorkspaceGlyph
                      glyph={w.glyph}
                      fill="glyph"
                      className="size-4 shrink-0 text-menu-icon"
                    />
                    <span className="truncate">{w.name}</span>
                    {needsYouIn(rows, w.id) && (
                      <span
                        aria-label="Needs you"
                        className="size-2 shrink-0 rounded-full bg-blue"
                      />
                    )}
                    {w.id === current && (
                      <Icon name="check" className="ml-auto" />
                    )}
                  </DropdownMenuItem>
                ))}
                <DropdownMenuSeparator />
                <DropdownMenuItem render={<Link to="/workspaces/new" />}>
                  <Icon name="plus" />
                  New workspace
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          )}
        </Skeleton>
        <LinkLine />
      </SidebarHeader>
      <SidebarGroup>
        <SidebarMenu>
          {/* On a phone New task is the pill at the list's foot. */}
          <SidebarMenuItem className="max-md:hidden">
            <SidebarMenuButton
              tooltip="New task"
              render={<Link to="/new" />}
              className="data-[status=active]:bg-transparent md:data-[status=active]:bg-selected md:group-has-[[data-home]]/app:bg-selected"
            >
              <Icon
                name="compose"
                className="size-[17px] md:mx-[1.5px] md:size-[15px]"
              />
              New task
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton
              tooltip="All tasks"
              render={<Link to="/board" />}
              className="data-[status=active]:bg-selected max-md:h-[52px] max-md:gap-3.5 max-md:text-xl max-md:font-semibold"
            >
              <Icon
                name="list-checkbox"
                className="size-[15px] max-md:size-6 md:mx-[1.5px]"
              />
              All tasks
            </SidebarMenuButton>
          </SidebarMenuItem>
          {/* On a phone, which has no rail: the Inbox among the places. */}
          <SidebarMenuItem className="max-md:order-first md:hidden">
            <SidebarMenuButton
              render={<Link to="/inbox" />}
              className="max-md:h-[52px] max-md:gap-3.5 max-md:text-xl max-md:font-semibold"
            >
              <Icon
                name="inbox"
                className="size-[15px] max-md:size-6 md:mx-[1.5px]"
              />
              Inbox
            </SidebarMenuButton>
            {asks > 0 && <SidebarMenuBadge>{asks}</SidebarMenuBadge>}
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton
              tooltip="Later"
              render={<Link to="/later" />}
              className="data-[status=active]:bg-selected max-md:h-[52px] max-md:gap-3.5 max-md:text-xl max-md:font-semibold"
            >
              <Icon
                name="bookmark"
                className="size-[15px] max-md:size-6 md:mx-[1.5px]"
              />
              Later
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton
              tooltip="Scratchpads"
              render={<Link to="/pads" />}
              className="data-[status=active]:bg-selected max-md:h-[52px] max-md:gap-3.5 max-md:text-xl max-md:font-semibold"
            >
              <Icon
                name="note-3"
                className="size-[15px] max-md:size-6 md:mx-[1.5px]"
              />
              Scratchpads
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton
              tooltip="Loops"
              render={<Link to="/loops" />}
              className="data-[status=active]:bg-selected max-md:h-[52px] max-md:gap-3.5 max-md:text-xl max-md:font-semibold"
            >
              <Icon
                name="repeat"
                className="size-[15px] max-md:size-6 md:mx-[1.5px]"
              />
              Loops
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarGroup>
      <MemoryNotice />
      {/* The heading scrolls away with its rows, as the Mac's; the list is soft at both ends (styles.css). */}
      <div
        ref={fades}
        className="fades fades-always flex min-h-0 flex-1 flex-col overflow-y-auto"
      >
        <SidebarGroup className="mt-3.5 mb-0.5 shrink-0">
          <SidebarGroupLabel>Tasks</SidebarGroupLabel>
          {/* The tasks it lists: the workspace shown, picked in the rail or, on a phone, at the list's head. */}
          <TasksMenu
            rows={sorted.filter((row) => !elsewhere(row))}
            sort={sort}
            setSort={setSort}
            className="absolute top-1.5 right-5 flex size-5 items-center justify-center rounded-[5px] text-muted transition-colors duration-150 before:absolute before:-inset-2 max-md:before:-inset-3 md:top-1 md:right-[15px] md:size-6 md:rounded-md hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink icons:hidden"
          />
        </SidebarGroup>
        <Skeleton
          data={read || rows.length ? sorted : null}
          sample={sampleIn(current, bones)}
          label="Loading the tasks"
          className="shrink-0"
        >
          {(list) => (
            <Gliding space={current}>
              {(glided) => (
                <SidebarMenu
                  ref={glided}
                  aria-label="Tasks"
                  className="relative px-2.5 pb-9 max-md:pb-[calc(84px+env(safe-area-inset-bottom))]"
                >
                  {/* With the sidebar's icons, under Tasks' own line: one line for each other Mac. */}
                  {others.length > 0 && (
                    <li className="icons:hidden">
                      {machineLabel("here", "This machine")}
                    </li>
                  )}
                  {list.map((lead) =>
                    leadRow(
                      lead,
                      elsewhere(lead),
                      others.length > 0 && folded.has("here")
                    )
                  )}
                  {read && !rows.length && !others.length && (
                    <li className="flex h-11 items-center px-2.5 text-[15px] text-muted md:h-[30px] md:text-[13px] icons:hidden">
                      No tasks yet
                    </li>
                  )}
                  {read &&
                    sorted.length > 0 &&
                    !here &&
                    !folded.has("here") && (
                      <li className="px-2.5 py-2 text-sm text-muted icons:hidden">
                        No tasks in {name} yet.
                      </li>
                    )}
                  {/* Another Mac: its name (away, since when; over its day's budget, until when), its workspaces, its tasks. */}
                  {others.map((mac) => (
                    <li key={mac.key}>
                      {machineLabel(mac.key, mac.name, awayLine(mac))}
                      <SidebarMenu
                        aria-label={mac.name}
                        className={
                          folded.has(mac.key) ? "hidden icons:flex" : undefined
                        }
                      >
                        {mac.places.map((place) =>
                          place.name ? (
                            <li key={place.workspace}>
                              <SidebarGroupLabel
                                render={<h3 />}
                                className="h-7 gap-1.5 pl-5 text-xs icons:hidden"
                              >
                                {place.space?.glyph && (
                                  <WorkspaceGlyph
                                    glyph={place.space.glyph}
                                    fill="outline"
                                    className="size-3.5"
                                  />
                                )}
                                {place.name}
                              </SidebarGroupLabel>
                              <SidebarMenu
                                aria-label={`${mac.name} › ${place.name}`}
                              >
                                {[...place.leads]
                                  .sort(byUrgency)
                                  .map((row) =>
                                    leadRow(row, false, false, mac.away)
                                  )}
                              </SidebarMenu>
                            </li>
                          ) : (
                            [...place.leads]
                              .sort(byUrgency)
                              .map((row) =>
                                leadRow(row, false, false, mac.away)
                              )
                          )
                        )}
                      </SidebarMenu>
                    </li>
                  ))}
                </SidebarMenu>
              )}
            </Gliding>
          )}
        </Skeleton>
      </div>
      {/* A phone has no rail: New task, Agents and Settings float at the list's foot, and the list runs under them. */}
      <div className="pointer-events-none absolute inset-x-0 bottom-0 flex items-end justify-between px-4 pb-[max(16px,env(safe-area-inset-bottom))] md:hidden">
        <Link
          to="/new"
          className={`${afloat} gap-2 bg-knob px-5 text-[15px] font-semibold text-on-knob`}
        >
          <Icon name="compose" className="size-[18px]" />
          New task
        </Link>
        <div className={`${afloat} bg-raised px-1 ring-1 ring-stroke`}>
          <Link
            to="/agents"
            aria-label="Agents"
            className="flex size-11 items-center justify-center rounded-full"
          >
            <Icon name="robot" className="size-5" />
          </Link>
          <Link
            to="/settings"
            aria-label="Settings"
            className="flex size-11 items-center justify-center rounded-full"
          >
            <Icon name="gear" className="size-5" />
          </Link>
        </div>
      </div>
      {peek && peeked && (
        <Suspense fallback={null}>
          <Peek
            seen={peeked}
            top={peek.top}
            onEnter={() => clearTimeout(timer.current)}
            onLeave={hover.press}
            onOpen={() => {
              hover.press();
              navigate({ to: "/t/$id", params: { id: peek.id } });
            }}
          />
        </Suspense>
      )}
    </Column>
  );
}

// The leads' list with its glide: a component of its own, so the glide measures the list as it mounts (Skullet swaps
// its sample rows for the real ones without the sidebar drawing again), and each copy Skullet draws has its own ref.
function Gliding({
  space,
  children,
}: {
  space: string;
  children: (list: RefObject<HTMLUListElement | null>) => ReactNode;
}) {
  const list = useRef<HTMLUListElement>(null);
  useGlide(list, space);
  return children(list);
}

// Tasks coming and going move the rest smoothly, as the Mac's list: a lead whose place among the others changed glides
// there in 250 ms, one that arrives fades in from above, one that leaves fades out where it was (a copy of it, drawn
// over the list, the rows below gliding up under it). Never when the whole list changes (a workspace picked, the first
// load), nor when a lead only folds or unfolds, nor under reduced motion. The layout is read only when the leads' ids,
// their shown state or their workers' rows changed: a board tick that changed none of them reads nothing.
// ponytail: the key misses a row's own height changing (it has none today); add it to `key` if rows ever wrap.
function useGlide(list: RefObject<HTMLElement | null>, space: string) {
  const was = useRef<{
    space: string;
    key: string;
    order: string;
    tops: Map<string, number>;
    rows: Map<string, HTMLElement>;
    left: number;
    width: number;
  } | null>(null);
  useLayoutEffect(() => {
    const ul = list.current;
    const all = [
      ...(ul?.querySelectorAll<HTMLElement>(":scope > li[data-lead]") ?? []),
    ];
    const key = all
      .map(
        (r) =>
          `${r.dataset.lead} ${r.className} ${r.getElementsByTagName("li").length}`
      )
      .join();
    const before = was.current;
    if (before?.space === space && before.key === key) {
      return;
    }
    const rows = all.filter((r) => r.offsetParent);
    const tops = new Map(rows.map((r) => [r.dataset.lead!, r.offsetTop]));
    const order = [...tops.keys()].join();
    was.current = {
      space,
      key,
      order,
      tops,
      rows: new Map(rows.map((r) => [r.dataset.lead!, r])),
      left: rows[0]?.offsetLeft ?? 0,
      width: rows[0]?.offsetWidth ?? 0,
    };
    if (
      !ul ||
      !before ||
      before.space !== space ||
      before.order === order ||
      ![...tops.keys()].some((id) => before.tops.has(id))
    ) {
      return;
    }
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      return;
    }
    const glide = { duration: 250, easing: "cubic-bezier(0.2, 0.9, 0.3, 1)" };
    const plan = glidePlan(before.tops, tops);
    const row = (id: string) => was.current!.rows.get(id)!;
    for (const id of plan.arrive) {
      row(id).animate(
        [
          { opacity: 0, transform: "translateY(-12px)" },
          { opacity: 1, transform: "none" },
        ],
        glide
      );
    }
    for (const [id, by] of plan.move) {
      row(id).animate(
        [{ transform: `translateY(${by}px)` }, { transform: "none" }],
        glide
      );
    }
    for (const id of plan.leave) {
      const gone = before.rows.get(id);
      if (!gone) {
        continue;
      }
      const ghost = gone.cloneNode(true) as HTMLElement;
      ghost.removeAttribute("data-lead");
      ghost.className = "";
      ghost.inert = true;
      ghost.setAttribute("aria-hidden", "true");
      Object.assign(ghost.style, {
        position: "absolute",
        top: `${before.tops.get(id)}px`,
        left: `${before.left}px`,
        width: `${before.width}px`,
        pointerEvents: "none",
      });
      ul.append(ghost);
      ghost.animate([{ opacity: 1 }, { opacity: 0 }], glide).finished.then(
        () => ghost.remove(),
        () => ghost.remove()
      );
    }
  });
}

// The link to the machine, at the end of a sidebar's header while it is down: Reconnecting… for a blip; past that,
// that it can't be reached, with Retry (and Join again on the console). On one line, short, so the header's name keeps
// its room; the whole of it on hover.
export function LinkLine() {
  const status = useZero((s) => s.status);
  const lost = useZero(linkLost);
  const join = useZero(joinAgain);
  // The relay's daily limit: its own words in Can't reach's place, cut to the line, whole on hover.
  const limited = useZero((s) => s.limited?.text);
  if (!lost) {
    return status === "offline" ? (
      <span className="ml-auto shrink-0 text-[13px] whitespace-nowrap text-muted icons:hidden">
        Reconnecting…
      </span>
    ) : null;
  }
  return (
    <span
      role="status"
      title={limited ?? "Can't reach your machine"}
      className={`ml-auto flex items-center gap-1 text-[13px] whitespace-nowrap text-muted icons:hidden ${limited ? "min-w-0 flex-1 justify-end" : "shrink-0"}`}
    >
      {limited ? (
        <span className="min-w-0 truncate">{limited}</span>
      ) : (
        "Can't reach"
      )}{" "}
      ·
      <button
        type="button"
        onClick={() => zero.retryNow()}
        className="font-medium text-ink"
      >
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
  );
}

// What floats at the phone list's foot: a pill, 52 px, over the list.
const afloat =
  "pointer-events-auto flex h-[52px] items-center rounded-full shadow-lg transition-[scale] duration-150 active:scale-[0.97]";

// A lead and, shown, its workers, a row each on a branch from under its title, with no gap between them: the branch
// runs unbroken. `holder`: the worker row that holds a
// worker's worker open (it has no row of its own).
type Hover = {
  enter: (e: PointerEvent<HTMLElement>, id: string) => void;
  leave: () => void;
  press: () => void;
  focus: (e: FocusEvent<HTMLElement>, id: string) => void;
};

function Lead({
  lead,
  elsewhere,
  hide,
  away,
  workers,
  shown,
  holder,
  holding,
  toggle,
  hover,
  seen,
}: {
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
  const navigate = useNavigate();
  const on = (id: string) => ({
    onPointerEnter: (e: PointerEvent<HTMLElement>) => hover.enter(e, id),
    onPointerLeave: hover.leave,
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      hover.press();
      // A task opens as the mouse's button goes down, as the Mac's row (on its release, the switch waits out the
      // click). The link still opens it for the keyboard, a finger, and a click with a key held (a new tab).
      if (
        e.pointerType === "mouse" &&
        e.button === 0 &&
        !(e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) &&
        (e.target as HTMLElement).closest("a")
      ) {
        navigate({ to: "/t/$id", params: { id } });
      }
    },
    onFocus: (e: FocusEvent<HTMLElement>) => hover.focus(e, id),
    onBlur: hover.leave,
  });
  return (
    <SidebarMenuItem
      data-lead={lead.session}
      className={
        hide
          ? elsewhere
            ? "hidden"
            : "hidden icons:block"
          : elsewhere
            ? "hidden"
            : undefined
      }
    >
      <TaskRowMenu id={lead.session} name={lead.task} workers={workers.length}>
        {/* Its menu open: the row stays lit, as under the pointer. */}
        <div className="group/row relative" {...on(lead.session)}>
          <SidebarMenuButton
            size="task"
            render={<Link to="/t/$id" params={{ id: lead.session }} />}
            className={`scroll-mt-5 scroll-mb-7 group-data-popup-open/row:bg-row-hover data-[status=active]:bg-selected ${holding ? "icons:bg-selected" : ""} ${away ? "text-muted" : ""}`}
          >
            <Name
              name={lead.task}
              said={
                ((lead.own ?? lead.state) === "trouble" && lead.trouble) ||
                said(seen(lead.session))
              }
            />
            {workers.length > 0 && (
              <span
                aria-hidden
                className="w-5 shrink-0 md:w-[18px] icons:hidden"
              />
            )}
            <StateIcon state={shownState(lead)} why={plain(why(lead))} />
          </SidebarMenuButton>
          {workers.length > 0 && (
            // In its room before the state, outside the row's link so its click is its own.
            <SidebarMenuAction
              aria-expanded={shown}
              aria-label={
                shown
                  ? `Hide ${lead.task}'s workers`
                  : `Show ${lead.task}'s workers`
              }
              title={shown ? "Hide its workers" : "Show its workers"}
              onClick={toggle}
              className="right-[42px] md:right-[29px]"
            >
              <Icon
                name="chevron-down"
                className={`size-3 transition-transform duration-150 md:size-2.5 ${shown ? "" : "-rotate-90"}`}
              />
            </SidebarMenuAction>
          )}
        </div>
      </TaskRowMenu>
      {/* With the sidebar's icons, leads alone: a worker shows on its lead's page. */}
      {shown && workers.length > 0 && (
        <SidebarMenu
          aria-label={`${lead.task}'s workers`}
          className="gap-0 icons:hidden"
        >
          {workers.map((worker, n) => {
            const member = lead.team?.find((m) => m.session === worker.id);
            return (
              <SidebarMenuItem key={worker.id}>
                <TaskRowMenu id={worker.id} name={nameOf(worker)}>
                  <SidebarMenuButton
                    size="task"
                    render={<Link to="/t/$id" params={{ id: worker.id }} />}
                    aria-current={holder === worker.id ? "true" : undefined}
                    className="scroll-mt-5 scroll-mb-7 gap-1.5 pl-0 data-[status=active]:bg-selected aria-[current=true]:bg-selected"
                    {...on(worker.id)}
                  >
                    <Branch last={n === workers.length - 1} />
                    <Name name={nameOf(worker)} said={said(seen(worker.id))} />
                    <StateIcon
                      state={workerState(lead, member, worker)}
                      why={member && plain(why(lead, member))}
                    />
                  </SidebarMenuButton>
                </TaskRowMenu>
              </SidebarMenuItem>
            );
          })}
        </SidebarMenu>
      )}
    </SidebarMenuItem>
  );
}

// A row's name; under it, what it says: shown on a phone, read out elsewhere (the card beside it is for the eye).
function Name({ name, said }: { name: string; said: string }) {
  return (
    <span className="flex min-w-0 flex-1 flex-col icons:sr-only">
      <span data-name className="truncate">
        {plain(name)}
      </span>
      <span className="truncate text-[13px] text-muted md:sr-only">
        {plain(said)}
      </span>
    </span>
  );
}

// The line from under the lead's title down to this worker and across to its title; it runs on past one not last.
function Branch({ last }: { last: boolean }) {
  return (
    <span aria-hidden className="relative h-full w-7 shrink-0">
      <span
        className={`absolute left-3.5 top-0 w-px bg-muted/35 ${last ? "h-1/2" : "h-full"}`}
      />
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
    if (!ready) {
      return;
    }
    let timer: ReturnType<typeof setTimeout>;
    let gone = false;
    const read = () =>
      zero.call("memory").then(
        (answer) => {
          if (gone) {
            return;
          }
          setShort(answer as MemoryShortage | null);
          timer = setTimeout(read, answer ? 10_000 : 30_000);
        },
        // Refused (a zerod from before the op) or the link gone: asked again later, at the same cost.
        () => !gone && (timer = setTimeout(read, 30_000))
      );
    read();
    return () => ((gone = true), clearTimeout(timer));
  }, [ready]);
  if (!short) {
    return null;
  }
  return (
    <section
      aria-label="Memory is short"
      title={memoryTip(short)}
      className="mx-2.5 mt-3 flex flex-col rounded-lg bg-well px-2.5 py-1.5 text-[12px] icons:hidden"
    >
      <h2 className="flex h-[18px] items-center gap-1.5 font-medium">
        <Icon
          name="triangle-warning"
          className={`size-3 ${short.critical ? "text-red" : "text-orange"}`}
        />
        Memory is short
      </h2>
      {memoryLines(short).map((g) => (
        <p
          key={g.name}
          title={g.processes === 1 ? "1 process" : `${g.processes} processes`}
          className="flex h-[18px] items-center gap-1.5 pl-[18px] text-[11px] text-muted"
        >
          <span className="min-w-0 flex-1 truncate">{g.name}</span>
          <span className="shrink-0 tabular-nums">{bytes(g.memory)}</span>
        </p>
      ))}
    </section>
  );
}
