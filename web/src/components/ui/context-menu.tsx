import { ContextMenu as Primitive } from "@base-ui/react/context-menu";
import { cn } from "cn";
import { Children, type KeyboardEvent, type ReactElement, type ReactNode, useEffect, useRef, useState } from "react";
import { type PageMenu as Offer, pageMenu } from "../../lib/page-menu";
import { Drill, DropdownMenuItem, DropdownMenuSeparator } from "./dropdown-menu";
import { card } from "./look";

// Zero's own menu where the browser's would show: a row's ⋯ items at the pointer (RowMenu), and the page's own for
// fields, selected words and links (PageMenu). The items are dropdown-menu.tsx's: Base UI's context menu is made of
// the same menu parts, so a ⋯ menu's items draw in either. Shift with the right button keeps the browser's menu.

function Content({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <Primitive.Portal>
      <Primitive.Positioner className="z-50">
        <Primitive.Popup className={cn(card, className)}>
          <Drill>{children}</Drill>
        </Primitive.Popup>
      </Primitive.Positioner>
    </Primitive.Portal>
  );
}

// Shift+F10 and the context-menu key on a focused row: its menu, under the row's start.
function keyboard(e: KeyboardEvent<HTMLElement>) {
  // Keys in a menu or dialog the row opened (React's events cross portals) aren't the row's.
  if ((e.key !== "ContextMenu" && !(e.shiftKey && e.key === "F10")) || !e.currentTarget.contains(e.target as Node)) return;
  e.preventDefault();
  const at = e.currentTarget.getBoundingClientRect();
  e.currentTarget.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2, clientX: at.left + 12, clientY: at.bottom }));
}

/**
 * A row's menu on right-click, Shift+F10, and a long press on touch: `items`, its ⋯ menu's. `touch` false for text a
 * long press must select (a message). The row is `children`, given the trigger's handlers. `pass`, asked as it opens:
 * true leaves the click to the page's menu (a link in a message).
 */
export function RowMenu({ items, children, touch = true, pass }: { items: ReactNode; children: ReactElement; touch?: boolean; pass?: (target: Element, row: HTMLElement) => boolean }) {
  return (
    <Primitive.Root>
      <Primitive.Trigger
        // A Skeleton's walk (Skullet) hands the row on as an array of one: Base UI takes an element only.
        render={Children.toArray(children)[0] as ReactElement}
        data-row-menu={touch ? "" : undefined}
        // Base UI turns the callout off on its triggers, inherited: text a long press selects keeps the phone's.
        style={touch ? undefined : { WebkitTouchCallout: "inherit" }}
        onKeyDown={keyboard}
        onTouchStart={(e) => touch || e.preventBaseUIHandler()}
        // React's events cross portals: a right-click in a dialog or menu this row opened isn't the row's.
        onContextMenu={(e) => (!e.currentTarget.contains(e.target as Node) || pass?.(e.target as Element, e.currentTarget)) && e.preventBaseUIHandler()}
      />
      <Content>{items}</Content>
    </Primitive.Root>
  );
}

// What the page's menu works on: the field, and its selection as it was at the right-click (the menu takes the focus).
type Field = { element: HTMLInputElement | HTMLTextAreaElement | HTMLElement; start: number | null; end: number | null };
type Opened = { offer: NonNullable<Offer>; field: Field | null; paste: boolean };

const TEXT = /^(text|search|email|url|tel|password|number)$/;

function read(target: Element): { offer: Offer; field: Field | null } {
  const element = target.closest<HTMLElement>("input, textarea, [contenteditable]:not([contenteditable='false'])");
  const input = element instanceof HTMLInputElement ? (TEXT.test(element.type) ? element : null) : element;
  const box = input instanceof HTMLInputElement || input instanceof HTMLTextAreaElement ? input : null;
  // selectionStart is null on an e-mail or number field: no selection to copy there.
  const start = box?.selectionStart ?? null;
  const end = box?.selectionEnd ?? null;
  const selection = getSelection();
  const onIt = !!selection?.rangeCount && selection.containsNode(target, true);
  const selected = box ? (start !== null && end !== null ? box.value.slice(start, end) : "") : onIt ? String(selection) : "";
  const offer = pageMenu({
    field: input ? (box?.type === "password" ? "password" : "text") : null,
    readOnly: !!box?.readOnly || !!box?.disabled,
    selected,
    href: target.closest<HTMLAnchorElement>("a[href]")?.href ?? null,
  });
  return { offer, field: input ? { element: input, start, end } : null };
}

