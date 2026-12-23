import { mergeProps } from "@base-ui/react/merge-props";
import { useRender } from "@base-ui/react/use-render";
import { cn } from "cn";
import type * as React from "react";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { keys, pressed } from "../../lib/keys";
import { Tooltip, TooltipContent, TooltipTrigger } from "./tooltip";

// shadcn's Sidebar (base-nova, the shape of its sidebar-09 block: an icon rail beside a second sidebar), only the pieces
// Zero uses, in the Mac's look rather than shadcn's: its provider, its rail to drag and its icon collapsing on a wider
// screen, no sheet (a phone keeps its own places), Zero's tokens, its 36 px rows (44 to a finger), and one trailing column: a row's state, a group's action and
// a badge all in a 20 px box whose edge is 14 px in from the sidebar's on a desk (the group's 6 and the row's 8).

type Render<T extends keyof React.JSX.IntrinsicElements> =
  useRender.ComponentProps<T> & React.ComponentProps<T>;

// Its width: dragged by its edge (SidebarRail) from 200 to 420 px; dragged in past 120 it snaps to its icons, 52 px (a
// 32 px row and the group's 10 each side), and out from there past 150 back to 200. Never hidden. Kept in this browser
// (localStorage: nothing renders on a server to read a cookie).
const ICONS = 52;
const MIN = 200;
const MAX = 420;
const WIDTH = 260;
const KEY = "zero.sidebar";

interface Shape {
  collapsed: boolean;
  width: number;
}
const clamp = (width: number) => Math.min(MAX, Math.max(MIN, width));

function stored(): Shape {
  try {
    const saved = JSON.parse(
      localStorage.getItem(KEY) ?? "{}"
    ) as Partial<Shape>;
    return {
      width: clamp(Number(saved.width) || WIDTH),
      collapsed: saved.collapsed === true,
    };
  } catch {
    return { width: WIDTH, collapsed: false };
  }
}

// Where a drag to `raw` px leaves it: held at 200 down to 120, then its icons; from its icons, out past 150.
function dragged(raw: number, collapsed: boolean): Shape {
  if (collapsed) {
    return raw > 150
      ? { width: clamp(raw), collapsed: false }
      : { width: MIN, collapsed: true };
  }
  return raw < 120
    ? { width: MIN, collapsed: true }
    : { width: clamp(raw), collapsed: false };
}

const SidebarContext = createContext<{
  collapsed: boolean;
  width: number;
  set: (shape: Shape) => void;
  toggleSidebar: () => void;
  wrapper: React.RefObject<HTMLDivElement | null>;
} | null>(null);

function useSidebar() {
  const context = useContext(SidebarContext);
  if (!context) {
    throw new Error("useSidebar must be used within a SidebarProvider.");
  }
  return context;
}

// The width as one variable, --sidebar-width, on its wrapper (the page's title and the hover cards follow it), and
// data-sidebar="icons" when it shows its icons (the `icons:` variant, styles.css). ⌘B (Ctrl+B) toggles the icons.
function SidebarProvider({
  className,
  style,
  ...props
}: React.ComponentProps<"div">) {
  const [shape, setShape] = useState(stored);
  const wrapper = useRef<HTMLDivElement | null>(null);
  const set = useCallback((next: Shape) => {
    setShape(next);
    localStorage.setItem(KEY, JSON.stringify(next));
  }, []);
  const toggleSidebar = useCallback(
    () => set({ ...shape, collapsed: !shape.collapsed }),
    [set, shape]
  );
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      if (!pressed(e, keys.sidebar.chord)) {
        return;
      }
      e.preventDefault();
      toggleSidebar();
    };
    window.addEventListener("keydown", down);
    return () => window.removeEventListener("keydown", down);
  }, [toggleSidebar]);
  const value = useMemo(
    () => ({ ...shape, set, toggleSidebar, wrapper }),
    [shape, set, toggleSidebar]
  );
  return (
    <SidebarContext.Provider value={value}>
      <div
        className={cn("group/sidebar-wrapper", className)}
        data-sidebar={shape.collapsed ? "icons" : "expanded"}
        data-slot="sidebar-wrapper"
        ref={wrapper}
        style={
          {
            "--sidebar-width": `${shape.collapsed ? ICONS : shape.width}px`,
            ...style,
          } as React.CSSProperties
        }
        {...props}
      />
    </SidebarContext.Provider>
  );
}

