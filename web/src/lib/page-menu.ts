// What the page's own menu offers where no row or message has a menu of its own (ui/context-menu.tsx): a text field's
// Cut, Copy, Paste and Select all; selected words' Copy; a link's Copy link and Open in new tab; elsewhere nothing,
// and no browser menu either.

/** What was under the pointer, as plain facts. */
export type Under = {
  /** A text field or editable text: its kind, "password" for a password field (nothing of it to copy). */
  field: "text" | "password" | null;
  readOnly: boolean;
  /** The words selected on the page, when the click is on them. */
  selected: string;
  href: string | null;
};

export type PageMenu =
  | { kind: "field"; cut: boolean; copy: boolean; paste: boolean }
  | { kind: "selection"; text: string }
  | { kind: "link"; href: string }
  | null;

/** A field first, then selected words, then a link; nothing else gets a menu. */
export function pageMenu(under: Under): PageMenu {
  if (under.field) {
    const words = under.field === "text" && !!under.selected;
    return { kind: "field", cut: words && !under.readOnly, copy: words, paste: !under.readOnly };
  }
  if (under.selected.trim()) return { kind: "selection", text: under.selected };
  if (under.href) return { kind: "link", href: under.href };
  return null;
}
