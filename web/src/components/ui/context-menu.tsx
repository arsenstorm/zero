import { ContextMenu as Primitive } from "@base-ui/react/context-menu";
import { cn } from "cn";
import {
  Children,
  type KeyboardEvent,
  type ReactElement,
  type ReactNode,
  useCallback,
  useEffect,
} from "react";
import { haptic, inApp } from "../../lib/app-shell";
import { browserMenu } from "../../lib/browser-menu";
import { Drill } from "./dropdown-menu";
import { IconFill } from "./icon";
import { card } from "./look";

// A trigger's events, with Base UI's own handler they may stop.
type Opening = Parameters<
  NonNullable<Primitive.Trigger.Props["onContextMenu"]>
>[0];
type Touching = Parameters<
  NonNullable<Primitive.Trigger.Props["onTouchStart"]>
>[0];

// Zero's own menu on a row: its ⋯ items at the pointer (RowMenu). Selected words, a text field, a link or picture
// keep the browser's own menu (lib/browser-menu.ts decides, in PageMenu), and so does Shift with the right button. The
// items are dropdown-menu.tsx's: Base UI's context menu is made of the same menu parts.

function Content({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <Primitive.Portal>
      <Primitive.Positioner className="z-50">
        <Primitive.Popup className={cn(card, className)}>
          <IconFill.Provider value="outline">
            <Drill>{children}</Drill>
          </IconFill.Provider>
        </Primitive.Popup>
      </Primitive.Positioner>
    </Primitive.Portal>
  );
}

// Shift+F10 and the context-menu key on a focused row: its menu, under the row's start.
function keyboard(e: KeyboardEvent<HTMLElement>) {
  // Keys in a menu or dialog the row opened (React's events cross portals) aren't the row's.
  if (
    (e.key !== "ContextMenu" && !(e.shiftKey && e.key === "F10")) ||
    !e.currentTarget.contains(e.target as Node)
  ) {
    return;
  }
  e.preventDefault();
  const at = e.currentTarget.getBoundingClientRect();
  e.currentTarget.dispatchEvent(
    new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      button: 2,
      clientX: at.left + 12,
      clientY: at.bottom,
    })
  );
}

// A menu a long press opened: the tick a native one gives, and no words left selected under it.
function byFinger(open: boolean, details: { event?: Event }) {
  if (open && details.event?.type.startsWith("touch")) {
    haptic("medium");
    getSelection()?.removeAllRanges();
  }
}

/**
 * A row's menu on right-click, Shift+F10, and a long press on touch: `items`, its ⋯ menu's. `text` for text a long
 * press must select (a message, a pad), whose links and pictures keep the browser's menu (a row's own link is the row). `onOpen` hears where the click was. The row is `children`.
 */
export function RowMenu({
  items,
  children,
  text = false,
  onOpen,
}: {
  items: ReactNode;
  children: ReactElement;
  text?: boolean;
  onOpen?: (target: Element, row: HTMLElement) => void;
}) {
  const opening = useCallback(
    (e: Opening) => {
      const target = e.target as Element;
      // React's events cross portals: a right-click in a dialog or menu this row opened isn't the row's.
      if (!e.currentTarget.contains(target)) {
        return e.preventBaseUIHandler();
      }
      onOpen?.(target, e.currentTarget);
    },
    [onOpen]
  );
  // A long press opens it too. Words to select keep the phone's own long press, but in the app a message's opens the
  // menu, as a native app's would (its words still select in a field). Opened by a finger: a tick, and no selection.
  const touching = useCallback(
    (e: Touching) => {
      const editing = (e.target as Element).closest(
        "[contenteditable], input, textarea"
      );
      if (text && !(inApp && !editing)) {
        e.preventBaseUIHandler();
      }
    },
    [text]
  );
  return (
    <Primitive.Root onOpenChange={byFinger}>
      <Primitive.Trigger
        data-row-menu={text ? "text" : "row"}
        onContextMenu={opening}
        onKeyDown={keyboard}
        onTouchStart={touching}
        // A Skeleton's walk (Skullet) hands the row on as an array of one: Base UI takes an element only.
        render={Children.toArray(children)[0] as ReactElement}
        // Base UI turns the callout off on its triggers, inherited: text a long press selects keeps the phone's.
        style={text ? { WebkitTouchCallout: "inherit" } : undefined}
      />
      <Content>{items}</Content>
    </Primitive.Root>
  );
}

// The page's selection as it was when the right button went down: the browser may select the word under it before
// the menu opens.
interface Held {
  ranges: Range[];
  text: string;
}
function hold(): Held {
  const now = getSelection();
  const ranges: Range[] = [];
  for (let i = 0; i < (now?.rangeCount ?? 0); i += 1) {
    ranges.push((now as Selection).getRangeAt(i).cloneRange());
  }
  return { ranges, text: String(now ?? "") };
}
const picked = ({ ranges, text }: Held) => ({
  isCollapsed: !text,
  rangeCount: ranges.length,
  getRangeAt: (i: number) => ranges[i] as Range,
  toString: () => text,
});
// Zero's menu opening on a row leaves the selection as it was.
function putBack({ ranges, text }: Held) {
  const now = getSelection();
  if (!now || String(now) === text) {
    return;
  }
  now.removeAllRanges();
  for (const r of ranges) {
    now.addRange(r);
  }
}

/** Around the app: the browser's own menu where lib/browser-menu.ts says, and off a row; a row's own (RowMenu) on it. */
export function PageMenu({ children }: { children: ReactNode }) {
  useEffect(() => {
    let touched = false;
    let before: Held | null = null;
    const pointer = (e: PointerEvent) => {
      touched = e.pointerType === "touch";
      before = e.button === 2 ? hold() : null;
    };
    // First of all, before any row hears it: the browser's menu is stopped from reaching Zero's.
    const pass = (e: MouseEvent) => {
      const target = e.target as Element;
      const held = before ?? hold();
      before = null;
      const row = target.closest?.("[data-row-menu]");
      const browsers =
        e.shiftKey ||
        !row ||
        (touched && row.getAttribute("data-row-menu") === "text") ||
        browserMenu(target, picked(held), e.clientX, e.clientY);
      if (browsers) {
        e.stopPropagation();
        return;
      }
      e.preventDefault();
      putBack(held);
    };
    addEventListener("pointerdown", pointer, true);
    addEventListener("contextmenu", pass, true);
    return () => {
      removeEventListener("pointerdown", pointer, true);
      removeEventListener("contextmenu", pass, true);
    };
  }, []);
  return children;
}
