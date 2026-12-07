import { useSyncExternalStore } from "react";
import { post } from "./app-shell";
import type { Handed } from "./handed";
import { kindOf } from "./tokens";

// What the iPhone app's share sheet handed the page (lib/app-only.ts hears it): its files read from `zero-share://`,
// shown in the Share to Zero sheet (components/share-sheet.tsx), then handed to New task's or a task's composer.
// Loaded only in the app.

export interface Item {
  // Why it couldn't be read, said in the sheet.
  error?: string;
  file?: File;
  name: string;
  // An image's picture, a blob: URL (img-src takes blob:; never zero-share: itself).
  preview?: string;
  size: number;
  type: string;
}
export interface Share {
  id: string;
  items: Item[];
}

/** The app's list as the page takes it: each item with a name, its type and size where given. */
export function itemsOf(raw: unknown): Item[] {
  if (!Array.isArray(raw)) {
    return [];
  }
  return raw.flatMap((item) => {
    const { name, type, size } = (item ?? {}) as Record<string, unknown>;
    return typeof name === "string" && name
      ? [
          {
            name,
            type: typeof type === "string" ? type : "",
            size: typeof size === "number" ? size : 0,
          },
        ]
      : [];
  });
}

/** A file's address in the app: its name in the path, escaped. */
export const shareUrl = (id: string, name: string) =>
  `zero-share://${encodeURIComponent(id)}/${encodeURIComponent(name)}`;

// A plain GET, no headers, no credentials: the app answers from the share's folder.
export async function readItem(id: string, item: Item) {
  const answer = await fetch(shareUrl(id, item.name), {
    credentials: "omit",
  });
  if (!answer.ok) {
    throw new Error(`the app answered ${answer.status}`);
  }
  const blob = await answer.blob();
  return new File([blob], item.name, { type: item.type || blob.type });
}

// The shares open, the first one shown; a share told again (a reload, the app to front, each `ready`) is heard once.
let shares: Share[] = [];
const heard = new Set<string>();
const done = new Set<string>();
const told = new Set<() => void>();
const set = (next: Share[]) => {
  shares = next;
  for (const tell of told) {
    tell();
  }
};
const subscribe = (tell: () => void) => {
  told.add(tell);
  return () => {
    told.delete(tell);
  };
};
export const useShare = () =>
  useSyncExternalStore(
    subscribe,
    () => shares[0] ?? null,
    () => null
  );

// The app told the page has the files, or the user dropped them: it deletes its copy. Once per share.
function finish(id: string) {
  if (!done.has(id)) {
    done.add(id);
    post({ type: "shared", id });
  }
}

const update = (id: string, name: string, change: Partial<Item>) =>
  set(
    shares.map((s) =>
      s.id === id
        ? {
            ...s,
            items: s.items.map((i) =>
              i.name === name ? { ...i, ...change } : i
            ),
          }
        : s
    )
  );

const why = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** The app's `share`: its files read, each as it comes; once all are in hand (or failed), the app is told. */
export function offered(
  detail: { id?: unknown; items?: unknown },
  read = readItem
) {
  const { id } = detail;
  if (typeof id !== "string" || !id || heard.has(id)) {
    return;
  }
  heard.add(id);
  const items = itemsOf(detail.items);
  if (!items.length) {
    return finish(id);
  }
  set([...shares, { id, items }]);
  Promise.all(
    items.map((item) =>
      read(id, item).then(
        (file) =>
          update(id, item.name, {
            file,
            preview:
              kindOf(file.type) === "Image"
                ? URL.createObjectURL(file)
                : undefined,
          }),
        (e) => update(id, item.name, { error: why(e) })
      )
    )
  ).then(() => finish(id));
}

function close(id: string) {
  const share = shares.find((s) => s.id === id);
  // After the sheet has slid away with them.
  setTimeout(() => {
    for (const item of share?.items ?? []) {
      if (item.preview) {
        URL.revokeObjectURL(item.preview);
      }
    }
  }, 1000);
  set(shares.filter((s) => s.id !== id));
  finish(id);
}

/** Cancel: the share dropped, the app told. */
export const drop = (id: string) => close(id);

/** Its files read to `to`'s composer (a task's id, or "new"), which attaches them as its own. */
export function handTo(id: string, to: string) {
  const share = shares.find((s) => s.id === id);
  if (!share) {
    return;
  }
  close(id);
  const detail: Handed = {
    to,
    files: share.items.flatMap((i) => (i.file ? [i.file] : [])),
  };
  dispatchEvent(new CustomEvent("zero-hand", { detail }));
}
