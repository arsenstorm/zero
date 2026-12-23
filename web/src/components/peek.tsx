import type { ReactNode } from "react";
import { glide } from "../lib/marquee";
import { plain } from "../lib/plain";
import { stamp } from "../lib/words";
import type { BoardState, Waiting } from "../lib/zero";
import { StatePill } from "./state-icon";
import { Icon, type IconName } from "./ui/icon";
import { floating, rowText } from "./ui/look";

// What a sidebar row's card shows: the task's name and state, where it is, what it handed the user, its open asks.
export interface Seen {
  asks: Waiting[];
  // What its workers call for beyond its own state: "1 worker needs you".
  calling?: string | null;
  held?: boolean;
  needs?: string | null;
  now?: string | null;
  // Its messages waiting for after its turn (held, since the user stopped it), and when it next wakes itself (seconds).
  queued?: number;
  state: BoardState;
  title: string;
  wakes?: number | null;
}

// The Mac's TaskPeek: beside the sidebar, 4 px above the row's top, while the pointer rests on the row or on the card
// (a pointer's only: touch has none); a click on it opens the task. Drawn in place, at once, on a menu's card.
export default function Peek({
  seen,
  top,
  onEnter,
  onLeave,
  onOpen,
}: {
  seen: Seen;
  top: number;
  onEnter: () => void;
  onLeave: () => void;
  onOpen: () => void;
}) {
  const below = top > innerHeight - 260;
  return (
    <div
      aria-hidden
      className={`${floating} fixed left-[calc(var(--sidebar-width)+56px)] z-30 flex w-[320px] cursor-default flex-col gap-2 px-4 pt-3.5 pb-4 max-md:hidden`}
      data-peek
      onClick={onOpen}
      onPointerEnter={onEnter}
      onPointerLeave={onLeave}
      style={
        below
          ? { bottom: Math.max(8, innerHeight - top - 30) }
          : { top: Math.max(8, top - 4) }
      }
    >
      <div className="flex items-start gap-2">
        <div className={rowText}>
          <span
            className="truncate text-sm leading-5 font-semibold"
            // One line, as in the sidebar: a long name glides to its end while the card shows, from its start again
            // as it changes.
            key={seen.title}
            ref={glide}
          >
            {plain(seen.title)}
          </span>
          {seen.calling ? (
            <span className="text-faint text-[12px] leading-4">
              {seen.calling}
            </span>
          ) : null}
        </div>
        <StatePill state={seen.state} />
      </div>
      {seen.state === "handed" && seen.needs ? (
        <p className="text-muted line-clamp-3 text-sm leading-5">
          For you: {plain(seen.needs)}
        </p>
      ) : (
        <>
          {seen.now ? (
            <p className="text-muted line-clamp-3 text-sm leading-5">
              {plain(seen.now)}
            </p>
          ) : null}
          {seen.needs ? (
            <Line glyph icon="hand-holding-box">
              For you: {plain(seen.needs)}
            </Line>
          ) : null}
        </>
      )}
      {seen.asks.slice(0, 3).map((ask) => (
        <Line
          icon={ask.kind === "run" ? "terminal" : "circle-question"}
          key={ask.id}
          mono={ask.kind === "run" && !!ask.command}
        >
          {ask.kind === "run" && ask.command ? ask.command : plain(ask.title)}
        </Line>
      ))}
      {seen.asks.length > 3 && (
        <span className="text-faint text-[12px]">
          and {seen.asks.length - 3} more asks
        </span>
      )}
      {!!seen.queued && (
        <Line icon="clock">{`${seen.queued} queued${seen.held ? ", held" : ""}`}</Line>
      )}
      {!!seen.wakes && (
        <Line icon="clock">Wakes {stamp(seen.wakes * 1000)}</Line>
      )}
    </div>
  );
}

// A line under the card's words: its icon level with its first line, two lines at most.
function Line({
  icon,
  glyph,
  mono,
  children,
}: {
  icon: IconName;
  glyph?: boolean;
  mono?: boolean;
  children: ReactNode;
}) {
  return (
    <span className="text-muted flex items-start gap-2 text-sm leading-5">
      <Icon
        className="mt-0.5 size-4 shrink-0"
        fill={glyph ? "glyph" : undefined}
        name={icon}
      />
      <span
        className={`line-clamp-2 min-w-0 wrap-anywhere ${mono ? "font-mono text-[12px]" : ""}`}
      >
        {children}
      </span>
    </span>
  );
}
