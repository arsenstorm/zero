import { Menu as MenuPrimitive } from "@base-ui/react/menu";
import { cn } from "cn";
import {
  Children,
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { inApp } from "../../lib/app-shell";
import { Icon, IconFill } from "./icon";
import { card, line, row } from "./look";

const TRAILING_ELLIPSIS_CHAR = /…$/u;

const DropdownMenu = MenuPrimitive.Root;
const DropdownMenuTrigger = MenuPrimitive.Trigger;
const DropdownMenuGroup = MenuPrimitive.Group;

function MenuContent({
  className,
  side = "bottom",
  align = "start",
  sideOffset = 6,
  ...props
}: MenuPrimitive.Popup.Props &
  Pick<MenuPrimitive.Positioner.Props, "side" | "align" | "sideOffset">) {
  return (
    <MenuPrimitive.Portal>
      <MenuPrimitive.Positioner
        align={align}
        className="z-50"
        side={side}
        sideOffset={sideOffset}
      >
        <MenuPrimitive.Popup className={cn(card, className)} {...props}>
          <IconFill.Provider value="glyph">
            <Drill>{props.children as ReactNode}</Drill>
          </IconFill.Provider>
        </MenuPrimitive.Popup>
      </MenuPrimitive.Positioner>
    </MenuPrimitive.Portal>
  );
}

function DropdownMenuItem({ className, ...props }: MenuPrimitive.Item.Props) {
  return <MenuPrimitive.Item className={cn(row, className)} {...props} />;
}

function DropdownMenuLabel({
  className,
  ...props
}: MenuPrimitive.GroupLabel.Props) {
  return (
    <MenuPrimitive.GroupLabel
      className={cn(
        "text-muted px-2 pt-1 pb-1.5 text-xs font-medium",
        className
      )}
      {...props}
    />
  );
}

function DropdownMenuSeparator({
  className,
  ...props
}: MenuPrimitive.Separator.Props) {
  return <MenuPrimitive.Separator className={cn(line, className)} {...props} />;
}

// A row that opens a menu of its own beside it ("Move to folder ▸"). On a touch screen it drills in instead: the
// submenu takes the menu's place, at its width and where it was, under a "‹ Move to folder" row back; the menu opens
// at its top again next time.
const coarse = () =>
  typeof window !== "undefined" && matchMedia("(pointer: coarse)").matches;

// The menu's drill state, inside its popup, so it goes when the menu closes: the open submenu, and where it shows.
interface Drilled {
  into: (id: string | null) => void;
  open: string | null;
  slot: HTMLElement | null;
}
const Drilling = createContext<Drilled | null>(null);
// A submenu's id and its trigger's words, for the row back.
const Sub = createContext<{
  id: string;
  label: string;
  setLabel: (label: string) => void;
} | null>(null);

function Drill({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState<string | null>(null);
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  const [width, setWidth] = useState<number | undefined>(undefined);
  const here = useRef<HTMLDivElement | null>(null);
  const into = useCallback((id: string | null) => {
    // The menu keeps the width it had at its top.
    setWidth(
      id
        ? here.current?.parentElement?.getBoundingClientRect().width
        : undefined
    );
    setOpen(id);
  }, []);
  useEffect(() => {
    const popup = here.current?.parentElement;
    if (popup) {
      popup.style.width = width ? `${width}px` : "";
    }
  }, [width]);
  return (
    <Drilling.Provider value={{ open, into, slot }}>
      <div className={open ? "hidden" : "contents"} ref={here}>
        {children}
      </div>
      <div className="contents" ref={setSlot} />
    </Drilling.Provider>
  );
}

function DropdownMenuSub({
  children,
  ...props
}: MenuPrimitive.SubmenuRoot.Props) {
  const id = useId();
  const [label, setLabel] = useState("");
  if (!coarse()) {
    return (
      <MenuPrimitive.SubmenuRoot {...props}>
        {children}
      </MenuPrimitive.SubmenuRoot>
    );
  }
  return (
    <Sub.Provider value={{ id, label, setLabel }}>{children}</Sub.Provider>
  );
}

function DropdownMenuSubTrigger({
  className,
  children,
  ...props
}: MenuPrimitive.SubmenuTrigger.Props) {
  const sub = useContext(Sub);
  const drill = useContext(Drilling);
  const words = Children.toArray(children as ReactNode)
    .filter((c) => typeof c === "string")
    .join("")
    .trim();
  useEffect(() => sub?.setLabel(words), [sub, words]);
  const into = drill?.into;
  const subId = sub?.id;
  const drillIn = useCallback(() => subId && into?.(subId), [into, subId]);
  const chevron = <Icon className="ml-auto size-3.5!" name="chevron-right" />;
  if (sub && drill) {
    return (
      <MenuPrimitive.Item
        className={cn(row, className)}
        closeOnClick={false}
        onClick={drillIn}
      >
        {children as ReactNode}
        {chevron}
      </MenuPrimitive.Item>
    );
  }
  return (
    <MenuPrimitive.SubmenuTrigger
      className={cn(row, "data-popup-open:bg-menu-hover", className)}
      {...props}
    >
      {children}
      {chevron}
    </MenuPrimitive.SubmenuTrigger>
  );
}

// A submenu's rows: beside its row, or drilled in on a touch screen, where the menu's own card holds them (and scrolls).
function DropdownMenuContent(props: Parameters<typeof MenuContent>[0]) {
  const sub = useContext(Sub);
  const drill = useContext(Drilling);
  const into = drill?.into;
  const back = useCallback(() => into?.(null), [into]);
  if (!(sub && drill)) {
    return <MenuContent {...props} />;
  }
  if (drill.open !== sub.id || !drill.slot) {
    return null;
  }
  return createPortal(
    <>
      <MenuPrimitive.Item
        className={cn(row, "text-menu-icon")}
        closeOnClick={false}
        onClick={back}
      >
        <Icon className="size-3.5! rotate-180" name="chevron-right" />
        {sub.label.replace(TRAILING_ELLIPSIS_CHAR, "")}
      </MenuPrimitive.Item>
      {props.children as ReactNode}
    </>,
    drill.slot
  );
}

// In the iPhone app, beside a Copy: iOS's share sheet (the web view's navigator.share). Not shown anywhere else.
const canShare =
  inApp && typeof navigator !== "undefined" && "share" in navigator;
function ShareItem({ text, url }: { text?: string; url?: string }) {
  const share = useCallback(
    () => navigator.share({ text, url }).catch(() => undefined),
    [text, url]
  );
  return canShare ? (
    <DropdownMenuItem onClick={share}>
      <Icon name="arrow-up" />
      Share
    </DropdownMenuItem>
  ) : null;
}

export {
  Drill,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
  ShareItem,
};
