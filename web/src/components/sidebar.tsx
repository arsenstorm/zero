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
import { flushSync } from "react-dom";
import { openGoTo } from "../lib/app-shell";
import { shownState } from "../lib/board";
import {
  bytes,
  type MemoryShortage,
  memoryLines,
  memoryTip,
} from "../lib/details";
import { closeDrawer, useDrawer } from "../lib/drawer";
import { type Chord, chordKeys, keys, mac as onMac } from "../lib/keys";
import { glide } from "../lib/marquee";
import { reducedMotion } from "../lib/media";
import { awayLine, type Machine, useLeads, useSpaces } from "../lib/network";
import {
  arrange,
  arranged,
  byOrder,
  dropAt,
  heldIn,
  leadsHere,
  makeWay,
  setMachine,
  toggleOpened,
  useView,
} from "../lib/order";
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
import { useNarrow } from "../lib/stack";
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
import { AccountRow } from "./account-row";
import { fades } from "./fades";
import type { Seen } from "./peek";
import { SideColumn } from "./side-column";
import { StateIcon } from "./state-icon";
import { Failed, TaskRowMenu } from "./task-menu";
import { TasksMenu } from "./tasks-menu";
import { RowMenu } from "./ui/context-menu";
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
import { WorkspaceMark } from "./workspace-mark";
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

// A phone's drawer (lib/drawer.ts) and its workspace section open: the one shown until another is tapped, "" none.
// Opened in place, as ChatGPT's projects: the page under it stays. Back to the one shown as the drawer closes.
function useSection(current: string, workspaces: Workspace[]) {
  const narrow = useNarrow();
  const drawer = useDrawer();
  const [section, setSection] = useState<string | null>(null);
  useEffect(() => {
    if (!drawer) {
      setSection(null);
    }
  }, [drawer]);
  const space = narrow ? (section ?? current) : current;
  const toggleSection = useCallback(
    (id: string) => setSection(id === space ? "" : id),
    [space]
  );
  // The rows down to the open one, and after it ("" none open: all after); none on a wider screen.
  const openAt = workspaces.findIndex((w) => w.id === space);
  const [above, below] = narrow
    ? [workspaces.slice(0, openAt + 1), workspaces.slice(openAt + 1)]
    : [[], []];
  return { narrow, drawer, space, toggleSection, above, below };
}

