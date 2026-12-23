import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import { cn } from "cn";
import {
  type CSSProperties,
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
import { openGoTo } from "../lib/app-shell";
import { shownState } from "../lib/board";
import {
  bytes,
  type MemoryShortage,
  memoryLines,
  memoryTip,
} from "../lib/details";
import { useDrawer } from "../lib/drawer";
import { type Chord, chordKeys, keys, mac as onMac } from "../lib/keys";
import { glide } from "../lib/marquee";
import { reducedMotion } from "../lib/media";
import { awayLine, type Machine, useLeads, useSpaces } from "../lib/network";
import {
  arrange,
  arranged,
  byOrder,
  dropAt,
  leadsHere,
  makeWay,
  setMachine,
  toggleOpened,
  useView,
} from "../lib/order";
import { usePick } from "../lib/places";
import { plain } from "../lib/plain";
import { openOnPress, useOpenOnPress } from "../lib/press";
import { needsYouIn } from "../lib/rail";
import { useShape } from "../lib/shape";
import {
  glidePlan,
  leadOpens,
  why,
  workerState,
  workersCalling,
} from "../lib/sidebar";
import { taskIn } from "../lib/task-path";
import { taskHref, taskTo } from "../lib/task-url";
import {
  type BoardRow,
  joinAgain,
  linkLost,
  linkWord,
  lostLine,
  lostTip,
  nameOf,
  onAnotherLine,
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
import { Failed, TaskRowMenu } from "./task-menu";
import { TasksMenu } from "./tasks-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon, type IconName } from "./ui/icon";
import {
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuAction,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarTitle,
  sidebarGroupAction,
  useSidebar,
} from "./ui/sidebar";
import { Skeleton, useRead } from "./ui/skeleton";
import { Tooltip, TooltipContent, TooltipTrigger } from "./ui/tooltip";
import { WorkspaceGlyph, WorkspaceMark } from "./workspace-mark";
import { useWorkspaceMenu } from "./workspace-menu";

// The card beside a row the pointer rests on: out of the first load, read once the page is idle, long before a
// pointer has rested 450 ms on a row.
const peekCard = () => import("./peek");
const Peek = lazy(peekCard);
// A row's dev servers, with their poll: loaded once the list draws, off the first load.
const ServerChips = lazy(() => import("./server-chip"));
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

// The workspace shown has no task, on the machine picked if one is.
function noneIn(workspace: string, machine: string | null, others: Machine[]) {
  if (!machine) {
    return `No tasks in ${workspace} yet.`;
  }
  const on =
    machine === "here"
      ? "this machine"
      : (others.find((m) => m.key === machine)?.name ?? "that machine");
  return `No tasks on ${on} in ${workspace} yet.`;
}

// What a row says under its name on a phone: what it handed the user, else where it is, else its state. A lead in
// trouble says what went wrong first (a phone has no hover for the icon's tip).
const said = (seen: Seen | null) =>
  seen?.needs || seen?.now || (seen ? stateTitle(seen.state) : "");

export function Sidebar() {
  // Every machine's leads, one list: another machine's in its workspace here (lib/network.ts).
  // With those of machines not answered yet, kept from the last page, in their places (drawn as placeholders).
  const { leads: live, others, kept } = useLeads();
  const rows = useMemo(() => [...live, ...kept], [live, kept]);
  const tasks = useZero((s) => s.tasks);
  const workspaces = useSpaces();
  const current = useZero((s) => s.workspace);
  const read = useRead();
  const asks = useInboxCount();
  // On which machine, the Tasks menu's pick, and what's opened. Shared with a task's top bar, which steps through the
  // same list (lib/order.ts).
  const { opened, machine } = useView();
  // The task open: a worker's lead shows its workers while it is, without opening the lead for good.
  const open = useRouterState({
    select: (s) => taskIn(s.location.pathname),
  });
  const at = open ? placeOf(tasks, open) : null;
  const shownSpace = workspaces.find((w) => w.id === current);
  const order = shownSpace?.tasks;
  const elsewhere = (row: BoardRow) => (row.workspace ?? "zero") !== current;
  // The workspace shown first, as dragged (lib/order.ts); then the others', newest first.
  const shownLeads = leadsHere(rows, current, order, machine);
  const sorted = [...shownLeads, ...rows.filter(elsewhere).sort(byOrder())];
  // A drag arranges the leads shown; narrowed to one machine, among all the workspace's as sorted (lib/order.ts
  // arranged).
  const allHere = useRef<string[]>([]);
  allHere.current = rows
    .filter((row) => !elsewhere(row))
    .sort(byOrder(order))
    .map((r) => r.session);
  const drop = useCallback(
    (ids: string[]) => arrange(current, arranged(allHere.current, ids)),
    [current]
  );
  // Only other machines have the workspace shown: zerod here keeps no order for it, so its tasks aren't dragged.
  const arrangeable = !current.startsWith("@");
  // Another machine's tasks: muted while it is away, and since or until when on their state's tip.
  const machineOf = new Map(others.map((m) => [m.key, m]));
  // With the rail (a wider screen), the workspace shown and only its tasks; a phone has no rail, and lists them all.
  const name = shownSpace?.name ?? "Zero";
  const here = sorted.filter((row) => !elsewhere(row)).length;
  const nameBone = useShape(
    "workspace",
    read || workspaces.length ? name : null,
    "A workspace"
  );
  const bones = Number(
    useShape(`tasks:${current}`, read || rows.length ? here : null, "4")
  );
  // A task opened from elsewhere (the inbox, a link, a worker's page) shows its own workspace: lib/places.
  const pick = usePick();
  const navigate = useNavigate();
  const placeOpens = useOpenOnPress();
  const { toggleSidebar } = useSidebar();
  // A phone's: a drawer over the page, open or slid out of sight.
  const drawer = useDrawer();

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
  // further than needed and clear of the list's soft ends (the rows' scroll margins). Once its row is drawn: the list
  // read (not its samples), and its workspace the one shown (another Mac's rows always are).
  const openRow = open;
  const openLead = rows.find((r) => r.session === (at?.lead ?? open));
  const rowShown = read && !!openRow && !(openLead && elsewhere(openLead));
  useEffect(() => {
    if (openRow && rowShown) {
      document
        .querySelector(
          // A lead whose link opens a worker's card: by its row.
          `nav[aria-label="Tasks"] :is(a[href="${CSS.escape(taskHref(openRow))}"], [data-lead="${CSS.escape(openRow)}"] a)`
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
      navigate(taskTo(peekId));
    }
  }, [press, navigate, peekId]);
  const leadRow = (row: BoardRow, isElsewhere: boolean) => (
    <Lead
      arrange={isElsewhere || !arrangeable ? undefined : drop}
      elsewhere={isElsewhere}
      holding={at?.lead === row.session && open !== row.session}
      hover={hover}
      isOpen={open === row.session}
      key={row.session}
      lead={row}
      mac={machineOf.get(row.device ?? "")}
      opened={opened}
      path={at?.lead === row.session ? at.path.join(" ") : ""}
      seen={seen}
      tasks={tasks}
      toggle={toggleOpened}
    />
  );

  return (
    <SideColumn
      className={`bg-sidebar border-stroke w-full shrink-0 overflow-hidden border-r motion-reduce:transition-none max-md:fixed max-md:inset-y-0 max-md:left-0 max-md:z-50 max-md:w-[260px] max-md:pt-[env(safe-area-inset-top)] max-md:transition-[translate,visibility] max-md:duration-300 max-md:ease-[cubic-bezier(0.32,0.72,0,1)] ${drawer ? "" : "max-md:invisible max-md:-translate-x-full"}`}
      label="Tasks"
    >
      {/* In the app, the list's title bar stays as the list scrolls under it, through its blur. */}
      <SidebarHeader className="app:bg-grouped/85 app:sticky app:top-0 app:z-10 app:h-[calc(64px+env(safe-area-inset-top))] app:pt-[env(safe-area-inset-top)] app:backdrop-blur-xl">
        {/* Its name once zerod has listed the workspaces, not "Zero" first; its menu: which machine's tasks show, the
          workspace's edit, a new one. Then Go to and the sidebar's fold. */}
        <Skeleton
          className="mr-auto min-w-0 max-md:hidden"
          data={read || workspaces.length ? name : null}
          label="Loading the workspace"
          sample={nameBone}
        >
          {(shown) => (
            <TitleMenu
              machine={machine}
              machines={others}
              name={shown}
              workspace={shownSpace}
            />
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
        <TopButton
          icon="magnifier"
          label="Go to"
          onClick={openGoTo}
          shortcut={chord(keys.goTo.chord)}
        />
        <TopButton
          flip
          icon="sidebar-right"
          label="Hide the sidebar"
          onClick={toggleSidebar}
          shortcut={chord(keys.sidebar.chord)}
        />
      </SidebarHeader>
      <SidebarGroup className="app:px-4">
        {/* In the app, an iOS inset group. */}
        <SidebarMenu
          className="app:bg-cell app:gap-0 app:overflow-hidden app:rounded-[10px]"
          onPointerDown={placeOpens}
        >
          {/* On a phone New task is the pill at the list's foot. */}
          <SidebarMenuItem className="max-md:hidden">
            <SidebarMenuButton
              className="md:data-[status=active]:bg-selected md:group-has-[[data-home]]/app:bg-selected data-[status=active]:bg-transparent"
              render={<Link to="/new" />}
              tooltip="New task"
            >
              <Icon
                className="size-[17px] md:mx-px md:size-[18px]"
                name="compose"
              />
              New task
            </SidebarMenuButton>
          </SidebarMenuItem>
          {/* On a phone, which has no rail: the Inbox among the places. */}
          <Place
            className="max-md:order-first md:hidden"
            icon="inbox"
            label="Inbox"
            tip={false}
            to="/inbox"
          >
            {asks > 0 && (
              <SidebarMenuBadge className="app:right-10 app:text-[17px]">
                {asks}
              </SidebarMenuBadge>
            )}
          </Place>
          <Place icon="bookmark" label="Later" to="/later" />
          {/* Every workspace's, in the rail; on a phone, which has none, among the places. */}
          <Place
            className="md:hidden"
            icon="note-3"
            label="Scratchpads"
            tip={false}
            to="/pads"
          />
          <Place
            className="md:hidden"
            icon="repeat"
            label="Loops"
            tip={false}
            to="/loops"
          />
          {/* In the app, Settings among the places (no foot button for it there). */}
          <Place
            className="app:block hidden"
            icon="gear"
            label="Settings"
            tip={false}
            to="/settings"
          />
        </SidebarMenu>
      </SidebarGroup>
      <MemoryNotice />
      {/* The heading scrolls away with its rows, as the Mac's; the list is soft at both ends (styles.css). */}
      <div
        className="fades fades-always app:flex-none app:overflow-visible app:[mask-image:none] flex min-h-0 flex-1 flex-col overflow-y-auto"
        ref={fades}
      >
        <SidebarGroup className="icons:my-1 mt-3.5 mb-0.5 shrink-0 md:my-0">
          <SidebarGroupLabel>Tasks</SidebarGroupLabel>
          {/* The tasks it lists: the workspace shown, picked in the rail or, on a phone, at the list's head. */}
          <TasksMenu
            className={cn(
              sidebarGroupAction,
              "data-popup-open:bg-hover data-popup-open:text-ink md:text-faint before:-inset-2 max-md:before:-inset-3 md:top-3 md:right-2.5 md:size-6 md:rounded-full"
            )}
            machine={machine}
            machines={others}
            rows={shownLeads.filter((row) => !row.device)}
            setMachine={setMachine}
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
                  className="relative px-2.5 pb-9 max-md:pb-[calc(84px+env(safe-area-inset-bottom))] md:px-1.5"
                  ref={glided}
                >
                  {list.map((lead) => leadRow(lead, elsewhere(lead)))}
                  {read && !rows.length && (
                    <li className="text-muted icons:hidden flex h-11 items-center px-2.5 text-[15px] md:h-[30px] md:text-[13px]">
                      No tasks yet
                    </li>
                  )}
                  {read && sorted.length > 0 && !here && (
                    <li className="text-muted icons:hidden px-2.5 py-2 text-sm">
                      {noneIn(name, machine, others)}
                    </li>
                  )}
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
            to="/settings/agents"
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

// The top bar's name (a wider screen): the workspace shown with ⌄, its menu which machine's tasks the list shows (when
// there are others), Edit workspace (not one only another machine has) and New workspace.
function TitleMenu({
  name,
  workspace,
  machine,
  machines,
}: {
  name: string;
  workspace?: Workspace;
  machine: string | null;
  machines: Machine[];
}) {
  const [failed, setFailed] = useState<string | null>(null);
  const menu = useWorkspaceMenu(setFailed);
  const choices: [string | null, string][] = [
    [null, "All machines"],
    ["here", "This machine"],
    ...machines.map((m): [string, string] => [m.key, m.name]),
  ];
  if (machine && !choices.some(([key]) => key === machine)) {
    choices.push([machine, "The other machine"]);
  }
  const picking = choices.length > 3 || Boolean(machine);
  const editable = !!workspace && !workspace.id.startsWith("@");
  const { edit: editIt } = menu;
  const edit = useCallback(
    () => workspace && editIt(workspace),
    [editIt, workspace]
  );
  const clear = useCallback(() => setFailed(null), []);
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label={`Workspace: ${name}`}
          className="hover:bg-hover data-popup-open:bg-hover -ml-2 flex h-9 min-w-0 items-center gap-1 rounded-lg px-2 transition-colors duration-150"
        >
          <SidebarTitle>{name}</SidebarTitle>
          <Icon className="text-faint size-3 shrink-0" name="chevron-down" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="max-h-[60dvh] w-60">
          {picking
            ? choices.map(([key, label]) => (
                <MachineChoice
                  current={machine === key}
                  key={key ?? "all"}
                  label={label}
                  machine={key}
                />
              ))
            : null}
          {picking ? <DropdownMenuSeparator /> : null}
          {editable ? (
            <DropdownMenuItem onClick={edit}>
              <Icon name="pen" />
              Edit workspace
            </DropdownMenuItem>
          ) : null}
          <DropdownMenuItem render={<Link to="/workspaces/new" />}>
            <Icon name="plus" />
            New workspace
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {menu.dialogs}
      <Failed onClose={clear} said={failed} />
    </>
  );
}

// One machine in the title menu: the list shows its tasks alone (null: every machine's).
function MachineChoice({
  machine,
  label,
  current,
}: {
  machine: string | null;
  label: string;
  current: boolean;
}) {
  const pick = useCallback(() => setMachine(machine), [machine]);
  return (
    <DropdownMenuItem data-current={current || undefined} onClick={pick}>
      <Icon name="monitor" />
      <span className="truncate">{label}</span>
      {current ? <Icon className="ml-auto" name="check" /> : null}
    </DropdownMenuItem>
  );
}

const chord = (c: Chord) => chordKeys(c).join(onMac ? "" : "+");

// A 36 px round button at the top bar's end (Go to, the sidebar's fold), its name and key on hover.
function TopButton({
  icon,
  label,
  shortcut,
  flip = false,
  onClick,
}: {
  icon: IconName;
  label: string;
  shortcut: string;
  flip?: boolean;
  onClick: () => void;
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        aria-label={label}
        className={`text-muted hover:bg-hover hover:text-ink flex size-9 shrink-0 items-center justify-center rounded-full transition-colors duration-150 max-md:hidden ${flip ? "-scale-x-100" : ""}`}
        onClick={onClick}
        type="button"
      >
        <Icon className="size-5" name={icon} />
      </TooltipTrigger>
      <TooltipContent shortcut={shortcut} side="bottom">
        {label}
      </TooltipContent>
    </Tooltip>
  );
}

// The root list's places in the iPhone app: iOS rows in an inset group, the line between them starting past the icon,
// a chevron where a row opens a page.
const placeLook =
  "data-[status=active]:bg-selected max-md:h-[52px] max-md:gap-3.5 max-md:text-xl max-md:font-semibold app:h-11 app:gap-3 app:rounded-none app:px-3.5 app:text-[17px] app:font-normal";
const placeIcon = "max-md:size-6 md:mx-px md:size-[18px] app:size-[22px]";
const placeItem =
  "app:after:absolute app:after:right-0 app:after:bottom-0 app:after:left-[50px] app:after:h-px app:after:bg-stroke app:last:after:hidden";
const placeChevron = (
  <span className="app:flex ml-auto hidden shrink-0">
    <Icon className="text-faint size-4" name="chevron-right" />
  </span>
);

// One of the places at the sidebar's head: its icon, its name, the app's chevron; `children` after it (a badge).
// `tip`: its name on hover when the sidebar is its icons alone (Inbox and Settings are never there then).
function Place({
  to,
  icon,
  label,
  tip = true,
  className,
  children,
}: {
  to: "/inbox" | "/later" | "/pads" | "/loops" | "/settings";
  icon: IconName;
  label: string;
  tip?: boolean;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <SidebarMenuItem
      className={className ? `${className} ${placeItem}` : placeItem}
    >
      <SidebarMenuButton
        className={placeLook}
        render={<Link to={to} />}
        tooltip={tip ? label : undefined}
      >
        <Icon className={placeIcon} name={icon} />
        {label}
        {placeChevron}
      </SidebarMenuButton>
      {children}
    </SidebarMenuItem>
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
// takes the slot it is over: the workspace's order is then as arranged (the Mac's `reorder`). The
// task still opens on the press, as the Mac's. A mouse or a pen only: a finger scrolls the list.
function dragLead(e: PointerEvent<HTMLElement>, drop: (ids: string[]) => void) {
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
          l.style.transition = reducedMotion()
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
    drop(ids);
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
  if (reducedMotion()) {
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

export function LinkLine() {
  const word = useZero(linkWord);
  const lost = useZero(linkLost);
  const join = useZero(joinAgain);
  // The relay's daily limit: its own words in Can't reach's place, cut to the line, whole on hover.
  const limited = useZero(lostLine);
  const lostWhole = useZero(lostTip);
  // Its short line keeps its width: the workspace's name gives way, not the word.
  const damaged = useZero((s) => !!s.damaged);
  // On another linked machine while the page's own is away (failover).
  const onAnother = useZero(onAnotherLine);
  if (!lost) {
    const shown = word ?? onAnother;
    return shown ? (
      <span
        className="text-muted icons:hidden ml-auto shrink-0 text-[13px] whitespace-nowrap"
        role="status"
      >
        {shown}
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
  "pointer-events-auto flex h-[52px] items-center rounded-full shadow-lg duration-150";

// A lead and, shown, its workers, a row each on a branch from under its title, with no gap between them: the branch
// runs unbroken. A worker's own workers the same, one step further in.
interface Hover {
  enter: (e: PointerEvent<HTMLElement>, id: string) => void;
  focus: (e: FocusEvent<HTMLElement>, id: string) => void;
  leave: () => void;
  press: () => void;
}

// Memoized: the list's rows draw again only when their own props change (not as a card comes and goes).
const Lead = memo(function LeadRow({
  arrange: drop,
  lead,
  elsewhere,
  mac,
  tasks,
  opened,
  path,
  holding,
  isOpen,
  toggle,
  hover,
  seen,
}: {
  // A drag let go: the leads shown, as now arranged. The leads in the workspace shown alone.
  arrange?: (ids: string[]) => void;
  lead: BoardRow;
  elsewhere: boolean;
  // Another machine's: muted while it is away, as last seen; away or paused, since or until when on its state's tip.
  mac?: Machine;
  tasks: Summary[];
  // The tasks whose workers are unfolded: the user's own choice, never forced by a worker being open.
  opened: ReadonlySet<string>;
  // The worker rows from it down to the open task, space-separated: folded, they still show (alone) until the user
  // leaves it.
  path: string;
  // One of its workers is open: with the sidebar's icons (workers hidden), the lead shows it.
  holding: boolean;
  // Its own page open: lit, as its link may open a worker's card instead.
  isOpen: boolean;
  toggle: (lead: string) => void;
  hover: Hover;
  seen: (id: string) => Seen | null;
}) {
  const navigate = useNavigate();
  // Kept from the last page, its machine not answered yet: a placeholder in its place and at its height, not opened.
  if (mac?.waiting) {
    return (
      <SidebarMenuItem
        aria-disabled
        className={`${elsewhere ? "hidden" : ""} app:after:bg-stroke app:after:absolute app:after:right-0 app:after:bottom-0 app:after:left-2.5 app:after:h-px pointer-events-none`}
        data-lead={lead.session}
      >
        <Skeleton data={null} label={`Waiting for ${mac.name}`} sample={lead}>
          {(kept) => (
            <SidebarMenuButton render={<div />} size="task">
              <Name name={kept.task} said="" />
              <StateIcon state={shownState(kept)} />
            </SidebarMenuButton>
          )}
        </Skeleton>
      </SidebarMenuItem>
    );
  }
  const away = !!mac?.away;
  const offline = mac ? awayLine(mac) : null;
  const workers = workersOf(tasks, lead.session);
  const shown = opened.has(lead.session);
  // A card waiting under it, at any depth: the row needs the user, and opens that card (the oldest) directly.
  const { called, to } = leadOpens(lead, tasks);
  const { session } = lead;
  const on = (id: string) => ({
    onPointerEnter: (e: PointerEvent<HTMLElement>) => hover.enter(e, id),
    onPointerLeave: hover.leave,
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      hover.press();
      if (drop && id === session) {
        dragLead(e, drop);
      }
      // A task opens on the press (lib/press.ts), where its link goes: a lead with a card waiting under it opens
      // that card.
      openOnPress(e, navigate);
    },
    onFocus: (e: FocusEvent<HTMLElement>) => hover.focus(e, id),
    onBlur: hover.leave,
  });
  return (
    <SidebarMenuItem
      className={`${elsewhere ? "hidden" : ""} app:after:bg-stroke app:after:absolute app:after:right-0 app:after:bottom-0 app:after:left-2.5 app:after:h-px`}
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
                offline ||
                ((lead.own ?? lead.state) === "trouble" && lead.trouble) ||
                said(seen(lead.session))
              }
            />
            {workers.length > 0 && chevronRoom}
            <StateIcon
              state={called ? "needsYou" : shownState(lead)}
              why={called ? called.words : (offline ?? plain(why(lead)))}
            />
            {placeChevron}
          </SidebarMenuButton>
          {workers.length > 0 && (
            // In its room before the state, outside the row's link so its click is its own.
            <WorkersChevron
              id={session}
              name={lead.task}
              shown={shown}
              toggle={toggle}
            />
          )}
        </div>
      </TaskRowMenu>
      <Servers
        className="pl-2.5"
        machine={mac?.name}
        tasks={shown ? [session] : [session, ...within(tasks, session)]}
      />
      {/* With the sidebar's icons, leads alone: a worker shows on its lead's page. */}
      <Workers
        hover={on}
        lead={lead}
        machine={mac?.name}
        name={lead.task}
        opened={opened}
        parent={session}
        path={path}
        rails={[]}
        seen={seen}
        tasks={tasks}
        toggle={toggle}
      />
    </SidebarMenuItem>
  );
});

// A task's workers shown under it, a row each on its branch; one with workers of its own opens them under it, one
// step further in, its chevron as a lead's. Folded, only the one on the way to the open task. `rails`: for each worker
// above, whether its branch runs on past these rows.
function Workers({
  lead,
  parent,
  name,
  tasks,
  opened,
  path,
  rails,
  toggle,
  hover: on,
  seen,
  machine,
}: {
  lead: BoardRow;
  // The lead's machine, when another's: on its servers' chips.
  machine?: string;
  parent: string;
  name: string;
  tasks: Summary[];
  opened: ReadonlySet<string>;
  path: string;
  rails: { id: string; on: boolean }[];
  toggle: (task: string) => void;
  hover: (id: string) => object;
  seen: (id: string) => Seen | null;
}) {
  const all = opened.has(parent);
  const way = path.split(" ");
  const listed = workersOf(tasks, parent).filter(
    (w) => all || way.includes(w.id)
  );
  if (!listed.length || rails.length > 20) {
    return null;
  }
  return (
    <SidebarMenu
      aria-label={`${name}'s workers`}
      className="icons:hidden gap-0"
    >
      {listed.map((worker, n) => {
        const member = lead.team?.find((m) => m.session === worker.id);
        const own = workersOf(tasks, worker.id).length;
        const shown = opened.has(worker.id);
        const last = n === listed.length - 1;
        const named = nameOf(worker);
        return (
          <SidebarMenuItem key={worker.id}>
            <TaskRowMenu id={worker.id} name={named} workers={own}>
              <div className="group/row relative select-none">
                <SidebarMenuButton
                  className="data-[status=active]:bg-selected scroll-mt-5 scroll-mb-7 gap-1.5 pl-0 select-none md:pl-1"
                  render={<Link draggable={false} {...taskTo(worker.id)} />}
                  size="task"
                  {...on(worker.id)}
                >
                  <Branch last={last} rails={rails} />
                  <Name name={named} said={said(seen(worker.id))} />
                  {own > 0 && chevronRoom}
                  <StateIcon
                    state={workerState(lead, member, worker)}
                    why={member && plain(why(lead, member))}
                  />
                  {placeChevron}
                </SidebarMenuButton>
                {own > 0 && (
                  <WorkersChevron
                    id={worker.id}
                    name={named}
                    shown={shown}
                    toggle={toggle}
                  />
                )}
              </div>
            </TaskRowMenu>
            {all ? (
              <Servers
                className="pl-[calc(var(--steps)*40px)] md:pl-[calc(4px+var(--steps)*34px)]"
                machine={machine}
                steps={rails.length + 1}
                tasks={
                  shown ? [worker.id] : [worker.id, ...within(tasks, worker.id)]
                }
              />
            ) : null}
            <Workers
              hover={on}
              lead={lead}
              machine={machine}
              name={named}
              opened={opened}
              parent={worker.id}
              path={path}
              rails={[...rails, { id: worker.id, on: !last }]}
              seen={seen}
              tasks={tasks}
              toggle={toggle}
            />
          </SidebarMenuItem>
        );
      })}
    </SidebarMenu>
  );
}

// A task's workers at every depth: a folded row's servers include theirs.
const within = (tasks: Summary[], id: string): string[] =>
  workersOf(tasks, id).flatMap((w) => [w.id, ...within(tasks, w.id)]);

// A row's servers under its title, outside its link and its press (a chip's link opens a page of its own). Nothing,
// and no room, while it runs none.
function Servers({
  className,
  machine,
  steps,
  tasks,
}: {
  className: string;
  machine?: string;
  steps?: number;
  tasks: string[];
}) {
  return (
    <div
      className={`${className} icons:hidden pr-2 pb-1.5 empty:hidden`}
      style={steps ? ({ "--steps": steps } as CSSProperties) : undefined}
    >
      <Suspense fallback={null}>
        <ServerChips machine={machine} tasks={tasks} />
      </Suspense>
    </div>
  );
}

// A worker's chevron for its own workers, as a lead's.
function WorkersChevron({
  id,
  name,
  shown,
  toggle,
}: {
  id: string;
  name: string;
  shown: boolean;
  toggle: (task: string) => void;
}) {
  const flip = useCallback(() => toggle(id), [toggle, id]);
  return (
    <SidebarMenuAction
      aria-expanded={shown}
      aria-label={shown ? `Hide ${name}'s workers` : `Show ${name}'s workers`}
      className="app:right-[70px] right-[42px] md:right-[29px]"
      onClick={flip}
      title={shown ? "Hide its workers" : "Show its workers"}
    >
      <Icon
        className={`size-3 transition-transform duration-150 md:size-2.5 ${shown ? "" : "-rotate-90"}`}
        name="chevron-down"
      />
    </SidebarMenuAction>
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
function Branch({
  last,
  rails = [],
}: {
  last: boolean;
  rails?: { id: string; on: boolean }[];
}) {
  return (
    <>
      {/* A step above: its line runs on while that worker has more rows below. */}
      {rails.map((r) => (
        <span aria-hidden className={step} key={r.id}>
          {r.on ? <span className={`${line} h-full`} /> : null}
        </span>
      ))}
      <span aria-hidden className={step}>
        <span className={`${line} ${last ? "h-1/2" : "h-full"}`} />
        <span className="bg-muted/35 absolute top-1/2 left-3.5 h-px w-2.5 md:hidden" />
      </span>
    </>
  );
}
const step = "relative h-full w-7 shrink-0";
// A wider screen indents a worker without its lines, as the redesign has it.
const line = "bg-muted/35 absolute top-0 left-3.5 w-px md:hidden";
// Room for a chevron before a row's state, outside its link.
const chevronRoom = (
  <span aria-hidden className="icons:hidden w-5 shrink-0 md:w-[18px]" />
);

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
