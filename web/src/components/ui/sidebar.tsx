import { mergeProps } from "@base-ui/react/merge-props";
import { useRender } from "@base-ui/react/use-render";
import { cn } from "cn";
import type * as React from "react";
import { createContext, useCallback, useContext, useEffect, useState } from "react";
import { Icon } from "./icon";
import { Tooltip, TooltipContent, TooltipTrigger } from "./tooltip";

// shadcn's Sidebar (base-nova, the shape of its sidebar-09 block: an icon rail beside a second sidebar), only the pieces
// Zero uses, in the Mac's look rather than shadcn's: its provider, trigger and offcanvas collapsing on a wider screen, no
// sheet (a phone keeps its own places), Zero's tokens, its 31 px rows (44 to a finger), and one trailing column: a row's state, a group's action and
// a badge all in a 20 px box whose edge is 20 px in from the sidebar's (the group's 10 and the row's 10).

type Render<T extends keyof React.JSX.IntrinsicElements> = useRender.ComponentProps<T> & React.ComponentProps<T>;

const SidebarContext = createContext<{ open: boolean; toggleSidebar: () => void } | null>(null);

function useSidebar() {
  const context = useContext(SidebarContext);
  if (!context) throw new Error("useSidebar must be used within a SidebarProvider.");
  return context;
}

const KEY = "zero.sidebar";

// Whether the sidebar shows on a wider screen, kept in this browser (localStorage: nothing renders on a server to read a
// cookie), toggled by its trigger or ⌘B (Ctrl+B). Its element carries data-state for the sidebar and the page around it.
function SidebarProvider({ className, ...props }: React.ComponentProps<"div">) {
  const [open, setOpen] = useState(() => localStorage.getItem(KEY) !== "closed");
  const toggleSidebar = useCallback(() => setOpen((o) => !o), []);
  useEffect(() => localStorage.setItem(KEY, open ? "open" : "closed"), [open]);
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      if (e.key !== "b" || !(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey) return;
      e.preventDefault();
      toggleSidebar();
    };
    window.addEventListener("keydown", down);
    return () => window.removeEventListener("keydown", down);
  }, [toggleSidebar]);
  return (
    <SidebarContext.Provider value={{ open, toggleSidebar }}>
      <div data-slot="sidebar-wrapper" data-state={open ? "expanded" : "collapsed"} className={cn("group/sidebar-wrapper", className)} {...props} />
    </SidebarContext.Provider>
  );
}

// "offcanvas": on a wider screen it closes to nothing, sliding under the page's edge at its own width (its rows never
// reflow), and once closed is out of reach (visibility, which waits for the slide's end); on a phone it's as it was.
function Sidebar({ className, render, collapsible = "none", ...props }: Render<"div"> & { collapsible?: "offcanvas" | "none" }) {
  const sidebar = useRender({
    defaultTagName: "div",
    props: mergeProps<"div">({ className: cn("flex min-h-0 flex-col", className) }, props),
    render,
    state: { slot: "sidebar" },
  });
  if (collapsible === "none") return sidebar;
  return (
    <div
      data-slot="sidebar-gap"
      className="flex shrink-0 overflow-hidden transition-[width,visibility] duration-200 ease-[cubic-bezier(0.215,0.61,0.355,1)] max-md:contents motion-reduce:transition-none md:w-[250px] md:group-data-[state=collapsed]/sidebar-wrapper:invisible md:group-data-[state=collapsed]/sidebar-wrapper:w-0"
    >
      {sidebar}
    </div>
  );
}

const mac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

function SidebarTrigger({ className }: { className?: string }) {
  const { open, toggleSidebar } = useSidebar();
  const label = open ? "Hide sidebar" : "Show sidebar";
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <button
            type="button"
            data-slot="sidebar-trigger"
            aria-label={label}
            onClick={toggleSidebar}
            className={cn("flex size-7 items-center justify-center rounded-md text-muted transition-colors duration-150 hover:bg-rail-hover hover:text-ink", className)}
          />
        }
      >
        <Icon name="sidebar-right" className="size-4 -scale-x-100" />
      </TooltipTrigger>
      <TooltipContent side="bottom" sideOffset={6}>
        {label} <span className="text-faint">{mac ? "⌘B" : "Ctrl+B"}</span>
      </TooltipContent>
    </Tooltip>
  );
}

function SidebarHeader({ className, ...props }: React.ComponentProps<"div">) {
  return <div data-slot="sidebar-header" className={cn("flex h-14 shrink-0 items-center gap-2 px-5", className)} {...props} />;
}

