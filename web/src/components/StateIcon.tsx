import { BadgeCheck, CircleMinus, CircleOff, CirclePause, Clock, Hand, HandHelping, LoaderCircle, MessageSquareCheck, Power, SquareTerminal, TriangleAlert } from "lucide-react";
import { type BoardState, stateTitle } from "../lib/zero";

// A task's state as the Mac's sidebar draws it: an icon and a colour each, the words for screen readers and on hover.
const icons: Record<BoardState, [typeof Hand, string]> = {
  needsYou: [Hand, "text-blue"],
  blocked: [CircleMinus, "text-red"],
  trouble: [TriangleAlert, "text-orange"],
  handed: [HandHelping, "text-teal"],
  working: [LoaderCircle, "text-muted animate-spin [animation-duration:1.2s]"],
  inTerminal: [SquareTerminal, "text-muted"],
  answered: [MessageSquareCheck, "text-ink"],
  read: [MessageSquareCheck, "text-faint"],
  waiting: [Clock, "text-faint"],
  paused: [CirclePause, "text-faint"],
  idle: [Power, "text-faint"],
  done: [BadgeCheck, "text-purple"],
  offline: [CircleOff, "text-faint"],
};

export function StateIcon({ state }: { state: BoardState }) {
  const [Icon, tint] = icons[state] ?? icons.idle;
  return (
    <span className="flex size-5 shrink-0 items-center justify-center" title={stateTitle(state)}>
      <Icon aria-hidden className={`size-[17px] ${tint}`} strokeWidth={2} />
      <span className="sr-only">{stateTitle(state)}</span>
    </span>
  );
}

// A state in words, as a pill in its colour (the Mac's StatePill): its icon, then its name.
export function StatePill({ state }: { state: BoardState }) {
  const [Icon, tint] = icons[state] ?? icons.idle;
  return (
    <span className={`inline-flex h-[22px] shrink-0 items-center gap-1 rounded-full pr-2 pl-[5px] text-[11.5px] font-medium ${tint.split(" ")[0]} bg-current/12`}>
      <Icon aria-hidden className={`size-3.5 ${tint}`} strokeWidth={2} />
      <span className="text-ink">{stateTitle(state)}</span>
    </span>
  );
}

// A state's colour, as a text class: for marks drawn in it (`bg-current`).
export const stateTint = (state: BoardState) => (icons[state] ?? icons.idle)[1].split(" ")[0];
