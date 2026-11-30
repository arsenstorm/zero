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