// "icon": at --sidebar-width on a wider screen, its rows drawn as their icons once collapsed, with its edge to drag;
// on a phone it's as it was. The width eases only as it snaps or toggles, never under the pointer.
function Sidebar({
  className,
  render,
  collapsible = "none",
  ...props
}: Render<"div"> & { collapsible?: "icon" | "none" }) {
  const sidebar = useRender({
    defaultTagName: "div",
    props: mergeProps<"div">(
      { className: cn("flex min-h-0 flex-col", className) },
      props
    ),
    render,
    state: { slot: "sidebar" },
  });
  if (collapsible === "none") {
    return sidebar;
  }
  return (
    <div
      className="relative flex shrink-0 transition-[width] duration-200 ease-[cubic-bezier(0.215,0.61,0.355,1)] group-data-resizing/sidebar-wrapper:transition-none motion-reduce:transition-none max-md:contents md:w-(--sidebar-width)"
      data-slot="sidebar-gap"
    >
      {sidebar}
      <SidebarRail />
    </div>
  );
}

// The sidebar's edge, as shadcn's SidebarRail: dragged, it sets the width (live, on the variable, kept on release) and
// snaps to the icons and back; double-clicked, back to 250. A separator to the keyboard: arrows widen and narrow it,
// Enter toggles the icons.
function SidebarRail() {
  const { collapsed, width, set, toggleSidebar, wrapper } = useSidebar();
  const drag = useRef<{ x: number; from: number; shape: Shape } | null>(null);
  const reset = useCallback(
    () => set({ width: WIDTH, collapsed: false }),
    [set]
  );
  const key = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        e.preventDefault();
        const by = e.key === "ArrowLeft" ? -20 : 20;
        if (collapsed) {
          if (by > 0) {
            set({ width, collapsed: false });
          }
          return;
        }
        set(
          width + by < MIN
            ? { width, collapsed: true }
            : { width: clamp(width + by), collapsed: false }
        );
      } else if (e.key === "Enter") {
        toggleSidebar();
      }
    },
    [collapsed, width, set, toggleSidebar]
  );
  const lost = useCallback(() => {
    if (drag.current) {
      set(drag.current.shape);
    }
    drag.current = null;
    wrapper.current?.removeAttribute("data-resizing");
  }, [set, wrapper]);
  const down = useCallback(
    (e: React.PointerEvent<HTMLHRElement>) => {
      if (e.button !== 0) {
        return;
      }
      e.currentTarget.setPointerCapture(e.pointerId);
      drag.current = {
        x: e.clientX,
        from: collapsed ? ICONS : width,
        shape: { width, collapsed },
      };
      wrapper.current?.setAttribute("data-resizing", "");
    },
    [collapsed, width, wrapper]
  );
  const move = useCallback(
    (e: React.PointerEvent) => {
      const el = wrapper.current;
      if (!(el && drag.current)) {
        return;
      }
      const shape = dragged(
        drag.current.from + e.clientX - drag.current.x,
        drag.current.shape.collapsed
      );
      if (shape.collapsed === drag.current.shape.collapsed) {
        el.style.setProperty(
          "--sidebar-width",
          `${shape.collapsed ? ICONS : shape.width}px`
        );
      } else {
        set(shape);
      }
      drag.current.shape = shape;
    },
    [set, wrapper]
  );
  return (
    <hr
      aria-label="Sidebar width"
      aria-orientation="vertical"
      aria-valuemax={MAX}
      aria-valuemin={ICONS}
      aria-valuenow={collapsed ? ICONS : width}
      className="hover:after:bg-stroke focus-visible:after:bg-muted group-data-resizing/sidebar-wrapper:after:bg-muted absolute inset-y-0 -right-1 z-20 h-auto w-2 cursor-col-resize touch-none border-0 outline-none after:absolute after:inset-y-0 after:left-[3px] after:w-0.5 after:transition-colors after:duration-150 max-md:hidden"
      data-slot="sidebar-rail"
      onDoubleClick={reset}
      onKeyDown={key}
      onLostPointerCapture={lost}
      onPointerDown={down}
      onPointerMove={move}
      tabIndex={0}
    />
  );
}

