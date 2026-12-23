import { Link, useRouterState } from "@tanstack/react-router";
import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useDraft } from "../lib/draft";
import { mac, workspaceDigit } from "../lib/keys";
import { spacesOf, useLeads, useSpaces } from "../lib/network";
import { railMark, usePick } from "../lib/places";
import { useOpenOnPress } from "../lib/press";
import {
  byCli,
  dropAt,
  level,
  limited,
  makesWay,
  middle,
  movedTo,
  needsYouIn,
  shown,
  type Usage,
  usageDetails,
  windowUsed,
} from "../lib/rail";
import { useShape } from "../lib/shape";
import {
  errorText,
  type SignIn,
  useInboxCount,
  useZero,
  type Workspace,
  zero,
} from "../lib/zero";
import { fades } from "./fades";
import { Mark } from "./mark";
import { Failed } from "./task-menu";
import { RowMenu } from "./ui/context-menu";
import { DropdownMenuItem } from "./ui/dropdown-menu";
import { Icon, type IconName } from "./ui/icon";
import { floating } from "./ui/look";
import {
  Sidebar,
  SidebarFooter,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarSeparator,
} from "./ui/sidebar";
import { Skeleton } from "./ui/skeleton";
import { WorkspaceMark, workspaceColors } from "./workspace-mark";
import { useWorkspaceMenu } from "./workspace-menu";