function SidebarContent({ className, ...props }: React.ComponentProps<"div">) {
  return <div data-slot="sidebar-content" className={cn("flex min-h-0 flex-1 flex-col overflow-y-auto", className)} {...props} />;
}

function SidebarFooter({ className, ...props }: React.ComponentProps<"div">) {
  return <div data-slot="sidebar-footer" className={cn("flex shrink-0 flex-col", className)} {...props} />;
}

function SidebarSeparator({ className, ...props }: React.ComponentProps<"span">) {
  return <span aria-hidden data-slot="sidebar-separator" className={cn("h-px shrink-0 bg-stroke", className)} {...props} />;
}

function SidebarGroup({ className, ...props }: React.ComponentProps<"div">) {
  return <div data-slot="sidebar-group" className={cn("relative flex w-full min-w-0 flex-col px-2.5", className)} {...props} />;
}

function SidebarGroupLabel({ className, render, ...props }: Render<"h2">) {
  return useRender({
    defaultTagName: "h2",
    props: mergeProps<"h2">({ className: cn("flex h-8 shrink-0 items-center px-2.5 text-[13px] text-muted", className) }, props),
    render,
    state: { slot: "sidebar-group-label" },
  });
}

// On the trailing column, level with the label.
function SidebarGroupAction({ className, render, ...props }: Render<"button">) {
  return useRender({
    defaultTagName: "button",
    props: mergeProps<"button">(
      {
        className: cn(
          "absolute top-1.5 right-5 flex size-5 items-center justify-center rounded-[5px] text-muted transition-colors duration-150 before:absolute before:-inset-2.5 hover:bg-hover hover:text-ink",
          className,
        ),
      },
      props,
    ),
    render,
    state: { slot: "sidebar-group-action" },
  });
}

function SidebarMenu({ className, ...props }: React.ComponentProps<"ul">) {
  return <ul data-slot="sidebar-menu" className={cn("flex w-full min-w-0 flex-col", className)} {...props} />;
}

function SidebarMenuItem({ className, ...props }: React.ComponentProps<"li">) {
  return <li data-slot="sidebar-menu-item" className={cn("group/menu-item relative", className)} {...props} />;
}

const sizes = {
  // A place or a list's row: 31 px with a mouse (the Mac's), 44 to a finger.
  default: "h-11 md:h-[31px]",
  // A task's row: on a phone two lines (its name, where it is).
  task: "h-[60px] md:h-[31px]",
};
const button =
  "flex w-full min-w-0 items-center gap-3 rounded-lg px-2.5 text-left text-[15px] transition-colors duration-150 hover:bg-hover active:bg-selected data-active:bg-selected md:text-sm";
// A rail's item: 32 px, no fill of its own (the rail's bar marks the place), the pointer's only.
const rail = "relative flex size-8 shrink-0 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-rail-hover";

function SidebarMenuButton({
  render,
  isActive = false,
  size = "default",
  tooltip,
  className,
  ...props
}: Render<"button"> & { isActive?: boolean; size?: keyof typeof sizes | "rail"; tooltip?: string }) {
  const comp = useRender({
    defaultTagName: "button",
    props: mergeProps<"button">({ className: cn(size === "rail" ? rail : [button, sizes[size]], className) }, props),
    render: tooltip ? <TooltipTrigger render={render} /> : render,
    state: { slot: "sidebar-menu-button", size, active: isActive },
  });
  if (!tooltip) return comp;
  return (
    <Tooltip>
      {comp}
      <TooltipContent side="right" sideOffset={8}>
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
          "absolute top-1/2 flex size-5 -translate-y-1/2 items-center justify-center rounded-[5px] text-muted transition-colors duration-150 before:absolute before:-inset-3 hover:bg-hover md:before:-inset-2",
          className,
        ),
      },
      props,
    ),
    render,
    state: { slot: "sidebar-menu-action" },
  });
}

// A row's count, on the trailing column (from the item's edge, the menu's 10 px in from the sidebar's).
function SidebarMenuBadge({ className, ...props }: React.ComponentProps<"span">) {
  return (
    <span
      data-slot="sidebar-menu-badge"
      className={cn("pointer-events-none absolute top-1/2 right-2.5 flex h-5 min-w-5 -translate-y-1/2 items-center justify-center text-[13px] text-muted tabular-nums", className)}
      {...props}
    />
  );
}

export {
  Sidebar,
  SidebarProvider,
  SidebarTrigger,
  useSidebar,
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
  SidebarSeparator,
};