// With its icons, the header is only a little room at the top (the user, 2026-12-05: no empty band over the icons).
function SidebarHeader({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      className={cn(
        "icons:invisible icons:h-2.5 icons:py-0 flex h-14 shrink-0 items-center gap-1 px-5 md:h-[52px] md:pr-2 md:pl-4",
        className
      )}
      data-slot="sidebar-header"
      {...props}
    />
  );
}

// The sidebar's name in its header (the workspace's, Inbox, Settings): 18 px semibold on a desk, cut to one line.
function SidebarTitle({ className, ...props }: React.ComponentProps<"h1">) {
  return (
    <h1
      className={cn("truncate text-[15px] font-semibold md:text-lg", className)}
      {...props}
    />
  );
}

function SidebarContent({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      className={cn("flex min-h-0 flex-1 flex-col overflow-y-auto", className)}
      data-slot="sidebar-content"
      {...props}
    />
  );
}

function SidebarFooter({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      className={cn("flex shrink-0 flex-col", className)}
      data-slot="sidebar-footer"
      {...props}
    />
  );
}

function SidebarSeparator({
  className,
  ...props
}: React.ComponentProps<"span">) {
  return (
    <span
      aria-hidden
      className={cn("bg-stroke h-px shrink-0", className)}
      data-slot="sidebar-separator"
      {...props}
    />
  );
}

function SidebarGroup({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      className={cn(
        "relative flex w-full min-w-0 flex-col px-2.5 md:px-1.5",
        className
      )}
      data-slot="sidebar-group"
      {...props}
    />
  );
}

function SidebarGroupLabel({ className, render, ...props }: Render<"h2">) {
  return useRender({
    defaultTagName: "h2",
    // With its icons, a short line in its place (its words still read out).
    props: mergeProps<"h2">(
      {
        className: cn(
          "text-muted icons:h-3 icons:justify-center icons:px-0 icons:text-[0px] icons:after:h-px icons:after:w-5 icons:after:bg-stroke icons:after:content-[''] flex h-8 shrink-0 items-center px-2.5 text-[13px] md:h-9 md:pt-3 md:text-sm md:font-medium",
          className
        ),
      },
      props
    ),
    render,
    state: { slot: "sidebar-group-label" },
  });
}

// On the trailing column, level with the label; its look for a menu's trigger there (the tasks' sort and filter).
const sidebarGroupAction =
  "text-muted hover:bg-hover hover:text-ink icons:hidden absolute top-1.5 right-5 flex size-5 items-center justify-center rounded-[5px] transition-colors duration-150 before:absolute before:-inset-2.5";
function SidebarGroupAction({ className, render, ...props }: Render<"button">) {
  return useRender({
    defaultTagName: "button",
    props: mergeProps<"button">(
      {
        className: cn(sidebarGroupAction, className),
      },
      props
    ),
    render,
    state: { slot: "sidebar-group-action" },
  });
}

function SidebarMenu({ className, ...props }: React.ComponentProps<"ul">) {
  // A pixel between its rows, as the Mac's, so two filled ones (hovered beside the current) read as two.
  return (
    <ul
      className={cn("flex w-full min-w-0 flex-col gap-px", className)}
      data-slot="sidebar-menu"
      {...props}
    />
  );
}