// The outer rail, as the Mac's: the Inbox, Scratchpads and Loops (every workspace's) at the top, the workspaces, a + for a new one; at the foot
// the accounts' usage and Settings. One bar at its edge marks where the window is, sliding from item to item.
export function Rail() {
  const path = useRouterState({ select: (s) => s.location.pathname });
  const openOnPress = useOpenOnPress();
  // This machine's workspaces, then those only other machines have (lib/network.ts railSpaces).
  const workspaces = useSpaces();
  const status = useZero((s) => s.status);
  const bones = Number(useShape("workspaces", workspaces.length, "3"));
  const current = useZero((s) => s.workspace);
  // Every machine's leads: another machine's task needing the user dots its workspace here (lib/network.ts).
  const { leads: rows } = useLeads();
  const asks = useInboxCount() > 0;
  // A tile's right-click: Open, and Edit workspace… as Settings has it; a refusal said in a dialog, as the rail has no
  // line for it.
  const [failed, setFailed] = useState<string | null>(null);
  const failure = useZero((s) => s.failure);
  const menu = useWorkspaceMenu(setFailed);
  const marked = railMark(path, current);

  // A workspace picked: the task the user last had open in it, else New task (lib/places).
  const show = usePick();

  // ⌃1 to ⌃9 show the first nine workspaces, on a Mac only (lib/keys.ts), in a field too (⌃ with a digit types
  // nothing).
  const showRef = useRef(show);
  showRef.current = show;
  useEffect(() => {
    if (!mac) {
      return;
    }
    const key = (e: KeyboardEvent) => {
      const at = workspaceDigit(e);
      const to = at === null ? null : spacesOf(zero.state)[at];
      // A place with no workspace: the key is not the rail's.
      if (!to) {
        return;
      }
      e.preventDefault();
      // Held, the key repeats: one pick, not a history entry a repeat.
      if (!e.repeat) {
        showRef.current(to.id);
      }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, []);
  // The workspace shown: its tile in view, clear of the column's soft ends (its bar is what says which is open). Again
  // as its place in the column changes (one added or moved above it), or as it comes once listed.
  const slot = workspaces.findIndex((w) => w.id === current);
  useEffect(() => {
    if (slot < 0) {
      return;
    }
    list.current
      ?.querySelector(`[data-mark="${CSS.escape(`workspace:${current}`)}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [current, slot]);

  // A tile dragged up or down (a mouse, 4 px before it counts): it follows the pointer, the others make way, and let
  // go it takes the place it is over, kept by zerod (the Mac's Rail). The release that ends a drag is not a click.
  const [drag, setDrag] = useState<{
    id: string;
    from: number;
    dy: number;
  } | null>(null);
  // `moved`: the drag as the last move left it, for a release that comes before the next draw.
  const moved = useRef<typeof drag | null>(null);
  const press = useRef<{ id: string; y: number } | null>(null);
  const dragged = useRef<boolean>(false);
  // The tile just let go: back to its place at once, not by the others' transition, so the bar reads it where it
  // lands (a tile still sliding from above the column reads as out of it, and the bar would stay hidden).
  const [dropped, setDropped] = useState<string | null>(null);
  const pressAt = useCallback(
    (id: string, e: React.PointerEvent<HTMLElement>) => {
      // Only other machines have it: zerod here keeps no place for it, so it stays where it is listed.
      if (e.pointerType !== "mouse" || e.button !== 0 || id.startsWith("@")) {
        return;
      }
      press.current = { id, y: e.clientY };
      setDropped(null);
      // The pointer is the tile's from the press: a move that leaves its 32 px before it counts is still its own.
      e.currentTarget.setPointerCapture(e.pointerId);
    },
    []
  );
  const moveTo = useCallback(
    (id: string, from: number, e: React.PointerEvent<HTMLElement>) => {
      const at = press.current;
      if (!at || at.id !== id) {
        return;
      }
      const dy = e.clientY - at.y;
      if (!moved.current && Math.abs(dy) < 4) {
        return;
      }
      moved.current = { id, from, dy };
      setDrag(moved.current);
    },
    []
  );
  const release = useCallback(() => {
    const moving = moved.current;
    press.current = null;
    moved.current = null;
    if (!moving) {
      return;
    }
    const to = dropAt(moving.from, moving.dy, workspaces.length);
    dragged.current = true;
    setTimeout(() => {
      dragged.current = false;
    }, 300);
    setDropped(moving.id);
    setDrag(null);
    if (to !== moving.from) {
      zero
        .reorderWorkspaces(
          movedTo(
            workspaces.map((w) => w.id),
            moving.from,
            to
          ).filter((id) => !id.startsWith("@"))
        )
        .catch((e) => setFailed(`Zero couldn't move it: ${errorText(e)}`));
    }
  }, [workspaces]);
  const cancel = useCallback(() => {
    press.current = null;
    moved.current = null;
    setDrag(null);
  }, []);
  // A tile's click: not the release that ends its drag.
  const open = useCallback(
    (id: string) => !dragged.current && showRef.current(id),
    []
  );
  const openFromMenu = useCallback((id: string) => showRef.current(id), []);
  const dropping = drag ? dropAt(drag.from, drag.dy, workspaces.length) : -1;

  const rail = useRef<HTMLDivElement | null>(null);
  const list = useRef<HTMLUListElement | null>(null);
  const listed = useCallback((el: HTMLUListElement | null) => {
    list.current = el;
    return fades(el);
  }, []);
  const clearFailed = useCallback(() => {
    setFailed(null);
    zero.fail(null);
  }, []);
  const bar = useBar(rail, list, marked);
  // The colour of the place the bar is at, which it takes with its place: changed a render before (with `marked`), it
  // would still fade while the bar jumps.
  const draft = useDraft();
  let color: string | undefined;
  if (bar?.marked.startsWith("workspace:")) {
    color =
      workspaceColors[
        workspaces.find((w) => `workspace:${w.id}` === bar.marked)?.color ?? ""
      ];
  } else if (bar?.marked === "new") {
    color = workspaceColors[draft?.color ?? ""];
  }

  // In Zero for Mac its first item 50 px from the window's top, as ZeroApp's Rail: 12 under the 38 px band.
  return (
    <Sidebar
      className="band:pt-3! border-stroke relative w-[52px] shrink-0 items-center gap-1.5 border-r pt-2 pb-3 max-md:hidden"
      ref={rail}
      render={<nav aria-label="Places" />}
    >
      <SidebarMenuButton
        onPointerDown={openOnPress}
        render={<Link aria-label="Inbox" data-mark="inbox" to="/inbox" />}
        size="rail"
        tooltip="Inbox"
      >
        <Icon
          className={`size-5 ${marked === "inbox" ? "text-ink" : "text-muted"}`}
          fill={marked === "inbox" ? "glyph" : "outline"}
          name="inbox"
        />
        {asks && <Dot />}
      </SidebarMenuButton>
      <Shared icon="note-3" label="Scratchpads" marked={marked} to="/pads" />
      <Shared icon="repeat" label="Loops" marked={marked} to="/loops" />
      <SidebarSeparator className="my-0.5 w-[18px]" />
      {/* In the rail's own column, scrolling when there are more than fit; the + always under the last. Three tiles hold
          their place until zerod has listed them. */}
      <Skeleton
        className="flex min-h-0 flex-col [&>[skullet-pane]]:flex! [&>[skullet-pane]]:min-h-0 [&>[skullet-pane]]:flex-col"
        data={status === "ready" || workspaces.length ? workspaces : null}
        label="Loading the workspaces"
        sample={railSample.slice(0, bones)}
      >
        {(tiles) => (
          <SidebarMenu
            aria-label="Workspaces"
            className="fades -my-1 min-h-0 [scrollbar-width:none] items-center gap-1.5 overflow-y-auto py-1 [@media(min-resolution:2dppx)]:gap-1.5"
            ref={listed}
          >
            {tiles.map((w, n) => (
              <RailTile
                cancel={cancel}
                drop={release}
                edit={menu.edit}
                index={n}
                key={w.id}
                lifted={drag?.id === w.id || dropped === w.id}
                marking={marked === `workspace:${w.id}`}
                move={moveTo}
                needsYou={needsYouIn(rows, w.id)}
                open={open}
                openFromMenu={openFromMenu}
                press={pressAt}
                translate={shiftOf(drag, w.id, n, dropping)}
                workspace={w}
              />
            ))}
          </SidebarMenu>
        )}
      </Skeleton>
      <SidebarMenuButton
        className="text-muted hover:text-ink data-[status=active]:text-ink transition-colors duration-150"
        onPointerDown={openOnPress}
        render={
          <Link
            aria-label="New workspace"
            data-mark="new"
            to="/workspaces/new"
          />
        }
        size="rail"
        tooltip="New workspace"
      >
        {/* While New workspace is open: the mark being made, where the workspace will be. */}
        {marked === "new" && draft ? (
          <WorkspaceMark selected small workspace={draft} />
        ) : (
          <Icon className="size-[18px]" name="plus" />
        )}
      </SidebarMenuButton>
      <span className="flex-1" />
      <SidebarFooter className="items-center gap-1.5">
        <RailUsage />
        <SidebarMenuButton
          onPointerDown={openOnPress}
          render={
            <Link aria-label="Settings" data-mark="settings" to="/settings" />
          }
          size="rail"
          tooltip="Settings"
        >
          <Icon
            className={`size-5 ${marked === "settings" ? "text-ink" : "text-muted"}`}
            fill={marked === "settings" ? "glyph" : "outline"}
            name="gear"
          />
        </SidebarMenuButton>
      </SidebarFooter>
      {bar && (
        <span
          aria-hidden
          className={`bg-ink pointer-events-none absolute top-0 left-0 h-5 w-[3px] rounded-full ${bar.animate ? "transition-[translate,background-color] duration-200 ease-[cubic-bezier(0.215,0.61,0.355,1)] motion-reduce:transition-none" : ""}`}
          data-bar
          style={{
            translate: `0 ${bar.y - 10}px`,
            ...(color && { backgroundColor: color }),
          }}
        />
      )}
      {menu.dialogs}
      <Failed onClose={clearFailed} said={failed ?? failure ?? null} />
    </Sidebar>
  );
}

// Where a drag has a tile: the dragged one under the pointer, the others making way; none without a drag.
function shiftOf(
  drag: { id: string; from: number; dy: number } | null,
  id: string,
  n: number,
  dropping: number
) {
  if (!drag) {
    return null;
  }
  if (drag.id === id) {
    return drag.dy;
  }
  return makesWay(n, drag.from, dropping);
}

// A workspace's tile: a click shows it, a drag moves it (the rail holds the drag), a right-click its menu. `translate`:
// where the drag has it; `lifted`: dragged or just let go, so it moves with no transition.
const RailTile = memo(function WorkspaceTile({
  workspace: w,
  index,
  marking,
  needsYou,
  translate,
  lifted,
  open,
  openFromMenu,
  edit,
  press,
  move,
  drop,
  cancel,
}: {
  workspace: Workspace;
  index: number;
  marking: boolean;
  needsYou: boolean;
  translate: number | null;
  lifted: boolean;
  open: (id: string) => void;
  openFromMenu: (id: string) => void;
  edit: (w: Workspace) => void;
  press: (id: string, e: React.PointerEvent<HTMLElement>) => void;
  move: (id: string, from: number, e: React.PointerEvent<HTMLElement>) => void;
  drop: () => void;
  cancel: () => void;
}) {
  const { id } = w;
  const show = useCallback(() => open(id), [open, id]);
  const showFromMenu = useCallback(() => openFromMenu(id), [openFromMenu, id]);
  const editIt = useCallback(() => edit(w), [edit, w]);
  const down = useCallback(
    (e: React.PointerEvent<HTMLElement>) => press(id, e),
    [press, id]
  );
  const moving = useCallback(
    (e: React.PointerEvent<HTMLElement>) => move(id, index, e),
    [move, id, index]
  );
  return (
    <SidebarMenuItem
      className={`shrink-0 ${lifted ? "z-10" : "transition-[translate] duration-200 ease-out motion-reduce:transition-none"}`}
      style={translate === null ? undefined : { translate: `0 ${translate}px` }}
    >
      <RowMenu
        items={
          <>
            <DropdownMenuItem onClick={showFromMenu}>
              <Icon name="arrow-up-right" />
              Open
            </DropdownMenuItem>
            {/* Only other machines have it: edited there. */}
            {!id.startsWith("@") && (
              <DropdownMenuItem onClick={editIt}>
                <Icon name="pen" />
                Edit workspace
              </DropdownMenuItem>
            )}
          </>
        }
      >
        <SidebarMenuButton
          aria-current={marking ? "page" : undefined}
          aria-label={w.name}
          // Every tile its own fill: the pointer's would sit behind it.
          className="scroll-my-4 hover:bg-transparent"
          data-mark={`workspace:${id}`}
          onClick={show}
          onPointerCancel={cancel}
          onPointerDown={down}
          onPointerMove={moving}
          onPointerUp={drop}
          shortcut={mac && index < 9 ? `⌃${index + 1}` : undefined}
          size="rail"
          tooltip={w.name}
        >
          <WorkspaceMark selected={marking} small workspace={w} />
          {needsYou ? <Dot /> : null}
        </SidebarMenuButton>
      </RowMenu>
    </SidebarMenuItem>
  );
});

const railSample: Workspace[] = Array.from({ length: 12 }, (_, i) => i + 1).map(
  (n) => ({ id: `sample-${n}`, name: "A workspace" })
);

// Something waits on the user: a blue dot cut out of the rail, as the Dock's badges.
function Dot() {
  return (
    <span
      aria-hidden
      className="border-shell bg-state-blue absolute top-1 right-1 size-3 rounded-full border-2 bg-clip-padding"
    />
  );
}

// Where the bar sits: beside the marked item's middle; none while that workspace is scrolled out of the column. It slides
// when the place changes, as the Mac's, never as the column scrolls (it rides along).
function useBar(
  rail: React.RefObject<HTMLElement | null>,
  list: React.RefObject<HTMLElement | null>,
  marked: string
) {
  const [bar, setBar] = useState<{
    y: number;
    animate: boolean;
    marked: string;
  } | null>(null);
  const last = useRef<string | null>(null);
  const place = useCallback(
    (animate: boolean) => {
      const at = rail.current?.querySelector<HTMLElement>(
        `[data-mark="${CSS.escape(marked)}"]`
      );
      if (!(rail.current && at)) {
        return setBar(null);
      }
      const box = at.getBoundingClientRect();
      const mid = box.top + box.height / 2;
      const column = list.current?.getBoundingClientRect();
      if (
        column &&
        list.current?.contains(at) &&
        (mid < column.top || mid > column.bottom)
      ) {
        return setBar(null);
      }
      const y = mid - rail.current.getBoundingClientRect().top;
      setBar((was) => ({ y, marked, animate: animate && !!was }));
    },
    [rail, list, marked]
  );
  useLayoutEffect(() => {
    place(last.current !== null && last.current !== marked);
    last.current = marked;
  }, [place, marked]);
  // It rides along as the column scrolls or the window resizes, and as tiles come, go or change places (before the
  // frame is drawn).
  useEffect(() => {
    const scrolled = () => place(false);
    const column = list.current;
    column?.addEventListener("scroll", scrolled, { passive: true });
    window.addEventListener("resize", scrolled);
    // The rail, not the column: the column drawn for the list's placeholders is replaced once it's read.
    const moved = new MutationObserver(scrolled);
    if (rail.current) {
      moved.observe(rail.current, { childList: true, subtree: true });
    }
    return () => {
      column?.removeEventListener("scroll", scrolled);
      window.removeEventListener("resize", scrolled);
      moved.disconnect();
    };
  }, [place, list, rail]);
  return bar;
}

// The time, to the minute: the usage's figures and resets read against it.
function useNow() {
  const [now, setNow] = useState(() => Math.floor(Date.now() / 1000));
  useEffect(() => {
    const timer = setInterval(
      () => setNow(Math.floor(Date.now() / 1000)),
      60_000
    );
    return () => clearInterval(timer);
  }, []);
  return now;
}

// Above Settings (the Mac's RailUsage): the account a turn last ended on, unless it's at its limit, as its ring; its card
// every account's, by agent; a click, the Agents page. Its place kept while nothing's known yet.
function RailUsage() {
  const accounts = useZero((s) => s.accounts);
  const status = useZero((s) => s.status);
  const now = useNow();
  const openOnPress = useOpenOnPress();
  const [open, setOpen] = useState(false);
  const closing = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => {
    if (status === "ready") {
      zero.signIns().catch(() => undefined);
    }
  }, [status]);
  const rows = accounts ? shown(accounts, now) : [];
  const enter = useCallback(() => {
    clearTimeout(closing.current);
    setOpen(true);
  }, []);
  const leave = useCallback(() => {
    clearTimeout(closing.current);
    closing.current = setTimeout(() => setOpen(false), 120);
  }, []);
  const close = useCallback(() => setOpen(false), []);
  const focused = useCallback(
    (e: React.FocusEvent<HTMLAnchorElement>) =>
      e.currentTarget.matches(":focus-visible") && setOpen(true),
    []
  );
  if (!rows.length) {
    return <span aria-hidden className="size-9 shrink-0" data-mark="agents" />;
  }
  const [first] = rows;
  return (
    <div
      className="relative size-9 shrink-0"
      data-mark="agents"
      onPointerEnter={enter}
      onPointerLeave={leave}
    >
      <Link
        aria-label="Agents"
        className={`flex size-9 items-center justify-center rounded-full transition-colors duration-150 ${open ? "bg-rail-hover" : ""}`}
        onBlur={close}
        onClick={close}
        onFocus={focused}
        onPointerDown={openOnPress}
        to="/settings/agents"
      >
        <UsageRing cli={first.signin.cli} now={now} usage={first.usage} />
      </Link>
      {open ? (
        // Across the sidebar, 8 in from its edge, its foot on the mark's: the pointer goes straight across onto it.
        <div className="absolute bottom-0 left-9 z-40 pl-[15px]">
          <div
            className={`${floating} flex w-[max(234px,calc(var(--sidebar-width)-16px))] flex-col gap-2.5 p-3`}
          >
            {byCli(rows).map((group) => (
              <section
                aria-label={cliName(group[0].signin.cli)}
                className="flex flex-col gap-1"
                key={group[0].signin.cli}
              >
                <h3 className="text-muted text-[11px] font-medium">
                  {cliName(group[0].signin.cli)}
                </h3>
                {group.map(({ signin, usage }) => (
                  <UsageAccount
                    key={signin.id}
                    now={now}
                    signin={signin}
                    usage={usage}
                  />
                ))}
              </section>
            ))}
          </div>
        </div>
      ) : null}
    </div>
  );
}

const cliName = (cli: string) =>
  ({ claude: "Claude Code", codex: "Codex", opencode: "OpenCode" })[cli] ?? cli;

// An account in the usage card: its ring and name; its windows, their resets and how old the figures are, on hover.
function UsageAccount({
  signin,
  usage,
  now,
}: {
  signin: SignIn;
  usage: Usage;
  now: number;
}) {
  const details = usageDetails(usage, now);
  return (
    <div className="flex h-8 items-center gap-2" title={details}>
      <UsageRing cli={signin.cli} now={now} usage={usage} />
      <span className="truncate text-[12px] font-medium" title={signin.label}>
        {middle(signin.label)}
      </span>
      <span className="sr-only">{details}</span>
    </div>
  );
}

// An account's use as rings (the Mac's UsageRing): the inner its week, the outer its 5 hours where the plan has them,
// each coloured by its own use on a faint track of that colour; its agent's mark inside.
export function UsageRing({
  cli,
  usage,
  now,
}: {
  cli: string;
  usage: Usage;
  now: number;
}) {
  const window = (name: string) => {
    const w = usage.windows.find((x) => x.name === name);
    return w ? windowUsed(w, now) : null;
  };
  const stopped =
    limited(usage, now) && !usage.windows.some((w) => windowUsed(w, now) >= 1);
  const five = window("5 hours");
  return (
    <span
      aria-hidden
      className="relative flex size-8 shrink-0 items-center justify-center"
    >
      <svg
        aria-hidden
        className="absolute inset-0 size-8 -rotate-90"
        viewBox="0 0 32 32"
      >
        {five !== null && <Ring r={14} used={five} />}
        <Ring r={10} used={stopped ? 1 : (window("7 days") ?? 0)} />
      </svg>
      {marks.has(cli) ? (
        <Mark className="text-ink size-3" provider={cli} />
      ) : (
        <Icon className="text-ink size-[11px]" name="terminal" />
      )}
    </span>
  );
}

const marks = new Set<string>(["claude", "codex", "opencode"]);

const tones = {
  normal: "text-ink/50",
  high: "text-orange",
  critical: "text-red",
};

function Ring({ used, r }: { used: number; r: number }) {
  return (
    <g
      className={tones[level(used)]}
      fill="none"
      stroke="currentColor"
      strokeWidth={2.25}
    >
      <circle className="opacity-40 dark:opacity-25" cx={16} cy={16} r={r} />
      {used > 0 && (
        <circle
          cx={16}
          cy={16}
          pathLength={1}
          r={r}
          strokeDasharray={`${used} 1`}
          strokeLinecap="round"
        />
      )}
    </g>
  );
}

// Scratchpads and Loops: every workspace's, under the Inbox, marked by the rail's bar as it is.
function Shared({
  icon,
  label,
  marked,
  to,
}: {
  icon: IconName;
  label: string;
  marked: string;
  to: "/pads" | "/loops";
}) {
  const openOnPress = useOpenOnPress();
  const on = marked === to.slice(1);
  return (
    <SidebarMenuButton
      onPointerDown={openOnPress}
      render={<Link aria-label={label} data-mark={to.slice(1)} to={to} />}
      size="rail"
      tooltip={label}
    >
      <Icon
        className={`size-5 ${on ? "text-ink" : "text-muted"}`}
        fill={on ? "glyph" : "outline"}
        name={icon}
      />
    </SidebarMenuButton>
  );
}
