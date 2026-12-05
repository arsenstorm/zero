import {
  type MouseEvent,
  type PointerEvent,
  type RefObject,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { layout, type Mark, pointAt } from "../lib/outline";
import { firstLine, plain } from "../lib/plain";
import { yours } from "../lib/rewind";
import { type Item, zero } from "../lib/zero";
import { Anchor } from "./ui/anchor";
import { card } from "./ui/look";

// How long a tick is, by how far it is from the one under the pointer; the others rest at 10.
const lengths = [24, 17, 13];
// From the page's edge to the ticks; where the card begins.
const inset = 18;
const wide = inset + 40;

// The answer on the card as the Mac's: inline Markdown only (its links open, its code as code), on one run of lines.
const INLINE = ["a", "code", "del", "em", "strong"];
const gfm = [remarkGfm];
const inline: Components = {
  a: ({ node: _, ...rest }) => (
    <Anchor
      {...rest}
      className="text-ink font-medium underline underline-offset-[3px]"
      onClick={keepToLink}
    />
  ),
};
// A link's click opens the link, not the card's message.
const keepToLink = (e: MouseEvent) => e.stopPropagation();

// The user's newest message and the newest answer: the outline changes as either does.
const newest = (items: Item[]) =>
  `${yours(items).at(-1)?.id}:${items.findLast((i) => i.kind.type === "agent" && i.kind.finalAnswer)?.id}`;

const md =
  typeof window === "undefined"
    ? ({ matches: false } as MediaQueryList)
    : matchMedia("(min-width: 768px)");
const onWidth = (change: () => void) => {
  md.addEventListener?.("change", change);
  return () => md.removeEventListener?.("change", change);
};

// Every message of the user's, loaded or not (zerod's `outline`), down the conversation's left edge, as the Mac's
// MessageRail: a tick each (one for a run when there are many), bright for the turns on screen; under the pointer a
// card with the message and the answer it got; a click goes to it. Read again as a message is sent or an answer comes
// in (`newest` changes in the store).
export function MessageRail({
  session,
  scroller,
  go,
}: {
  session: string;
  scroller: RefObject<HTMLDivElement | null>;
  go: (id: string) => void;
}) {
  const [marks, setMarks] = useState<Mark[]>([]);
  const [box, setBox] = useState<HTMLDivElement | null>(null);
  const [height, setHeight] = useState(0);
  // The page's width, for where the card goes and how far the rail reaches: the Files panel opening changes it.
  const [page, setPage] = useState(0);
  const [visible, setVisible] = useState<Set<string>>(new Set());
  const [at, setAt] = useState<{ tick: number; mark: number } | null>(null);
  const onCard = useRef<boolean>(false);

  // Hidden below md (a phone): not read there at all.
  const shown = useSyncExternalStore(
    onWidth,
    () => md.matches,
    () => false
  );
  useEffect(() => {
    if (!shown) {
      return;
    }
    let live = true;
    let asked: string | null = null;
    const read = () => {
      const now = newest(zero.state.conversations[session]?.items ?? []);
      if (now === asked) {
        return;
      }
      asked = now;
      zero.outline(session).then(
        (got) => live && asked === now && setMarks(got),
        () => undefined
      );
    };
    read();
    const stop = zero.subscribe(read);
    return () => {
      live = false;
      stop();
    };
  }, [session, shown]);

  useEffect(() => {
    if (!box) {
      return;
    }
    const watch = new ResizeObserver(() => setHeight(box.clientHeight));
    watch.observe(box);
    return () => watch.disconnect();
  }, [box]);

  // On screen: each turn, from a message of the user's to the next, that reaches into the view.
  useEffect(() => {
    const el = scroller.current;
    if (!el || marks.length < 2) {
      return;
    }
    let frame = 0;
    const read = () => {
      frame = 0;
      const view = el.getBoundingClientRect();
      const starts = [
        ...el.querySelectorAll<HTMLElement>("[data-user][id]"),
      ].map((s) => [s.id, s.getBoundingClientRect().top] as const);
      const next = new Set(
        starts
          .filter(
            ([, top], i) =>
              top < view.bottom &&
              (starts[i + 1]?.[1] ?? Number.POSITIVE_INFINITY) > view.top
          )
          .map(([id]) => id)
      );
      setVisible((was) =>
        was.size === next.size && [...next].every((id) => was.has(id))
          ? was
          : next
      );
    };
    const soon = () => {
      frame ||= requestAnimationFrame(read);
    };
    soon();
    el.addEventListener("scroll", soon, { passive: true });
    const watch = new ResizeObserver(() => {
      setPage(el.clientWidth);
      return soon();
    });
    watch.observe(el);
    return () => {
      cancelAnimationFrame(frame);
      el.removeEventListener("scroll", soon);
      return watch.disconnect();
    };
  }, [scroller, marks]);

  // Only in the column's left margin, with 8 px to its words (they start 36 px into it): no tick covers them.
  const words = (page - Math.min(832, page)) / 2 + 36;
  const placed = useMemo(
    () => layout(marks.length, height),
    [marks.length, height]
  );
  const mark = at && marks[at.mark];
  const markId = mark ? mark.id : null;
  const open = useCallback(() => markId && go(markId), [markId, go]);
  // A moment to cross to the card; it stays while the pointer's on it.
  const leave = useCallback(
    () => setTimeout(() => !onCard.current && setAt(null), 200),
    []
  );
  const point = useCallback(
    (e: PointerEvent<HTMLDivElement>) =>
      !onCard.current &&
      setAt(
        pointAt(e.clientY - e.currentTarget.getBoundingClientRect().top, placed)
      ),
    [placed]
  );
  const enterCard = useCallback(() => {
    onCard.current = true;
  }, []);
  const leaveCard = useCallback(() => {
    onCard.current = false;
  }, []);
  if (!shown || marks.length < 2 || words < inset + lengths[0] + 8) {
    return null;
  }
  // In the margin left of the conversation's column where there's room, so it covers none of its words.
  const margin = (page - Math.min(832, page - 72)) / 2 - wide - 12;
  const width = Math.max(
    160,
    Math.min(320, Math.max(240, margin), page - wide - 12)
  );
  // It answers the pointer only left of the column's words.
  const reach = Math.min(wide, words);
  return (
    // A pointer's shortcut to messages that scrolling also reaches: hidden from screen readers, no stop for the keys.
    <div
      aria-hidden
      className="absolute top-10 bottom-10 left-0 z-10 max-md:hidden"
      data-rail
      onClick={open}
      onPointerLeave={leave}
      onPointerMove={point}
      ref={setBox}
      style={{ width: reach }}
    >
      {placed.groups.map(([start, end], tick) => {
        const distance = at ? Math.abs(at.tick - tick) : 3;
        const bright = at
          ? at.tick === tick
          : marks.slice(start, end).some((m) => visible.has(m.id));
        return (
          <span
            className="bg-ink absolute h-[1.5px] rounded-full transition-[width,opacity] duration-[120ms] ease-out"
            key={marks[start].id}
            style={{
              left: inset,
              top: placed.top + placed.pitch * (tick + 0.5) - 0.75,
              width: lengths[distance] ?? 10,
              opacity: bright ? 0.85 : 0.25,
            }}
          />
        );
      })}
      {/* Not while a menu is open: back as it closes, the pointer still on it. */}
      {mark && at && !document.querySelector("[data-popup-open]") && (
        <div
          className={`${card} absolute flex -translate-y-1/2 cursor-pointer flex-col gap-[5px] px-3.5 py-3`}
          onPointerEnter={enterCard}
          onPointerLeave={leaveCard}
          style={{
            left: wide,
            top: Math.min(
              Math.max(placed.top + placed.pitch * (at.tick + 0.5), 60),
              height - 60
            ),
            width,
          }}
        >
          <p className="truncate text-[13.5px] font-semibold">
            {plain(firstLine(mark.text))}
          </p>
          {mark.answer ? (
            <p className="text-muted line-clamp-3 text-[13px] [&_code]:font-mono [&_code]:text-[0.88em]">
              <Markdown
                allowedElements={INLINE}
                components={inline}
                remarkPlugins={gfm}
                unwrapDisallowed
              >
                {mark.answer.replace(/\n/gu, " ")}
              </Markdown>
            </p>
          ) : null}
        </div>
      )}
    </div>
  );
}