function SidebarMenuItem({ className, ...props }: React.ComponentProps<"li">) {
  return (
    <li
      className={cn("group/menu-item relative", className)}
      data-slot="sidebar-menu-item"
      {...props}
    />
  );
}

const sizes = {
  // A place or a list's row: 36 px with a mouse, 44 to a finger; 10 px from its icon to its word.
  default: "h-11 md:h-9 md:gap-2.5",
  // A task's row: on a phone two lines (its name, where it is); 6 px between its name, its chevron and its state.
  task: "h-[60px] md:h-9 md:gap-1.5",
};
// With its icons, a row is its 32 px icon alone: its words read out but drawn at no size, its name to the side.
// Its focus ring is drawn inside it: the list it scrolls in clips one around it.
const button =
  "flex w-full min-w-0 items-center gap-3 rounded-lg px-2.5 text-left text-[15px] -outline-offset-2 transition-colors duration-150 hover:bg-row-hover active:bg-selected data-active:bg-selected data-popup-open:bg-row-hover md:pr-2 md:text-row md:text-sm icons:w-8 icons:justify-center icons:gap-0 icons:px-0 icons:text-[0px]";
// A rail's item: 32 px, no fill of its own (the rail's bar marks the place), the pointer's only. Its focus ring inside
// it, as a row's: the workspaces scroll in a list that clips one around them.
const rail =
  "relative flex size-9 shrink-0 items-center justify-center rounded-full -outline-offset-2 transition-colors duration-150 hover:bg-rail-hover";

function SidebarMenuButton({
  render,
  isActive = false,
  size = "default",
  tooltip,
  shortcut,
  className,
  ...props
}: Render<"button"> & {
  isActive?: boolean;
  size?: keyof typeof sizes | "rail";
  tooltip?: string;
  // The tooltip's key (ui/tooltip.tsx).
  shortcut?: string;
}) {
  const { collapsed } = useSidebar();
  const comp = useRender({
    defaultTagName: "button",
    props: mergeProps<"button">(
      {
        className: cn(
          size === "rail" ? rail : [button, sizes[size]],
          className
        ),
      },
      props
    ),
    render: tooltip ? <TooltipTrigger render={render} /> : render,
    state: { slot: "sidebar-menu-button", size, active: isActive },
  });
  if (!tooltip) {
    return comp;
  }
  // A row's name shows beside it only while the sidebar shows its icons; the rail's always.
  return (
    <Tooltip disabled={size !== "rail" && !collapsed}>
      {comp}
      <TooltipContent shortcut={shortcut} side="right" sideOffset={8}>
        {tooltip}
      </TooltipContent>
    </Tooltip>
  );
}

// A button inside a row, beside its trailing column (the caller places it across).
function SidebarMenuAction({ className, render, ...props }: Render<"button">) {
  return useRender({
    defaultTagName: "button",
    props: mergeProps<"button">(
      {
        className: cn(
          "text-muted hover:bg-hover icons:hidden absolute top-1/2 flex size-5 -translate-y-1/2 items-center justify-center rounded-[5px] transition-colors duration-150 before:absolute before:-inset-3 md:before:-inset-2",
          className
        ),
      },
      props
    ),
    render,
    state: { slot: "sidebar-menu-action" },
  });
}

// A row's count, on the trailing column (from the item's edge, the menu's 10 px in from the sidebar's).
function SidebarMenuBadge({
  className,
  ...props
}: React.ComponentProps<"span">) {
  return (
    <span
      className={cn(
        "text-muted icons:hidden md:text-faint pointer-events-none absolute top-1/2 right-2.5 flex h-5 min-w-5 -translate-y-1/2 items-center justify-center text-[13px] tabular-nums md:right-2 md:text-xs",
        className
      )}
      data-slot="sidebar-menu-badge"
      {...props}
    />
  );
}

export {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupAction,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuAction,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
  SidebarRail,
  SidebarSeparator,
  SidebarTitle,
  sidebarGroupAction,
  useSidebar,
};
