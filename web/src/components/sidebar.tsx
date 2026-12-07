import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import {
  type ComponentProps,
  type FocusEvent,
  lazy,
  memo,
  type PointerEvent,
  type ReactNode,
  type RefObject,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { shownState } from "../lib/board";
import {
  bytes,
  type MemoryShortage,
  memoryLines,
  memoryTip,
} from "../lib/details";
import { glide } from "../lib/marquee";
import { machines, useMacNames } from "../lib/network";
import {
  arrange,
  byOrder,
  dropAt,
  leadsHere,
  makeWay,
  setSort,
  toggleFolded,
  toggleOpened,
  useView,
} from "../lib/order";
import { usePick } from "../lib/places";
import { plain } from "../lib/plain";
import { needsYouIn } from "../lib/rail";
import { useShape } from "../lib/shape";
import {
  glidePlan,
  leadOpens,
  why,
  workerState,
  workersCalling,
} from "../lib/sidebar";
import { stamp } from "../lib/words";
import {
  type BoardRow,
  joinAgain,
  linkLost,
  linkWord,
  lostLine,
  lostTip,
  nameOf,
  placeOf,
  type Summary,
  stateTitle,
  useInboxCount,
  useZero,
  type Workspace,
  workersOf,
  zero,
} from "../lib/zero";
import { fades } from "./fades";
import type { Seen } from "./peek";
import { SideColumn } from "./side-column";
import { StateIcon } from "./state-icon";
import { TaskRowMenu } from "./task-menu";
import { TasksMenu } from "./tasks-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import {
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuAction,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
} from "./ui/sidebar";
import { Skeleton, useRead } from "./ui/skeleton";
import { WorkspaceGlyph, WorkspaceMark } from "./workspace-mark";

const TASK_ID_PATH = /^\/t\/(?<task>[^/]+)/u;

