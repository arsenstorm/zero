import { BadgeCheck, CircleMinus, CirclePause, Hand, HandPlatter, Hourglass, LoaderCircle, MessageSquareCheck, Moon, Power, SquareTerminal, TriangleAlert } from "lucide-react";
import badgeCheck from "virtual:nucleo/badge-check-glyph";
import circleMinus from "virtual:nucleo/circle-minus-glyph";
import circlePause from "virtual:nucleo/circle-pause-outline";
import hand from "virtual:nucleo/hand-3-glyph";
import handHoldingBox from "virtual:nucleo/hand-holding-box-glyph";
import hourglass from "virtual:nucleo/hourglass-glyph";
import messageCheck from "virtual:nucleo/message-check-glyph";
import moon from "virtual:nucleo/moon-glyph";
import powerOff from "virtual:nucleo/power-off-glyph";
import terminal from "virtual:nucleo/terminal-glyph";
import triangleWarning from "virtual:nucleo/triangle-warning-glyph";
import { type BoardState, stateTitle } from "../lib/zero";

// A task's state as the Mac's sidebar draws it (TaskRow's glyphs): Nucleo's filled icon when the build has them, else
// Lucide's closest outline (scripts/lucide.txt), a colour each, the words for screen readers and on hover. Working
// spins, as on the Mac.
const icons: Record<BoardState, [typeof Hand, string | null, string]> = {
  needsYou: [Hand, hand, "text-blue"],
  blocked: [CircleMinus, circleMinus, "text-red"],
  trouble: [TriangleAlert, triangleWarning, "text-orange"],
  handed: [HandPlatter, handHoldingBox, "text-teal"],
  working: [LoaderCircle, null, "text-muted animate-spin [animation-duration:1.2s]"],
  inTerminal: [SquareTerminal, terminal, "text-muted"],
  answered: [MessageSquareCheck, messageCheck, "text-ink"],
  read: [MessageSquareCheck, messageCheck, "text-faint"],
  waiting: [Hourglass, hourglass, "text-faint"],
  paused: [CirclePause, circlePause, "text-faint"],
  idle: [Moon, moon, "text-faint"],
  done: [BadgeCheck, badgeCheck, "text-purple"],
  offline: [Power, powerOff, "text-faint"],
};

// Nucleo's on its 18 px grid, a size smaller than Lucide's on its 24 to draw as heavy.
function Glyph({ state, size }: { state: BoardState; size: "row" | "pill" }) {
  const [Icon, svg, tint] = icons[state] ?? icons.idle;
  if (svg) return <span aria-hidden className={`block ${size === "row" ? "size-4" : "size-3"} ${tint} [&>svg]:size-full`} dangerouslySetInnerHTML={{ __html: svg }} />;
  return <Icon aria-hidden className={`${size === "row" ? "size-[17px]" : "size-3.5"} ${tint}`} strokeWidth={2} />;
}

export function StateIcon({ state }: { state: BoardState }) {
  return (
    <span className="flex size-5 shrink-0 items-center justify-center" title={stateTitle(state)}>
      <Glyph state={state} size="row" />
      <span className="sr-only">{stateTitle(state)}</span>
    </span>
  );
}

// A state in words, as a pill in its colour (the Mac's StatePill): its icon, then its name.
export function StatePill({ state }: { state: BoardState }) {
  const tint = (icons[state] ?? icons.idle)[2];
  return (
    <span className={`inline-flex h-[22px] shrink-0 items-center gap-1 rounded-full pr-2 pl-[5px] text-[11.5px] font-medium ${tint.split(" ")[0]} bg-current/12`}>
      <Glyph state={state} size="pill" />
      <span className="text-ink">{stateTitle(state)}</span>
    </span>
  );
}

// A state's colour, as a text class: for marks drawn in it (`bg-current`).
export const stateTint = (state: BoardState) => (icons[state] ?? icons.idle)[2].split(" ")[0];