// The command in the field as the user left it: focus and selection back first, so React's state and undo follow.
function inField(field: Field, run: () => void) {
  const { element, start, end } = field;
  element.focus();
  if ((element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement) && start !== null && end !== null) element.setSelectionRange(start, end);
  if (document.activeElement === element || element.contains(document.activeElement)) run();
}

const clipboardRead = async () => {
  if (!navigator.clipboard?.readText) return false;
  try {
    return (await navigator.permissions.query({ name: "clipboard-read" as PermissionName })).state !== "denied";
  } catch {
    // Firefox and Safari don't know the permission: they ask at the paste.
    return true;
  }
};

/** The page's own menu around the app: fields, selected words and links; elsewhere none, the browser's neither. */
export function PageMenu({ children }: { children: ReactNode }) {
  const [opened, setOpened] = useState<Opened | null>(null);
  const touched = useRef(false);
  useEffect(() => {
    const pointer = (e: PointerEvent) => void (touched.current = e.pointerType === "touch");
    // First of all: Shift keeps the browser's menu, and so does a long press on touch outside a row (selecting words, a
    // link's preview). Everywhere else never the browser's, the portals (dialogs, open menus) too: ours, or none.
    const pass = (e: MouseEvent) => {
      const row = (e.target as Element).closest?.("[data-row-menu]");
      if (e.shiftKey || (touched.current && !row)) e.stopPropagation();
      else e.preventDefault();
    };
    addEventListener("pointerdown", pointer, true);
    addEventListener("contextmenu", pass, true);
    return () => (removeEventListener("pointerdown", pointer, true), removeEventListener("contextmenu", pass, true));
  }, []);
  const offer = opened?.offer;
  const field = opened?.field;
  const copy = (text: string) => navigator.clipboard?.writeText(text).catch(() => {});
  return (
    <Primitive.Root>
      <Primitive.Trigger
        render={<div className="contents" />}
        // Not for the whole page: links keep their preview, words their Copy, on a phone.
        style={{ WebkitTouchCallout: "inherit" }}
        onTouchStart={(e) => e.preventBaseUIHandler()}
        onContextMenu={(e) => {
          // A row or the pad's text that passed the click on (preventBaseUIHandler) marked this same event: cleared, so
          // this menu still opens for it.
          (e as { baseUIHandlerPrevented?: boolean }).baseUIHandlerPrevented = false;
          const { offer, field } = read(e.target as Element);
          if (!offer) return e.preventBaseUIHandler();
          setOpened({ offer, field, paste: false });
          if (offer.kind === "field" && offer.paste) clipboardRead().then((paste) => setOpened((o) => o && { ...o, paste }));
        }}
      >
        {children}
      </Primitive.Trigger>
      <Content className="min-w-44">
        {offer?.kind === "field" && field && (
          <>
            <DropdownMenuItem disabled={!offer.cut} onClick={() => inField(field, () => document.execCommand("cut"))}>
              Cut
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!offer.copy} onClick={() => inField(field, () => document.execCommand("copy"))}>
              Copy
            </DropdownMenuItem>
            <DropdownMenuItem
              disabled={!offer.paste || !opened?.paste}
              onClick={() => navigator.clipboard.readText().then((text) => inField(field, () => document.execCommand("insertText", false, text)), () => {})}
            >
              Paste
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem
              onClick={() => inField(field, () => (field.element instanceof HTMLInputElement || field.element instanceof HTMLTextAreaElement ? field.element.select() : document.execCommand("selectAll")))}
            >
              Select all
            </DropdownMenuItem>
          </>
        )}
        {offer?.kind === "selection" && <DropdownMenuItem onClick={() => copy(offer.text)}>Copy</DropdownMenuItem>}
        {offer?.kind === "link" && (
          <>
            <DropdownMenuItem onClick={() => copy(offer.href)}>Copy link</DropdownMenuItem>
            <DropdownMenuItem onClick={() => open(offer.href, "_blank", "noopener")}>Open in new tab</DropdownMenuItem>
          </>
        )}
      </Content>
    </Primitive.Root>
  );
}