// The card beside a row the pointer rests on: out of the first load, read once the page is idle, long before a
// pointer has rested 450 ms on a row.
const peekCard = () => import("./peek");
const Peek = lazy(peekCard);
if (typeof window !== "undefined") {
  (window.requestIdleCallback ?? ((run: () => void) => setTimeout(run, 1)))(
    () => {
      peekCard();
    }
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
  // Needing the user: the workers with a card waiting, at any depth (lib/sidebar), as the row's tip counts them.
  if (lead.state === "needsYou") {
    return workersCalling(lead)?.words ?? null;
  }
  const count = (lead.team ?? []).filter((m) => m.state === lead.state).length;
  return count ? `${count} worker${count === 1 ? "" : "s"} in trouble` : null;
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
    select: (s) => s.location.pathname.match(TASK_ID_PATH)?.[1],
  });
  const at = open ? placeOf(tasks, open) : null;
  const shownSpace = workspaces.find((w) => w.id === current);
  // This Mac's tasks: the workspace shown first, the open task's row held where it was when it opened (lib/order.ts);
  // then each other Mac's, under its own workspaces (lib/network.ts).
  const sorted = [
    ...leadsHere(rows, current, sort, at?.lead ?? open, shownSpace?.tasks),
    ...rows
      .filter((row) => !row.device && (row.workspace ?? "zero") !== current)
      .sort(byUrgency),
  ];
  const others = machines(rows, tasks, devices, spaces);
  // With the rail (a wider screen), the workspace shown and only its tasks; a phone has no rail, and lists them all.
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
  const awayLine = (mac: (typeof others)[number]) => {
    if (mac.away) {
      return mac.since ? `Offline since ${stamp(mac.since * 1000)}` : "Offline";
    }
    return mac.limitedUntil
      ? `Paused until ${stamp(mac.limitedUntil * 1000)}`
      : null;
  };
  // A task opened from elsewhere (the inbox, a link, a worker's page) shows its own workspace: lib/places.
  const pick = usePick();
  const navigate = useNavigate();

  // The card beside a row the pointer rests on: after 450 ms, at once while one shows; gone 200 ms after it leaves
  // (time to reach the next row warm, or the card itself, which stays while the pointer is on it), and as a row is
  // pressed. A row reached by the keyboard shows it at once.
  const [peek, setPeek] = useState<{ id: string; top: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  // The row's name, when it is cut, glides to its end meanwhile (lib/marquee.ts).
  const gliding = useRef<() => void>(() => undefined);
  // Read by `enter` as it runs, so the rows' handlers stay the same while a card comes and goes.
  const peeking = useRef(peek);
  peeking.current = peek;
  const press = useCallback(() => {
    gliding.current();
    clearTimeout(timer.current);
    setPeek(null);
  }, []);
  const hover = useMemo<Hover>(
    () => ({
      enter: (e, id) => {
        if (e.pointerType !== "mouse") {
          return;
        }
        gliding.current();
        gliding.current = glide(
          e.currentTarget.querySelector<HTMLElement>("[data-name]")
        );
        clearTimeout(timer.current);
        const { top } = e.currentTarget.getBoundingClientRect();
        if (peeking.current) {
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
      press,
      focus: (e, id) => {
        if (!(e.target as HTMLElement).matches(":focus-visible")) {
          return;
        }
        clearTimeout(timer.current);
        setPeek({ id, top: e.currentTarget.getBoundingClientRect().top });
      },
    }),
    [press]
  );
  // The task open, however it was opened (a link, the Inbox, a workspace picked): its row brought into view, no
  // further than needed and clear of the list's soft ends (the rows' scroll margins). A worker's worker has no row: the worker that holds it.
  // Once its row is drawn: the list read (not its samples), and its workspace the one shown (another Mac's rows always
  // are).
  const openRow = at?.holder ?? open;
  const openLead = rows.find((r) => r.session === (at?.lead ?? open));
  const rowShown =
    read && !!openRow && !(openLead && !openLead.device && elsewhere(openLead));
  useEffect(() => {
    if (openRow && rowShown) {
      document
        .querySelector(
          // A lead whose link opens a worker's card: by its row.
          `nav[aria-label="Tasks"] :is(a[href="/t/${CSS.escape(openRow)}"], [data-lead="${CSS.escape(openRow)}"] a)`
        )
        ?.scrollIntoView({ block: "nearest" });
    }
  }, [openRow, rowShown]);
  const seen = useCallback(
    (id: string) => seenOf(id, rows, tasks),
    [rows, tasks]
  );
  const peeked = peek && seen(peek.id);
  const peekId = peek?.id;
  const holdPeek = useCallback(() => clearTimeout(timer.current), []);
  const openPeek = useCallback(() => {
    press();
    if (peekId) {
      navigate({ to: "/t/$id", params: { id: peekId } });
    }
  }, [press, navigate, peekId]);
  const leadRow = (
    row: BoardRow,
    isElsewhere: boolean,
    hide = false,
    away = false,
    // This machine's lead in the workspace shown: dragged into place.
    movable = false
  ) => (
    <Lead
      arrangeIn={movable ? current : undefined}
      away={away}
      elsewhere={isElsewhere}
      hide={hide}
      holder={at?.lead === row.session && at.holder !== open ? at.holder : null}
      holding={at?.lead === row.session && open !== row.session}
      hover={hover}
      isOpen={open === row.session}
      keep={at?.lead === row.session ? at.holder : null}
      key={row.session}
      lead={row}
      seen={seen}
      shown={opened.has(row.session)}
      tasks={tasks}
      toggle={toggleOpened}
    />
  );

  return (
    <SideColumn
      className="stack-root bg-sidebar app:bg-grouped md:border-stroke app:overflow-y-auto app:pt-0 w-full shrink-0 overflow-hidden pt-[env(safe-area-inset-top)] max-md:relative max-md:group-not-has-[[data-home]]/app:hidden md:border-r"
      label="Tasks"
    >
      {/* In the app, the list's title bar stays as the list scrolls under it, through its blur. */}
      <SidebarHeader className="app:bg-grouped/85 app:sticky app:top-0 app:z-10 app:h-[calc(64px+env(safe-area-inset-top))] app:pt-[env(safe-area-inset-top)] app:backdrop-blur-xl">
        {/* Its name once zerod has listed the workspaces, not "Zero" first. */}
        <Skeleton
          className="min-w-0 max-md:hidden"
          data={read || workspaces.length ? name : null}
          label="Loading the workspace"
          sample={nameBone}
        >
          {(shown) => (
            <h1 className="truncate text-[15px] font-semibold md:text-[13px]">
              {shown}
            </h1>
          )}
        </Skeleton>
        {/* A phone has no rail: the workspace shown is picked here, the list's head. */}
        <Skeleton
          className="min-w-0 md:hidden"
          data={read || workspaces.length ? name : null}
          label="Loading the workspace"
          sample={nameBone}
        >
          {(shown) => (
            <DropdownMenu>
              <DropdownMenuTrigger
                aria-label={`Workspace: ${shown}`}
                className="hover:bg-hover data-popup-open:bg-hover app:text-[30px]! app:font-bold app:tracking-tight -ml-1.5 flex h-11 min-w-0 items-center gap-3 rounded-lg px-1.5 text-[15px] font-semibold transition-colors duration-150"
              >
                {/* Its tile always, so the name doesn't move as the list comes; a dot when another workspace needs you. */}
                <span className="relative shrink-0">
                  <WorkspaceMark selected workspace={shownSpace ?? {}} />
                  {workspaces.some(
                    (w) => w.id !== current && needsYouIn(rows, w.id)
                  ) && (
                    <span
                      aria-label="Another workspace needs you"
                      className="border-sidebar bg-state-blue absolute -top-px -right-px size-3 rounded-full border-2"
                      role="img"
                    />
                  )}
                </span>
                <span className="truncate">{shown}</span>
                <Icon
                  className="text-muted size-3.5 shrink-0"
                  name="chevron-expand-y"
                />
              </DropdownMenuTrigger>
              <DropdownMenuContent
                align="start"
                className="max-h-[60dvh] w-[calc(100vw-1.5rem)] max-w-80 overflow-y-auto"
              >
                {workspaces.map((w) => (
                  <WorkspaceItem
                    current={w.id === current}
                    key={w.id}
                    needsYou={needsYouIn(rows, w.id)}
                    pick={pick}
                    workspace={w}
                  />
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
      <SidebarGroup className="app:px-4">
        {/* In the app, an iOS inset group. */}
        <SidebarMenu className="app:bg-cell app:gap-0 app:overflow-hidden app:rounded-[10px]">
          {/* On a phone New task is the pill at the list's foot. */}
          <SidebarMenuItem className="max-md:hidden">
            <SidebarMenuButton
              className="md:data-[status=active]:bg-selected md:group-has-[[data-home]]/app:bg-selected data-[status=active]:bg-transparent"
              render={<Link to="/new" />}
              tooltip="New task"
            >
              <Icon
                className="size-[17px] md:mx-[1.5px] md:size-[15px]"
                name="compose"
              />
              New task
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem className={placeItem}>
            <SidebarMenuButton
              className={placeLook}
              render={<Link to="/board" />}
              tooltip="All tasks"
            >
              <Icon className={placeIcon} name="list-checkbox" />
              All tasks
              {placeChevron}
            </SidebarMenuButton>
          </SidebarMenuItem>
          {/* On a phone, which has no rail: the Inbox among the places. */}
          <SidebarMenuItem
            className={`max-md:order-first md:hidden ${placeItem}`}
          >
            <SidebarMenuButton
              className={placeLook}
              render={<Link to="/inbox" />}
            >
              <Icon className={placeIcon} name="inbox" />
              Inbox
              {placeChevron}
            </SidebarMenuButton>
            {asks > 0 && (
              <SidebarMenuBadge className="app:right-10 app:text-[17px]">
                {asks}
              </SidebarMenuBadge>
            )}
          </SidebarMenuItem>
          <SidebarMenuItem className={placeItem}>
            <SidebarMenuButton
              className={placeLook}
              render={<Link to="/later" />}
              tooltip="Later"
            >
              <Icon className={placeIcon} name="bookmark" />
              Later
              {placeChevron}
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem className={placeItem}>
            <SidebarMenuButton
              className={placeLook}
              render={<Link to="/pads" />}
              tooltip="Scratchpads"
            >
              <Icon className={placeIcon} name="note-3" />
              Scratchpads
              {placeChevron}
            </SidebarMenuButton>
          </SidebarMenuItem>
          <SidebarMenuItem className={placeItem}>
            <SidebarMenuButton
              className={placeLook}
              render={<Link to="/loops" />}
              tooltip="Loops"
            >
              <Icon className={placeIcon} name="repeat" />
              Loops
              {placeChevron}
            </SidebarMenuButton>
          </SidebarMenuItem>
          {/* In the app, Settings among the places (no foot button for it there). */}
          <SidebarMenuItem className={`app:block hidden ${placeItem}`}>
            <SidebarMenuButton
              className={placeLook}
              render={<Link to="/settings" />}
            >
              <Icon className={placeIcon} name="gear" />
              Settings
              {placeChevron}
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarGroup>
      <MemoryNotice />
      {/* The heading scrolls away with its rows, as the Mac's; the list is soft at both ends (styles.css). */}
      <div
        className="fades fades-always app:flex-none app:overflow-visible app:[mask-image:none] flex min-h-0 flex-1 flex-col overflow-y-auto"
        ref={fades}
      >
        <SidebarGroup className="icons:my-1 mt-3.5 mb-0.5 shrink-0">
          <SidebarGroupLabel>Tasks</SidebarGroupLabel>
          {/* The tasks it lists: the workspace shown, picked in the rail or, on a phone, at the list's head. */}
          <TasksMenu
            className="text-muted hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink icons:hidden absolute top-1.5 right-5 flex size-5 items-center justify-center rounded-[5px] transition-colors duration-150 before:absolute before:-inset-2 max-md:before:-inset-3 md:top-1 md:right-[15px] md:size-6 md:rounded-md"
            rows={sorted.filter((row) => !elsewhere(row))}
            setSort={setSort}
            sort={sort}
          />
        </SidebarGroup>
        <Skeleton
          className="shrink-0"
          data={read || rows.length ? sorted : null}
          label="Loading the tasks"
          sample={sampleIn(current, bones)}
        >
          {(list) => (
            <Gliding space={current}>
              {(glided) => (
                <SidebarMenu
                  aria-label="Tasks"
                  className="relative px-2.5 pb-9 max-md:pb-[calc(84px+env(safe-area-inset-bottom))]"
                  ref={glided}
                >
                  {/* With the sidebar's icons, under Tasks' own line: one line for each other Mac. */}
                  {others.length > 0 && (
                    <li className="icons:hidden">
                      <MachineLabel
                        folded={folded.has("here")}
                        foldKey="here"
                        label="This machine"
                      />
                    </li>
                  )}
                  {list.map((lead) =>
                    leadRow(
                      lead,
                      elsewhere(lead),
                      others.length > 0 && folded.has("here"),
                      false,
                      !elsewhere(lead)
                    )
                  )}
                  {read && !rows.length && !others.length && (
                    <li className="text-muted icons:hidden flex h-11 items-center px-2.5 text-[15px] md:h-[30px] md:text-[13px]">
                      No tasks yet
                    </li>
                  )}
                  {read &&
                    sorted.length > 0 &&
                    !here &&
                    !folded.has("here") && (
                      <li className="text-muted icons:hidden px-2.5 py-2 text-sm">
                        No tasks in {name} yet.
                      </li>
                    )}
                  {/* Another Mac: its name (away, since when; over its day's budget, until when), its workspaces, its tasks. */}
                  {others.map((mac) => (
                    <li key={mac.key}>
                      <MachineLabel
                        folded={folded.has(mac.key)}
                        foldKey={mac.key}
                        label={mac.name}
                        state={awayLine(mac)}
                      />
                      <SidebarMenu
                        aria-label={mac.name}
                        className={
                          folded.has(mac.key) ? "icons:flex hidden" : undefined
                        }
                      >
                        {mac.places.map((place) =>
                          place.name ? (
                            <li key={place.workspace}>
                              <SidebarGroupLabel
                                className="icons:hidden h-7 gap-1.5 pl-5 text-xs"
                                render={placeHeading}
                              >
                                {place.space?.glyph ? (
                                  <WorkspaceGlyph
                                    className="size-3.5"
                                    fill="outline"
                                    glyph={place.space.glyph}
                                  />
                                ) : null}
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
          className={`${afloat} bg-knob text-on-knob gap-2 px-5 text-[15px] font-semibold`}
          to="/new"
        >
          <Icon className="size-[18px]" name="compose" />
          New task
        </Link>
        <div className={`${afloat} bg-raised ring-stroke px-1 ring-1`}>
          <Link
            aria-label="Agents"
            className="flex size-11 items-center justify-center rounded-full"
            to="/agents"
          >
            <Icon className="size-5" name="robot" />
          </Link>
          <Link
            aria-label="Settings"
            className="app:hidden flex size-11 items-center justify-center rounded-full"
            to="/settings"
          >
            <Icon className="size-5" name="gear" />
          </Link>
        </div>
      </div>
      {peek && peeked ? (
        <Suspense fallback={null}>
          <Peek
            onEnter={holdPeek}
            onLeave={press}
            onOpen={openPeek}
            seen={peeked}
            top={peek.top}
          />
        </Suspense>
      ) : null}
    </SideColumn>
  );
}

// The root list's places in the iPhone app: iOS rows in an inset group, the line between them starting past the icon,
// a chevron where a row opens a page.
const placeLook =
  "data-[status=active]:bg-selected max-md:h-[52px] max-md:gap-3.5 max-md:text-xl max-md:font-semibold app:h-11 app:gap-3 app:rounded-none app:px-3.5 app:text-[17px] app:font-normal";
const placeIcon = "size-[15px] max-md:size-6 md:mx-[1.5px] app:size-[22px]";
const placeItem =
  "app:after:absolute app:after:right-0 app:after:bottom-0 app:after:left-[50px] app:after:h-px app:after:bg-stroke app:last:after:hidden";
const placeChevron = (
  <span className="app:flex ml-auto hidden shrink-0">
    <Icon className="text-faint size-4" name="chevron-right" />
  </span>
);

// The leads' list with its glide: a component of its own, so the glide measures the list as it mounts (Skullet swaps
// its sample rows for the real ones without the sidebar drawing again), and each copy Skullet draws has its own ref.
function Gliding({
  space,
  children,
}: {
  space: string;
  children: (list: RefObject<HTMLUListElement | null>) => ReactNode;
}) {
  const list = useRef<HTMLUListElement | null>(null);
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
          `${r.dataset.lead} ${r.className} ${r.querySelectorAll("li").length}`
      )
      .join();
    const before = was.current;
    if (before?.space === space && before.key === key) {
      return;
    }
    const rows = all.flatMap((r) => {
      const id = r.dataset.lead;
      return r.offsetParent && id ? [{ id, r }] : [];
    });
    const byId = new Map<string, HTMLElement>(rows.map(({ id, r }) => [id, r]));
    const tops = new Map(rows.map(({ id, r }) => [id, r.offsetTop]));
    const order = [...tops.keys()].join();
    was.current = {
      space,
      key,
      order,
      tops,
      rows: byId,
      left: rows[0]?.r.offsetLeft ?? 0,
      width: rows[0]?.r.offsetWidth ?? 0,
    };
    const drop = dropped;
    dropped = null;
    if (
      !(ul && before) ||
      before.space !== space ||
      before.order === order ||
      ![...tops.keys()].some((id) => before.tops.has(id))
    ) {
      return;
    }
    // A lead let go: the rest made way already; it alone settles from where it was let go.
    if (drop) {
      byId.get(drop.id)?.animate(
        [
          {
            transform: `translateY(${drop.top - (tops.get(drop.id) ?? 0)}px)`,
          },
          { transform: "none" },
        ],
        settle
      );
      return;
    }
    glideLeads(ul, before, byId, tops);
  });
}

const settle = { duration: 250, easing: "cubic-bezier(0.2, 0.9, 0.3, 1)" };

// A lead let go after a drag, where it was drawn (its offsetTop plus the drag): read by useGlide as the list draws in
// its new order.
let dropped: { id: string; top: number } | null = null;

// A press on a lead that moves 4 px drags it with its workers; the other leads make way by its height, and let go it
// takes the slot it is over: the workspace's order is then as arranged, and the sort Manual (the Mac's `reorder`). The
// task still opens on the press, as the Mac's. A mouse or a pen only: a finger scrolls the list.
function dragLead(e: PointerEvent<HTMLElement>, workspace: string) {
  const row = e.currentTarget.closest<HTMLElement>("li[data-lead]");
  const list = row?.parentElement;
  if (
    !(row && list) ||
    e.pointerType === "touch" ||
    e.button !== 0 ||
    !(e.target as HTMLElement).closest("a")
  ) {
    return;
  }
  const grip = e.currentTarget;
  const from = e.clientY;
  let leads: HTMLElement[] = [];
  let heights: number[] = [];
  let y = 0;
  const at = () => leads.indexOf(row);
  const move = (m: globalThis.PointerEvent) => {
    y = m.clientY - from;
    if (!leads.length) {
      if (Math.abs(y) < 4) {
        return;
      }
      grip.setPointerCapture(m.pointerId);
      leads = [
        ...list.querySelectorAll<HTMLElement>(":scope > li[data-lead]"),
      ].filter((l) => l.offsetParent);
      // A lead's slot: to the next one's top (the pixel between included), the last its own height.
      heights = leads.map((l, i) =>
        i + 1 < leads.length
          ? leads[i + 1].offsetTop - l.offsetTop
          : l.offsetHeight
      );
      Object.assign(row.style, {
        position: "relative",
        zIndex: "10",
        background: "var(--color-sidebar)",
        borderRadius: "8px",
      });
      for (const l of leads) {
        if (l !== row) {
          l.style.transition = matchMedia("(prefers-reduced-motion: reduce)")
            .matches
            ? ""
            : "transform 200ms cubic-bezier(0.2, 0.9, 0.3, 1)";
        }
      }
    }
    const to = dropAt(heights, at(), y);
    row.style.transform = `translateY(${y}px)`;
    leads.forEach((l, i) => {
      if (l !== row) {
        l.style.transform = `translateY(${makeWay(i, at(), to, heights[at()])}px)`;
      }
    });
  };
  const end = (u: globalThis.PointerEvent) => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", end);
    removeEventListener("pointercancel", end);
    if (!leads.length) {
      return;
    }
    const was = at();
    const to = u.type === "pointerup" ? dropAt(heights, was, y) : was;
    const top = row.offsetTop + y;
    for (const l of leads) {
      Object.assign(l.style, {
        transform: "",
        transition: "",
        position: "",
        zIndex: "",
        background: "",
        borderRadius: "",
      });
    }
    if (to === was) {
      row.animate(
        [{ transform: `translateY(${y}px)` }, { transform: "none" }],
        settle
      );
      return;
    }
    const ids = leads.map((l) => l.dataset.lead ?? "");
    ids.splice(to, 0, ...ids.splice(was, 1));
    dropped = { id: ids[to], top };
    arrange(workspace, ids);
  };
  // On the window: a release anywhere ends it, before the 4 px as after.
  addEventListener("pointermove", move);
  addEventListener("pointerup", end);
  addEventListener("pointercancel", end);
}

interface Placed {
  left: number;
  rows: Map<string, HTMLElement>;
  tops: Map<string, number>;
  width: number;
}

// The leads from where they were (`before`) to where they are: arriving, moving and leaving, as useGlide says.
function glideLeads(
  ul: HTMLElement,
  before: Placed,
  byId: Map<string, HTMLElement>,
  tops: Map<string, number>
) {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
    return;
  }
  const easing = settle;
  const plan = glidePlan(before.tops, tops);
  for (const id of plan.arrive) {
    byId.get(id)?.animate(
      [
        { opacity: 0, transform: "translateY(-12px)" },
        { opacity: 1, transform: "none" },
      ],
      easing
    );
  }
  for (const [id, by] of plan.move) {
    byId
      .get(id)
      ?.animate(
        [{ transform: `translateY(${by}px)` }, { transform: "none" }],
        easing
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
    ghost.animate([{ opacity: 1 }, { opacity: 0 }], easing).finished.then(
      () => ghost.remove(),
      () => ghost.remove()
    );
  }
}

// The link to the machine, at the end of a sidebar's header while it isn't in: Connecting… while a reload's kept list
// shows (lib/shown.ts), Reconnecting… for a blip; past that,
// that it can't be reached, with Retry (and Join again on the console). On one line, short, so the header's name keeps
// its room; the whole of it on hover.
function retry() {
  zero.retryNow();
}

// Another Mac's workspace, as a heading over its tasks.
const placeHeading = (props: ComponentProps<"h3">) => <h3 {...props} />;

export function LinkLine() {
  const word = useZero(linkWord);
  const lost = useZero(linkLost);
  const join = useZero(joinAgain);
  // The relay's daily limit: its own words in Can't reach's place, cut to the line, whole on hover.
  const limited = useZero(lostLine);
  const lostWhole = useZero(lostTip);
  // Its short line keeps its width: the workspace's name gives way, not the word.
  const damaged = useZero((s) => !!s.damaged);
  if (!lost) {
    return word ? (
      <span
        className="text-muted icons:hidden ml-auto shrink-0 text-[13px] whitespace-nowrap"
        role="status"
      >
        {word}
      </span>
    ) : null;
  }
  return (
    <span
      className={`text-muted icons:hidden ml-auto flex items-center gap-1 text-[13px] whitespace-nowrap ${limited && !damaged ? "min-w-0 flex-1 justify-end" : "shrink-0"}`}
      role="status"
      title={lostWhole}
    >
      {limited ? (
        <span className="min-w-0 truncate">{limited}</span>
      ) : (
        "Can't reach"
      )}{" "}
      ·
      <button className="text-ink font-medium" onClick={retry} type="button">
        Retry
      </button>
      {join && (
        <>
          ·
          <Link className="text-ink font-medium" to="/account">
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
interface Hover {
  enter: (e: PointerEvent<HTMLElement>, id: string) => void;
  focus: (e: FocusEvent<HTMLElement>, id: string) => void;
  leave: () => void;
  press: () => void;
}

// Memoized: the list's rows draw again only when their own props change (not as a card comes and goes).
const Lead = memo(function LeadRow({
  arrangeIn,
  lead,
  elsewhere,
  hide,
  away,
  tasks,
  shown,
  keep,
  holder,
  holding,
  isOpen,
  toggle,
  hover,
  seen,
}: {
  // The workspace its drag arranges: this machine's leads in the workspace shown alone.
  arrangeIn?: string;
  lead: BoardRow;
  elsewhere: boolean;
  // Its machine folded: hidden, but with the sidebar's icons (no labels to unfold), shown.
  hide: boolean;
  // Its Mac is away: muted, as last seen.
  away: boolean;
  tasks: Summary[];
  // Its workers unfolded: the user's own choice, never forced by a worker being open.
  shown: boolean;
  // Folded, the worker the open task is under still shows (alone), until the user leaves it.
  keep: string | null;
  holder: string | null;
  // One of its workers is open: with the sidebar's icons (workers hidden), the lead shows it.
  holding: boolean;
  // Its own page open: lit, as its link may open a worker's card instead.
  isOpen: boolean;
  toggle: (lead: string) => void;
  hover: Hover;
  seen: (id: string) => Seen | null;
}) {
  const navigate = useNavigate();
  const workers = workersOf(tasks, lead.session);
  const listed = shown ? workers : workers.filter((w) => w.id === keep);
  // A card waiting under it, at any depth: the row needs the user, and opens that card (the oldest) directly.
  const { called, to } = leadOpens(lead, tasks);
  const { session } = lead;
  const toggleWorkers = useCallback(() => toggle(session), [toggle, session]);
  const on = (id: string) => ({
    onPointerEnter: (e: PointerEvent<HTMLElement>) => hover.enter(e, id),
    onPointerLeave: hover.leave,
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      hover.press();
      if (arrangeIn && id === session) {
        dragLead(e, arrangeIn);
      }
      // A task opens as the mouse's button goes down, as the Mac's row (on its release, the switch waits out the
      // click). The link still opens it for the keyboard, a finger, and a click with a key held (a new tab).
      // Where its link goes: a lead with a card waiting under it opens that card.
      const link = (e.target as HTMLElement).closest("a");
      if (
        e.pointerType === "mouse" &&
        e.button === 0 &&
        !(e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) &&
        link
      ) {
        navigate({ href: link.getAttribute("href") ?? "" });
      }
    },
    onFocus: (e: FocusEvent<HTMLElement>) => hover.focus(e, id),
    onBlur: hover.leave,
  });
  // A hidden row still shows while the sidebar is collapsed to its icons.
  const hidden = hide ? "icons:block hidden" : undefined;
  return (
    <SidebarMenuItem
      className={`${elsewhere ? "hidden" : (hidden ?? "")} app:after:bg-stroke app:after:absolute app:after:right-0 app:after:bottom-0 app:after:left-2.5 app:after:h-px`}
      data-lead={lead.session}
    >
      <TaskRowMenu id={lead.session} name={lead.task} workers={workers.length}>
        {/* Its menu open: the row stays lit, as under the pointer. */}
        <div className="group/row relative select-none" {...on(lead.session)}>
          <SidebarMenuButton
            className={`group-data-popup-open/row:bg-row-hover scroll-mt-5 scroll-mb-7 ${holding ? "icons:bg-selected" : ""} ${away ? "text-muted" : ""}`}
            isActive={isOpen}
            render={<Link draggable={false} {...to} />}
            size="task"
          >
            <Name
              name={lead.task}
              said={
                called?.words ||
                ((lead.own ?? lead.state) === "trouble" && lead.trouble) ||
                said(seen(lead.session))
              }
            />
            {workers.length > 0 && (
              <span
                aria-hidden
                className="icons:hidden w-5 shrink-0 md:w-[18px]"
              />
            )}
            <StateIcon
              state={called ? "needsYou" : shownState(lead)}
              why={called ? called.words : plain(why(lead))}
            />
            {placeChevron}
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
              className="app:right-[70px] right-[42px] md:right-[29px]"
              onClick={toggleWorkers}
              title={shown ? "Hide its workers" : "Show its workers"}
            >
              <Icon
                className={`size-3 transition-transform duration-150 md:size-2.5 ${shown ? "" : "-rotate-90"}`}
                name="chevron-down"
              />
            </SidebarMenuAction>
          )}
        </div>
      </TaskRowMenu>
      {/* With the sidebar's icons, leads alone: a worker shows on its lead's page. */}
      {listed.length > 0 && (
        <SidebarMenu
          aria-label={`${lead.task}'s workers`}
          className="icons:hidden gap-0"
        >
          {listed.map((worker, n) => {
            const member = lead.team?.find((m) => m.session === worker.id);
            return (
              <SidebarMenuItem key={worker.id}>
                <TaskRowMenu id={worker.id} name={nameOf(worker)}>
                  <SidebarMenuButton
                    aria-current={holder === worker.id ? "true" : undefined}
                    className="data-[status=active]:bg-selected aria-[current=true]:bg-selected scroll-mt-5 scroll-mb-7 gap-1.5 pl-0 select-none"
                    render={
                      <Link
                        draggable={false}
                        params={{ id: worker.id }}
                        to="/t/$id"
                      />
                    }
                    size="task"
                    {...on(worker.id)}
                  >
                    <Branch last={n === listed.length - 1} />
                    <Name name={nameOf(worker)} said={said(seen(worker.id))} />
                    <StateIcon
                      state={workerState(lead, member, worker)}
                      why={member && plain(why(lead, member))}
                    />
                    {placeChevron}
                  </SidebarMenuButton>
                </TaskRowMenu>
              </SidebarMenuItem>
            );
          })}
        </SidebarMenu>
      )}
    </SidebarMenuItem>
  );
});

// A machine's label folds its tasks: its name first and whole, its state beside it cut to the room left (the whole
// on hover). With the sidebar's icons, the short line alone.
function MachineLabel({
  foldKey,
  label,
  state,
  folded,
}: {
  foldKey: string;
  label: string;
  state?: string | null;
  folded: boolean;
}) {
  const fold = useCallback(() => toggleFolded(foldKey), [foldKey]);
  return (
    <SidebarGroupLabel
      className="text-ink hover:bg-hover icons:pointer-events-none mt-3 h-11 w-full gap-1.5 rounded-md font-medium transition-colors duration-150 md:h-8"
      render={<button aria-expanded={!folded} onClick={fold} type="button" />}
      title={state ? `${label} · ${state}` : undefined}
    >
      <span className="max-w-[calc(100%-18px)] shrink-0 truncate">{label}</span>
      {state ? (
        <span className="text-muted min-w-0 truncate font-normal">{state}</span>
      ) : null}
      <Icon
        className={`text-muted icons:hidden ml-auto size-3 shrink-0 transition-transform duration-150 ${folded ? "-rotate-90" : ""}`}
        name="chevron-down"
      />
    </SidebarGroupLabel>
  );
}

// A workspace in the phone's picker at the list's head: a tap shows it.
function WorkspaceItem({
  workspace: w,
  current,
  needsYou,
  pick,
}: {
  workspace: Workspace;
  current: boolean;
  needsYou: boolean;
  pick: (workspace: string) => void;
}) {
  const { id } = w;
  const choose = useCallback(() => pick(id), [pick, id]);
  return (
    <DropdownMenuItem onClick={choose}>
      <WorkspaceGlyph
        className="text-menu-icon size-4 shrink-0"
        fill="glyph"
        glyph={w.glyph}
      />
      <span className="truncate">{w.name}</span>
      {needsYou ? (
        <span
          aria-label="Needs you"
          className="bg-state-blue size-2 shrink-0 rounded-full"
          role="img"
        />
      ) : null}
      {current ? <Icon className="ml-auto" name="check" /> : null}
    </DropdownMenuItem>
  );
}

// A row's name; under it, what it says: shown on a phone, read out elsewhere (the card beside it is for the eye).
function Name({ name, said: saying }: { name: string; said: string }) {
  return (
    <span className="icons:sr-only flex min-w-0 flex-1 flex-col">
      <span className="truncate" data-name>
        {plain(name)}
      </span>
      <span className="text-muted truncate text-[13px] md:sr-only">
        {plain(saying)}
      </span>
    </span>
  );
}

// The line from under the lead's title down to this worker and across to its title; it runs on past one not last.
function Branch({ last }: { last: boolean }) {
  return (
    <span aria-hidden className="relative h-full w-7 shrink-0">
      <span
        className={`bg-muted/35 absolute top-0 left-3.5 w-px ${last ? "h-1/2" : "h-full"}`}
      />
      <span className="bg-muted/35 absolute top-1/2 left-3.5 h-px w-2.5" />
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
        () => {
          if (!gone) {
            timer = setTimeout(read, 30_000);
          }
        }
      );
    read();
    return () => {
      gone = true;
      return clearTimeout(timer);
    };
  }, [ready]);
  if (!short) {
    return null;
  }
  return (
    <section
      aria-label="Memory is short"
      className="bg-well icons:hidden mx-2.5 mt-3 flex flex-col rounded-lg px-2.5 py-1.5 text-[12px]"
      title={memoryTip(short)}
    >
      <h2 className="flex h-[18px] items-center gap-1.5 font-medium">
        <Icon
          className={`size-3 ${short.critical ? "text-red" : "text-orange"}`}
          name="triangle-warning"
        />
        Memory is short
      </h2>
      {memoryLines(short).map((g) => (
        <p
          className="text-muted flex h-[18px] items-center gap-1.5 pl-[18px] text-[11px]"
          key={g.name}
          title={g.processes === 1 ? "1 process" : `${g.processes} processes`}
        >
          <span className="min-w-0 flex-1 truncate">{g.name}</span>
          <span className="shrink-0 tabular-nums">{bytes(g.memory)}</span>
        </p>
      ))}
    </section>
  );
}
