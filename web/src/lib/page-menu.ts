const FILE_EXTENSION = /\.\w{2,5}$/u;

// What Zero's own menus offer in place of the browser's (ui/context-menu.tsx): a text field's Cut, Copy, Paste and
// Select all; otherwise what's under the pointer (selected words' Copy, a link's Open in new tab and Copy link, an
// image's Copy image and Save image), above a row's own items when it has a menu; elsewhere nothing, and no browser
// menu either.

export interface Image {
  src: string;
  name: string;
}

/** What was under the pointer, as plain facts. */
export interface Under {
  /** A text field or editable text: its kind, "password" for a password field (nothing of it to copy). */
  field: "text" | "password" | null;
  readOnly: boolean;
  /** The words selected on the page, when the click is on them. */
  selected: string;
  href: string | null;
  image: Image | null;
}

/** Selected words, a link, an image: any of them, or none (then null). */
export interface Content {
  text: string | null;
  href: string | null;
  image: Image | null;
}

export type PageMenu =
  | { kind: "field"; cut: boolean; copy: boolean; paste: boolean }
  | ({ kind: "content" } & Content)
  | null;

/** What's under the pointer, outside a field: null when there's nothing. */
export function contentOf({
  selected,
  href,
  image,
}: Pick<Under, "selected" | "href" | "image">): Content | null {
  const text = selected.trim() ? selected : null;
  return text || href || image ? { text, href, image } : null;
}

/** A field first (its commands only); then what's under the pointer; nothing else gets a menu. */
export function pageMenu(under: Under): PageMenu {
  if (under.field) {
    const words = under.field === "text" && !!under.selected;
    return {
      kind: "field",
      cut: words && !under.readOnly,
      copy: words,
      paste: !under.readOnly,
    };
  }
  const content = contentOf(under);
  return content && { kind: "content", ...content };
}

/** A file name for Save image: its alt when it names a file, else the address's last part, else "image". */
export function imageName(alt: string, src: string) {
  if (FILE_EXTENSION.test(alt)) {
    return alt;
  }
  const last =
    src.startsWith("data:") || src.startsWith("blob:")
      ? ""
      : (new URL(src, "http://x").pathname.split("/").pop() ?? "");
  return last || "image";
}
