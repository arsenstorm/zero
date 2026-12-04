// The conversation's outline (the Mac's MessageRail): a tick for each message of the user's, from zerod's `outline`.

import { from } from "./words";
import type { Item } from "./zero";

export interface Mark {
  id: string;
  text: string;
  answer?: string | null;
}

// zerod's cut (pages.rs `outline`): characters, not UTF-16 units.
const cut = (text: string, n: number) => [...text].slice(0, n).join("");

// The outline as read, kept and brought up to date from the items the page holds. `closed`: whether the last mark's turn
// has ended (its answer in, or a message after it), so a later final answer isn't its; undefined while unknown.
export interface Outline {
  marks: Mark[];
  closed?: boolean;
}

// The kept outline after the items held now. They are the conversation's newest, unbroken (zero.ts keep), so with the
// last mark among them it's rebuilt from there; without it (a task Zero and its workers drive: no message of the
// user's in the last 40) every message of the user's held is newer than it. Null: read it again (a final answer that
// may be the last mark's turn's, or a mark held twice). `read`: just read, zerod's word on what it holds stands.
export function extend(
  kept: Outline,
  items: Item[],
  read = false
): Outline | null {
  const last = kept.marks.at(-1);
  const at = last ? items.findIndex((i) => i.id === last.id) : -1;
  if (at >= 0) {
    return walk(kept.marks.slice(0, -1), false, items.slice(at), read);
  }
  const known = new Set(kept.marks.map((m) => m.id));
  if (items.some((i) => known.has(i.id))) {
    return null;
  }
  let open: boolean | undefined = false;
  if (last && (last.answer === null || last.answer === undefined)) {
    open = kept.closed === undefined ? undefined : !kept.closed;
  }
  return walk(kept.marks, open, items, read);
}

// zerod's rules (pages.rs `outline`): a mark for each message of the user's, its answer the first final answer before
// the next message of anyone's; Zero's messages make no mark. `open`: the last mark's turn on, undefined if unknown.
function walk(
  marks: Mark[],
  wasOpen: boolean | undefined,
  items: Item[],
  read: boolean
): Outline | null {
  let open = wasOpen;
  const out = [...marks];
  for (const { id, kind } of items) {
    if (kind.type === "user") {
      open = !from(kind.text);
      if (open) {
        out.push({ id, text: cut(kind.text, 300), answer: null });
      }
    } else if (kind.type === "agent" && kind.finalAnswer && open !== false) {
      if (open === undefined && !read) {
        return null;
      }
      const last = out.at(-1);
      if (open && last) {
        out[out.length - 1] = { ...last, answer: cut(kind.text, 400) };
      }
      open = false;
    }
  }
  return { marks: out, closed: open === undefined ? undefined : !open };
}

// Ten px apart, down to seven when there are many; past that, each tick stands for a run of messages, and moving
// within a tick's zone goes through its run. `height`: the rail's; the ticks take 80% of it, centred.
export function layout(count: number, height: number) {
  const room = height * 0.8;
  const stride = Math.max(1, Math.ceil((count * 7) / Math.max(room, 1)));
  const groups: [number, number][] = [];
  for (let start = 0; start < count; start += stride) {
    groups.push([start, Math.min(start + stride, count)]);
  }
  const pitch = Math.max(7, Math.min(10, room / Math.max(groups.length, 1)));
  const top = (height - pitch * groups.length) / 2;
  return { groups, pitch, top };
}

// Under the pointer at `y`: the tick (its index in `groups`) and the message of its run, or null off the ticks.
export function pointAt(
  y: number,
  { groups, pitch, top }: ReturnType<typeof layout>
) {
  if (
    !groups.length ||
    y < top - pitch ||
    y > top + pitch * (groups.length + 1)
  ) {
    return null;
  }
  const tick = Math.min(
    Math.max(Math.floor((y - top) / pitch), 0),
    groups.length - 1
  );
  const [start, end] = groups[tick];
  const within = Math.min(
    Math.max((y - (top + pitch * tick)) / pitch, 0),
    0.999
  );
  return { tick, mark: start + Math.floor(within * (end - start)) };
}
