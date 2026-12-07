import { useCallback } from "react";
import { inApp } from "../../lib/app-shell";
import { openTab } from "../../lib/links";
import { appLink, opensIn, services } from "../../lib/open-with";
import type {
  PageMenu as Offer,
  Content as Offered,
} from "../../lib/page-menu";
import { useSlackWorkspaces } from "./anchor";
import type { Field } from "./context-menu";
import { DropdownMenuItem, DropdownMenuSeparator } from "./dropdown-menu";
import { Icon } from "./icon";

// The right-click menus' items (context-menu.tsx has the menus): out of the first load.

const DATA_BLOB = /^(?<scheme>data|blob):/u;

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
export function ContentItems({ content }: { content: Offered }) {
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

type FieldOffer = Extract<NonNullable<Offer>, { kind: "field" }>;

// A field's own items: Cut, Copy, Paste, Select all, each on the field as the user left it.
export function FieldItems({
  offer,
  field,
  paste,
}: {
  offer: FieldOffer;
  field: Field;
  paste: boolean;
}) {
  const cut = useCallback(
    () => inField(field, () => document.execCommand("cut")),
    [field]
  );
  const copyField = useCallback(
    () => inField(field, () => document.execCommand("copy")),
    [field]
  );
  const pasteIn = useCallback(
    () =>
      navigator.clipboard.readText().then(
        (text) =>
          inField(field, () => document.execCommand("insertText", false, text)),
        () => undefined
      ),
    [field]
  );
  const selectAll = useCallback(
    () =>
      inField(field, () =>
        field.element instanceof HTMLInputElement ||
        field.element instanceof HTMLTextAreaElement
          ? field.element.select()
          : document.execCommand("selectAll")
      ),
    [field]
  );
  return (
    <>
      <DropdownMenuItem disabled={!offer.cut} onClick={cut}>
        <Icon name="scissors" />
        Cut
      </DropdownMenuItem>
      <DropdownMenuItem disabled={!offer.copy} onClick={copyField}>
        <Icon name="copy" />
        Copy
      </DropdownMenuItem>
      <DropdownMenuItem disabled={!(offer.paste && paste)} onClick={pasteIn}>
        <Icon name="clipboard-arrow-in" />
        Paste
      </DropdownMenuItem>
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={selectAll}>
        <Icon name="select-area" />
        Select all
      </DropdownMenuItem>
    </>
  );
}