export function Sidebar() {
  // Every machine's leads, one list: another machine's in its workspace here (lib/network.ts).
  // With those of machines not answered yet, kept from the last page, in their places (drawn as placeholders).
  const { leads: live, others, kept } = useLeads();
  const rows = useMemo(() => [...live, ...kept], [live, kept]);
  const tasks = useZero((s) => s.tasks);
  const workspaces = useSpaces();
  const current = useZero((s) => s.workspace);
  const { narrow, drawer, space, toggleSection, above, below } = useSection(
    current,
    workspaces
  );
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
  const shownSpace = workspaces.find((w) => w.id === space);
  const order = shownSpace?.tasks;
  const elsewhere = (row: BoardRow) => (row.workspace ?? "zero") !== space;
  // The workspace shown first, as dragged (lib/order.ts); then the others', newest first.
  const shownLeads = leadsHere(rows, space, order, machine);
  const sorted = [...shownLeads, ...rows.filter(elsewhere).sort(byOrder())];
  // A drag arranges the leads shown; narrowed to one machine, among all the workspace's as sorted (lib/order.ts
  // arranged).
  const allHere = useRef<string[]>([]);
  allHere.current = rows
    .filter((row) => !elsewhere(row))
    .sort(byOrder(order))
    .map((r) => r.session);
  const drop = useCallback(
    (ids: string[]) => arrange(space, arranged(allHere.current, ids)),
    [space]
  );
  const dropWorkers = useCallback(
    (ids: string[]) => arrange(space, ids),
    [space]
  );
  // Only other machines have the workspace shown: zerod here keeps no order for it, so its tasks aren't dragged.
  const arrangeable = !space.startsWith("@");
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
    useShape(`tasks:${space}`, read || rows.length ? here : null, "4")
  );
  // A task opened from elsewhere (the inbox, a link, a worker's page) shows its own workspace: lib/places.
  const [failed, setFailed] = useState<string | null>(null);
  const clearFailed = useCallback(() => setFailed(null), []);
  const spaceMenu = useWorkspaceMenu(setFailed);
  const navigate = useNavigate();
  const placeOpens = useOpenOnPress();
  const { toggleSidebar } = useSidebar();
  // The fold closes a phone's drawer; its list is the workspaces' sections there.
  const fold = narrow
    ? { label: "Close the sidebar", run: closeDrawer, list: "Workspaces" }
    : { label: "Hide the sidebar", run: toggleSidebar, list: "Tasks" };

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
      arrangeWorkers={isElsewhere || !arrangeable ? undefined : dropWorkers}
      elsewhere={isElsewhere}
      holding={at?.lead === row.session && open !== row.session}
      hover={hover}
      isOpen={open === row.session}
      key={row.session}
      lead={row}
      mac={machineOf.get(row.device ?? "")}
      opened={opened}
      order={isElsewhere ? undefined : order}
      path={at?.lead === row.session ? at.path.join(" ") : ""}
      seen={seen}
      tasks={tasks}
      toggle={toggleOpened}
    />
  );

  return (
    <SideColumn
      className={`bg-sidebar border-stroke w-full shrink-0 overflow-hidden border-r motion-reduce:transition-none max-md:fixed max-md:inset-y-0 max-md:left-0 max-md:z-50 max-md:w-[260px] max-md:pt-[env(safe-area-inset-top)] max-md:transition-[translate,visibility] max-md:duration-300 max-md:ease-[cubic-bezier(0.32,0.72,0,1)] ${drawer ? "" : "max-md:invisible max-md:-translate-x-full"}`}
      // A phone's drawer: the account and Settings at its foot (a wider screen has them in the rail).
      foot={<AccountRow machines={others.length + 1} />}
      label="Tasks"
    >
      <SidebarHeader>
        {/* Its name once zerod has listed the workspaces, not "Zero" first; its menu: which machine's tasks show, the
          workspace's edit, a new one. A phone's drawer: "Zero", its workspaces being its sections. Then Go to and the
          sidebar's fold (the drawer's close). */}
        <Skeleton
          className="mr-auto min-w-0"
          data={read || workspaces.length ? name : null}
          label="Loading the workspace"
          sample={nameBone}
        >
          {(shown) => (
            <TitleMenu
              machine={machine}
              machines={others}
              name={shown}
              phone={narrow}
              workspace={shownSpace}
            />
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
          label={fold.label}
          onClick={fold.run}
          shortcut={chord(keys.sidebar.chord)}
        />
      </SidebarHeader>
      <SidebarGroup>
        <SidebarMenu onPointerDown={placeOpens}>
          <SidebarMenuItem>
            <SidebarMenuButton
              className="data-[status=active]:bg-selected group-has-[[data-home]]/app:bg-selected"
              render={<Link to="/new" />}
              tooltip="New task"
            >
              <Icon className={placeIcon} name="compose" />
              New task
            </SidebarMenuButton>
          </SidebarMenuItem>
          {/* The Inbox, Loops and Scratchpads (every workspace's) are in the rail; a phone, which has none, lists them. */}
          <Place
            className="md:hidden"
            icon="inbox"
            label="Inbox"
            tip={false}
            to="/inbox"
          >
            {asks > 0 && <SidebarMenuBadge>{asks}</SidebarMenuBadge>}
          </Place>
          <Place icon="bookmark" label="Later" to="/later" />
          <Place
            className="md:hidden"
            icon="repeat"
            label="Loops"
            tip={false}
            to="/loops"
          />
          <Place
            className="md:hidden"
            icon="note-3"
            label="Scratchpads"
            tip={false}
            to="/pads"
          />
        </SidebarMenu>
      </SidebarGroup>
      <MemoryNotice />
      {/* The heading scrolls away with its rows, as the Mac's; the list is soft at both ends (styles.css). */}
      <div
        className="fades fades-always flex min-h-0 flex-1 flex-col overflow-y-auto"
        ref={fades}
      >
        <SidebarGroup className="icons:my-1 shrink-0">
          <SidebarGroupLabel>{fold.list}</SidebarGroupLabel>
          {/* The tasks it lists: the workspace shown, picked in the rail or, on a phone, opened as a section. */}
          <TasksMenu
            className={cn(
              sidebarGroupAction,
              "data-popup-open:bg-hover data-popup-open:text-ink top-3 right-3 size-6 rounded-md before:-inset-2 md:right-2.5"
            )}
            rows={shownLeads.filter((row) => !row.device)}
          />
        </SidebarGroup>
        {/* A phone's drawer: the workspaces as sections, the open one's tasks under it. */}
        <WorkspaceRows
          open={space}
          rows={rows}
          spaceMenu={spaceMenu.items}
          toggle={toggleSection}
          workspaces={above}
        />
        {space ? (
          <Skeleton
            className="shrink-0"
            data={read || rows.length ? sorted : null}
            label="Loading the tasks"
            sample={sampleIn(space, bones)}
          >
            {(list) => (
              <Gliding space={space}>
                {(glided) => (
                  <SidebarMenu
                    aria-label="Tasks"
                    className="relative px-1.5 max-md:pl-[34px] md:pb-9"
                    ref={glided}
                  >
                    {list.map((lead) => leadRow(lead, elsewhere(lead)))}
                    {read && !rows.length && (
                      <li className="text-faint icons:hidden flex h-[30px] items-center px-2.5 text-[13px]">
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
        ) : null}
        <WorkspaceRows
          open={space}
          rows={rows}
          spaceMenu={spaceMenu.items}
          toggle={toggleSection}
          workspaces={below}
        />
      </div>
      {spaceMenu.dialogs}
      <Failed onClose={clearFailed} said={failed} />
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
  name: shown,
  workspace: shownSpace,
  machine,
  machines,
  phone,
}: {
  name: string;
  workspace?: Workspace;
  machine: string | null;
  machines: Machine[];
  // A phone's drawer: "Zero", its workspaces being the drawer's sections (each with its own menu).
  phone: boolean;
}) {
  const name = phone ? "Zero" : shown;
  const workspace = phone ? undefined : shownSpace;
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
          className="hover:bg-hover data-popup-open:bg-hover -ml-2 flex h-9 min-w-0 items-center gap-1 rounded-lg px-2"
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

// A button at the top bar's end (Go to, the sidebar's fold), its name and key on hover: as wide a fill as a row's is
// from the edge, so its icon is over the rows' states.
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
        className={`text-muted hover:bg-hover hover:text-ink flex size-9 shrink-0 items-center justify-center rounded-lg md:size-8 ${flip ? "-scale-x-100" : ""}`}
        onClick={onClick}
        type="button"
      >
        <Icon className="size-[18px]" name={icon} />
      </TooltipTrigger>
      <TooltipContent shortcut={shortcut} side="bottom">
        {label}
      </TooltipContent>
    </Tooltip>
  );
}

const placeIcon = "text-muted mx-px size-[18px]";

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
    <SidebarMenuItem className={className}>
      <SidebarMenuButton
        className="data-[status=active]:bg-selected"
        render={<Link to={to} />}
        tooltip={tip ? label : undefined}
      >
        <Icon className={placeIcon} name={icon} />
        {label}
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

const rowId = (row: HTMLElement) =>
  row.dataset.worker ?? row.dataset.lead ?? "";

// A press on a lead, or on a worker, that moves 4 px drags it with its workers; the rows beside it (the other leads, or
// the same task's other workers) make way by its height, and let go it takes the slot it is over: `drop` is given them
// as arranged (the Mac's `reorder`). The task still opens on the press, as the Mac's. A mouse or a pen only: a finger
// scrolls the list.
function dragRow(e: PointerEvent<HTMLElement>, drop: (ids: string[]) => void) {
  const row = e.currentTarget.closest<HTMLElement>(
    "li[data-worker], li[data-lead]"
  );
  const list = row?.parentElement;
  if (
    !(row && list) ||
    e.pointerType === "touch" ||
    e.button !== 0 ||
    !(e.target as HTMLElement).closest("a")
  ) {
    return;
  }
  const from = e.clientY;
  let rows: HTMLElement[] = [];
  let heights: number[] = [];
  let y = 0;
  const at = () => rows.indexOf(row);
  const move = (m: globalThis.PointerEvent) => {
    y = m.clientY - from;
    if (!rows.length) {
      if (Math.abs(y) < 4) {
        return;
      }
      row.setPointerCapture(m.pointerId);
      rows = [
        ...list.querySelectorAll<HTMLElement>(
          ":scope > :is(li[data-worker], li[data-lead])"
        ),
      ].filter((l) => l.offsetParent);
      // A row's slot: to the next one's top (the gap between included), the last its own height and the gap.
      heights = rows.map((l, i) =>
        i + 1 < rows.length
          ? rows[i + 1].offsetTop - l.offsetTop
          : l.offsetHeight +
            (Number.parseFloat(getComputedStyle(list).rowGap) || 0)
      );
      Object.assign(row.style, {
        position: "relative",
        zIndex: "10",
        background: "var(--color-sidebar)",
        borderRadius: "8px",
      });
      for (const l of rows) {
        if (l !== row) {
          l.style.transition = reducedMotion()
            ? ""
            : "transform 200ms cubic-bezier(0.2, 0.9, 0.3, 1)";
        }
      }
    }
    if (row.dataset.worker) {
      y = heldIn(heights, at(), y);
    }
    const to = dropAt(heights, at(), y);
    row.style.transform = `translateY(${y}px)`;
    rows.forEach((l, i) => {
      if (l !== row) {
        l.style.transform = `translateY(${makeWay(i, at(), to, heights[at()])}px)`;
      }
    });
  };
  const end = (u: globalThis.PointerEvent) => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", end);
    removeEventListener("pointercancel", end);
    if (!rows.length) {
      return;
    }
    const was = at();
    const to = u.type === "pointerup" ? dropAt(heights, was, y) : was;
    const top = row.offsetTop + y;
    for (const l of rows) {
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
    const ids = rows.map(rowId);
    ids.splice(to, 0, ...ids.splice(was, 1));
    if (row.dataset.worker) {
      // Drawn in its new place at once, to settle there from where it was let go (useGlide has only the leads).
      flushSync(() => drop(ids));
      row.animate(
        [
          { transform: `translateY(${top - row.offsetTop}px)` },
          { transform: "none" },
        ],
        settle
      );
      return;
    }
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
  arrangeWorkers,
  lead,
  elsewhere,
  mac,
  tasks,
  opened,
  order,
  path,
  holding,
  isOpen,
  toggle,
  hover,
  seen,
}: {
  // A drag let go: the leads shown, as now arranged. The leads in the workspace shown alone.
  arrange?: (ids: string[]) => void;
  // The same for one task's workers.
  arrangeWorkers?: (ids: string[]) => void;
  lead: BoardRow;
  elsewhere: boolean;
  // Another machine's: muted while it is away, as last seen; away or paused, since or until when on its state's tip.
  mac?: Machine;
  tasks: Summary[];
  // The tasks whose workers are unfolded: the user's own choice, never forced by a worker being open.
  opened: ReadonlySet<string>;
  // The workspace's tasks as dragged.
  order?: string[];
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
        className={`${elsewhere ? "hidden" : ""} pointer-events-none`}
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
  // `letGo`: what a drag of the row arranges; none where it can't be dragged.
  const on = (id: string, letGo?: (ids: string[]) => void) => ({
    onPointerEnter: (e: PointerEvent<HTMLElement>) => hover.enter(e, id),
    onPointerLeave: hover.leave,
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      hover.press();
      if (letGo) {
        dragRow(e, letGo);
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
      className={elsewhere ? "hidden" : undefined}
      data-lead={lead.session}
    >
      <TaskRowMenu id={lead.session} name={lead.task} workers={workers.length}>
        {/* Its menu open: the row stays lit, as under the pointer. */}
        <div className="group/row relative select-none" {...on(session, drop)}>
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
        arrange={arrangeWorkers}
        hover={on}
        lead={lead}
        machine={mac?.name}
        name={lead.task}
        opened={opened}
        order={order}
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
  arrange: drop,
  lead,
  parent,
  name,
  tasks,
  opened,
  order,
  path,
  rails,
  toggle,
  hover: on,
  seen,
  machine,
}: {
  // A drag let go: these workers, as now arranged, under the same task.
  arrange?: (ids: string[]) => void;
  lead: BoardRow;
  // The lead's machine, when another's: on its servers' chips.
  machine?: string;
  parent: string;
  name: string;
  tasks: Summary[];
  opened: ReadonlySet<string>;
  order?: string[];
  path: string;
  rails: { id: string; on: boolean }[];
  toggle: (task: string) => void;
  hover: (id: string, letGo?: (ids: string[]) => void) => object;
  seen: (id: string) => Seen | null;
}) {
  const all = opened.has(parent);
  const way = path.split(" ");
  const listed = workersOf(tasks, parent, order).filter(
    (w) => all || way.includes(w.id)
  );
  if (!listed.length || rails.length > 20) {
    return null;
  }
  return (
    <SidebarMenu
      aria-label={`${name}'s workers`}
      className="icons:hidden pt-0.5"
    >
      {listed.map((worker, n) => {
        const member = lead.team?.find((m) => m.session === worker.id);
        const own = workersOf(tasks, worker.id).length;
        const shown = opened.has(worker.id);
        const last = n === listed.length - 1;
        const named = nameOf(worker);
        return (
          <SidebarMenuItem data-worker={worker.id} key={worker.id}>
            <TaskRowMenu id={worker.id} name={named} workers={own}>
              <div className="group/row relative select-none">
                <SidebarMenuButton
                  className="data-[status=active]:bg-selected scroll-mt-5 scroll-mb-7 gap-1.5 pl-0 select-none md:pl-1"
                  render={<Link draggable={false} {...taskTo(worker.id)} />}
                  size="task"
                  {...on(worker.id, all ? drop : undefined)}
                >
                  <Branch rails={rails} />
                  <Name name={named} said={said(seen(worker.id))} />
                  {own > 0 && chevronRoom}
                  <StateIcon
                    state={workerState(lead, member, worker)}
                    why={member && plain(why(lead, member))}
                  />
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
                className="pl-[calc(var(--steps)*24px)] md:pl-[calc(4px+var(--steps)*34px)]"
                machine={machine}
                steps={rails.length + 1}
                tasks={
                  shown ? [worker.id] : [worker.id, ...within(tasks, worker.id)]
                }
              />
            ) : null}
            <Workers
              arrange={drop}
              hover={on}
              lead={lead}
              machine={machine}
              name={named}
              opened={opened}
              order={order}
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
      className="right-[29px]"
      onClick={flip}
      title={shown ? "Hide its workers" : "Show its workers"}
    >
      <Icon
        className={`size-3 transition-transform duration-150 ${shown ? "" : "-rotate-90"}`}
        name="chevron-down"
      />
    </SidebarMenuAction>
  );
}

// A phone's drawer: the workspaces as its sections (variant A), a row each: its mark, a dot when it needs you, and its
// name. A tap opens it in place, or closes it; a long press (a right-click), its menu: Edit, Move, Delete. Another
// machine's has none: it's edited there.
function WorkspaceRows({
  workspaces,
  open,
  rows,
  toggle,
  spaceMenu,
}: {
  workspaces: Workspace[];
  open: string;
  rows: BoardRow[];
  toggle: (id: string) => void;
  spaceMenu: (w: Workspace) => ReactNode;
}) {
  if (!workspaces.length) {
    return null;
  }
  return (
    <SidebarMenu aria-label="Workspaces" className="shrink-0 px-1.5">
      {workspaces.map((w) => (
        <WorkspaceRow
          items={w.id.startsWith("@") ? null : spaceMenu(w)}
          key={w.id}
          needsYou={w.id !== open && needsYouIn(rows, w.id)}
          open={w.id === open}
          toggle={toggle}
          workspace={w}
        />
      ))}
    </SidebarMenu>
  );
}

function WorkspaceRow({
  workspace: w,
  open,
  needsYou,
  toggle,
  items,
}: {
  workspace: Workspace;
  open: boolean;
  needsYou: boolean;
  toggle: (id: string) => void;
  items: ReactNode;
}) {
  const { id } = w;
  const flip = useCallback(() => toggle(id), [toggle, id]);
  const row = (
    <SidebarMenuButton aria-expanded={open} onClick={flip}>
      {/* Its glyph in the places' icon column, its tile wider than that by 4 on each side. */}
      <span className="relative -mx-1 flex shrink-0">
        <WorkspaceMark selected={open} small workspace={w} />
        {needsYou ? (
          <span
            aria-label="Needs you"
            className="border-sidebar bg-state-blue absolute -top-[5px] -right-[5px] box-content size-2 rounded-full border-2"
            role="img"
          />
        ) : null}
      </span>
      <span className="truncate">{w.name}</span>
    </SidebarMenuButton>
  );
  if (!items) {
    return <SidebarMenuItem>{row}</SidebarMenuItem>;
  }
  return (
    <SidebarMenuItem>
      <RowMenu items={items}>{row}</RowMenu>
    </SidebarMenuItem>
  );
}

// A row's name; under it, what it says: shown on a phone, read out elsewhere (the card beside it is for the eye).
function Name({ name, said: saying }: { name: string; said: string }) {
  return (
    <span className="icons:sr-only flex min-w-0 flex-1 flex-col">
      <span className="truncate" data-name>
        {plain(name)}
      </span>
      <span className="sr-only">{plain(saying)}</span>
    </span>
  );
}

// A worker's indent: a step for each worker above it and one for its lead (the redesign draws no branch lines).
function Branch({ rails = [] }: { rails?: { id: string }[] }) {
  return (
    <>
      {[...rails, { id: "" }].map((r) => (
        <span aria-hidden className={step} key={r.id} />
      ))}
    </>
  );
}
const step = "h-full w-[18px] shrink-0 md:w-7";
// Room for a chevron before a row's state, outside its link.
const chevronRoom = (
  <span aria-hidden className="icons:hidden w-[18px] shrink-0" />
);

// Atop the Tasks list while the machine is short of memory (zerod's `memory`, as the Mac's MemoryNotice): what holds it,
// by app, with its total. Read every 30 s, 10 s while short. What Zero stopped for the machine's memory budget (Settings › Machines) is said
// under it.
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
      {short.stopped ? (
        <p
          className="text-muted mt-1 line-clamp-3 pl-[18px] text-[11px] leading-[15px] wrap-anywhere"
          title={plain(short.stopped.text)}
        >
          {/* zerod's words are the task's own notice: here, up to what was stopped. */}
          {plain(short.stopped.text.split(" for this task:")[0])}
        </p>
      ) : null}
    </section>
  );
}
