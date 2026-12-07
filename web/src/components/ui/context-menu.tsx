import { ContextMenu as Primitive } from "@base-ui/react/context-menu";
import { cn } from "cn";
import {
  Children,
  type KeyboardEvent,
  type ReactElement,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { haptic, inApp } from "../../lib/app-shell";
import { openTab } from "../../lib/links";
import { appLink, opensIn, services } from "../../lib/open-with";
import {
  contentOf,
  imageName,
  type PageMenu as Offer,
  type Content as Offered,
  pageMenu,
} from "../../lib/page-menu";
import { useSlackWorkspaces } from "./anchor";
import {
  Drill,
  DropdownMenuItem,
  DropdownMenuSeparator,
} from "./dropdown-menu";
import { Icon, IconFill } from "./icon";
import { card } from "./look";

const DATA_BLOB = /^(?<scheme>data|blob):/u;

// A trigger's events, with Base UI's own handler they may stop.
type Opening = Parameters<
  NonNullable<Primitive.Trigger.Props["onContextMenu"]>
>[0];
type Touching = Parameters<
  NonNullable<Primitive.Trigger.Props["onTouchStart"]>
>[0];

// Zero's own menu where the browser's would show: a row's ⋯ items at the pointer (RowMenu), and the page's own for
// fields (PageMenu). Selected words, a link, an image get their items in either, above a row's own. The items are
// dropdown-menu.tsx's: Base UI's context menu is made of the same menu parts. Shift with the right button keeps the
// browser's menu.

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
          <IconFill.Provider value="glyph">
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
 * A row's menu on right-click, Shift+F10, and a long press on touch: `items`, its ⋯ menu's, under what the click is
 * on (selected words, an image). `text` for text a long press must select (a message, a pad), whose links are its
 * content too (a row's own link is the row). `onOpen` hears where the click was. The row is `children`.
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
  const [content, setContent] = useState<Offered | null>(null);
  const opening = useCallback(
    (e: Opening) => {
      const target = e.target as Element;
      // React's events cross portals: a right-click in a dialog or menu this row opened isn't the row's. A field's
      // is the page menu's.
      const { offer } = read(target);
      if (!e.currentTarget.contains(target) || offer?.kind === "field") {
        return e.preventBaseUIHandler();
      }
      const under =
        offer?.kind === "content"
          ? contentOf({
              selected: offer.text ?? "",
              href: text ? offer.href : null,
              image: offer.image,
            })
          : null;
      setContent(under);
      onOpen?.(target, e.currentTarget);
    },
    [text, onOpen]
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
        data-row-menu={text ? undefined : ""}
        onContextMenu={opening}
        onKeyDown={keyboard}
        onTouchStart={touching}
        // A Skeleton's walk (Skullet) hands the row on as an array of one: Base UI takes an element only.
        render={Children.toArray(children)[0] as ReactElement}
        // Base UI turns the callout off on its triggers, inherited: text a long press selects keeps the phone's.
        style={text ? { WebkitTouchCallout: "inherit" } : undefined}
      />
      <Content>
        {content ? (
          <>
            <ContentItems content={content} />
            <DropdownMenuSeparator />
          </>
        ) : null}
        {items}
      </Content>
    </Primitive.Root>
  );
}

const stopTouch = (e: Touching) => e.preventBaseUIHandler();

const copy = (text: string) =>
  navigator.clipboard?.writeText(text).catch(() => undefined);

// As PNG, the one image type every browser's clipboard takes. The promise handed over at once keeps the click's
// permission while the image is drawn.
function copyImage(src: string) {
  const png = new Promise<Blob>((done, fail) => {
    const image = new Image();
    image.crossOrigin = "anonymous";
    image.onload = () => {
      const canvas = Object.assign(document.createElement("canvas"), {
        width: image.naturalWidth,
        height: image.naturalHeight,
      });
      canvas.getContext("2d")?.drawImage(image, 0, 0);
      canvas.toBlob(
        (blob) => (blob ? done(blob) : fail(new Error("no image"))),
        "image/png"
      );
    };
    image.onerror = fail;
    image.src = src;
  });
  navigator.clipboard
    ?.write([new ClipboardItem({ "image/png": png })])
    .catch(() => undefined);
}

// Another site's image: fetched first, as the browser ignores `download` across origins and would leave the app for
// it; one that site won't hand over opens in a new tab.
async function saveImage({ src, name }: { src: string; name: string }) {
  const own =
    DATA_BLOB.test(src) ||
    new URL(src, location.href).origin === location.origin;
  const href = own
    ? src
    : await fetch(src)
        .then((r) => (r.ok ? r.blob() : Promise.reject()))
        .then(
          (b) => URL.createObjectURL(b),
          () => null
        );
  if (!href) {
    return openTab(src);
  }
  Object.assign(document.createElement("a"), { href, download: name }).click();
  if (!own) {
    setTimeout(() => URL.revokeObjectURL(href), 10_000);
  }
}

// What the click is on, the browser's own items for it.
function ContentItems({ content }: { content: Offered }) {
  const { text, href, image } = content;
  const copyText = useCallback(() => text && copy(text), [text]);
  const open = useCallback(() => href && openTab(href), [href]);
  // A service the user opens in its app: its app first, the browser after.
  const slack = useSlackWorkspaces();
  const found = href && !inApp ? appLink(href, slack) : null;
  const app = found && opensIn(found.service) === "app" ? found : null;
  const openApp = useCallback(() => app && location.assign(app.href), [app]);
  const copyLink = useCallback(() => href && copy(href), [href]);
  const copyIt = useCallback(() => image && copyImage(image.src), [image]);
  const save = useCallback(() => image && saveImage(image), [image]);
  return (
    <>
      {text ? (
        <DropdownMenuItem onClick={copyText}>
          <Icon name="copy" />
          Copy
        </DropdownMenuItem>
      ) : null}
      {href ? (
        <>
          {/* The iPhone app has no tabs: a tapped link opens in Safari. */}
          {app ? (
            <DropdownMenuItem onClick={openApp}>
              <Icon name="arrow-up-right" />
              {services[app.service].item}
            </DropdownMenuItem>
          ) : null}
          {inApp ? null : (
            <DropdownMenuItem onClick={open}>
              <Icon name={app ? "globe" : "arrow-up-right"} />
              {app ? "Open in browser" : "Open in new tab"}
            </DropdownMenuItem>
          )}
          <DropdownMenuItem onClick={copyLink}>
            <Icon name="link" />
            Copy link
          </DropdownMenuItem>
        </>
      ) : null}
      {image ? (
        <>
          <DropdownMenuItem onClick={copyIt}>
            <Icon name="image" />
            Copy image
          </DropdownMenuItem>
          <DropdownMenuItem onClick={save}>
            <Icon name="download" />
            Save image
          </DropdownMenuItem>
        </>
      ) : null}
    </>
  );
}

// What the page's menu works on: the field, and its selection as it was at the right-click (the menu takes the focus).
interface Field {
  element: HTMLInputElement | HTMLTextAreaElement | HTMLElement;
  end: number | null;
  start: number | null;
}
interface Opened {
  field: Field | null;
  offer: NonNullable<Offer>;
  paste: boolean;
}

const TEXT = /^(?<type>text|search|email|url|tel|password|number)$/u;

// A link drawn to open its app keeps its web address for the menu.
function hrefOf(target: Element) {
  const link = target.closest<HTMLAnchorElement>("a[href]");
  return link ? (link.dataset.web ?? link.href) : null;
}

function read(target: Element): { offer: Offer; field: Field | null } {
  const element = target.closest<HTMLElement>(
    "input, textarea, [contenteditable]:not([contenteditable='false'])"
  );
  // A text field, not a checkbox's or a button's input.
  const input =
    element instanceof HTMLInputElement && !TEXT.test(element.type)
      ? null
      : element;
  const box =
    input instanceof HTMLInputElement || input instanceof HTMLTextAreaElement
      ? input
      : null;
  // selectionStart is null on an e-mail or number field: no selection to copy there.
  const start = box?.selectionStart ?? null;
  const end = box?.selectionEnd ?? null;
  const selection = getSelection();
  const onIt = !!selection?.rangeCount && selection.containsNode(target, true);
  const picture = target.closest("img");
  let selected = onIt ? String(selection) : "";
  if (box) {
    selected =
      start !== null && end !== null ? box.value.slice(start, end) : "";
  }
  const fieldKind = box?.type === "password" ? "password" : "text";
  const offer = pageMenu({
    field: input ? fieldKind : null,
    readOnly: !!box?.readOnly || !!box?.disabled,
    selected,
    href: hrefOf(target),
    image: picture
      ? {
          src: picture.currentSrc || picture.src,
          name: imageName(picture.alt, picture.currentSrc || picture.src),
        }
      : null,
  });
  return { offer, field: input ? { element: input, start, end } : null };
}

// The command in the field as the user left it: focus and selection back first, so React's state and undo follow.
function inField(field: Field, run: () => void) {
  const { element, start, end } = field;
  element.focus();
  if (
    (element instanceof HTMLInputElement ||
      element instanceof HTMLTextAreaElement) &&
    start !== null &&
    end !== null
  ) {
    element.setSelectionRange(start, end);
  }
  if (
    document.activeElement === element ||
    element.contains(document.activeElement)
  ) {
    run();
  }
}

const clipboardRead = async () => {
  if (!navigator.clipboard?.readText) {
    return false;
  }
  try {
    return (
      (
        await navigator.permissions.query({
          name: "clipboard-read" as PermissionName,
        })
      ).state !== "denied"
    );
  } catch {
    // Firefox and Safari don't know the permission: they ask at the paste.
    return true;
  }
};

/** The page's own menu around the app: fields, selected words, links, images; elsewhere none, the browser's neither. */
export function PageMenu({ children }: { children: ReactNode }) {
  const [opened, setOpened] = useState<Opened | null>(null);
  const touched = useRef<boolean>(false);
  useEffect(() => {
    const pointer = (e: PointerEvent) => {
      touched.current = e.pointerType === "touch";
    };
    // First of all: Shift keeps the browser's menu, and so does a long press on touch outside a row (selecting words, a
    // link's preview). Everywhere else never the browser's, the portals (dialogs, open menus) too: ours, or none.
    const pass = (e: MouseEvent) => {
      const row = (e.target as Element).closest?.("[data-row-menu]");
      if (e.shiftKey || (touched.current && !row)) {
        e.stopPropagation();
      } else {
        e.preventDefault();
      }
    };
    addEventListener("pointerdown", pointer, true);
    addEventListener("contextmenu", pass, true);
    return () => {
      removeEventListener("pointerdown", pointer, true);
      return removeEventListener("contextmenu", pass, true);
    };
  }, []);
  const pageOpening = useCallback((e: Opening) => {
    // A row that passed a field's click on (preventBaseUIHandler) marked this same event: cleared, so this menu
    // still opens for it.
    (e as { baseUIHandlerPrevented?: boolean }).baseUIHandlerPrevented = false;
    const { offer: offered, field: fieldAt } = read(e.target as Element);
    if (!offered) {
      return e.preventBaseUIHandler();
    }
    setOpened({ offer: offered, field: fieldAt, paste: false });
    if (offered.kind === "field" && offered.paste) {
      clipboardRead().then((paste) => setOpened((o) => o && { ...o, paste }));
    }
  }, []);
  const offer = opened?.offer;
  const field = opened?.field;
  const cut = useCallback(
    () => field && inField(field, () => document.execCommand("cut")),
    [field]
  );
  const copyField = useCallback(
    () => field && inField(field, () => document.execCommand("copy")),
    [field]
  );
  const pasteIn = useCallback(
    () =>
      field &&
      navigator.clipboard.readText().then(
        (text) =>
          inField(field, () => document.execCommand("insertText", false, text)),
        () => undefined
      ),
    [field]
  );
  const selectAll = useCallback(
    () =>
      field &&
      inField(field, () =>
        field.element instanceof HTMLInputElement ||
        field.element instanceof HTMLTextAreaElement
          ? field.element.select()
          : document.execCommand("selectAll")
      ),
    [field]
  );
  return (
    <Primitive.Root>
      <Primitive.Trigger
        onContextMenu={pageOpening}
        onTouchStart={stopTouch}
        render={<div className="contents" />}
        // Not for the whole page: links keep their preview, words their Copy, on a phone.
        style={{ WebkitTouchCallout: "inherit" }}
      >
        {children}
      </Primitive.Trigger>
      <Content className="min-w-44">
        {offer?.kind === "field" && field && (
          <>
            <DropdownMenuItem disabled={!offer.cut} onClick={cut}>
              <Icon name="scissors" />
              Cut
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!offer.copy} onClick={copyField}>
              <Icon name="copy" />
              Copy
            </DropdownMenuItem>
            <DropdownMenuItem
              disabled={!(offer.paste && opened?.paste)}
              onClick={pasteIn}
            >
              <Icon name="clipboard-arrow-in" />
              Paste
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem onClick={selectAll}>
              <Icon name="select-area" />
              Select all
            </DropdownMenuItem>
          </>
        )}
        {offer?.kind === "content" && <ContentItems content={offer} />}
      </Content>
    </Primitive.Root>
  );
}
