import { type BoardState, stateTitle, useZero } from "../lib/zero";
import { Icon, type IconName } from "./ui/icon";
import { Spinner } from "./ui/spinner";

const APP_SUFFIX = /\.app$/u;

// A task's state: Nucleo's icon, the words for screen readers and on hover. Filled and in its own colour, it has something
// for the user; the states that ask nothing are outlines in one grey, told apart by their shapes, as heavy as the
// sidebar's other icons. A reply is filled read or not: reading it only greys it. Working is the Mac's Spinner (its icon, arrow-rotate-clockwise, is for menus).
// Its classes, whole for Tailwind to find: the mark's (the icon, a dot, the pill's wash at 12%) and the pill's word,
// darker where the Mac's has a text colour of its own (4.7:1 on the wash).
const blue = {
  mark: "text-state-blue",
  word: "text-state-blue-text",
};
const red = {
  mark: "text-state-red",
  word: "text-state-red-text",
};
const orange = {
  mark: "text-state-orange",
  word: "text-state-orange-text",
};
const teal = {
  mark: "text-state-teal",
  word: "text-state-teal-text",
};
const purple = {
  mark: "text-state-purple",
  word: "text-state-purple-text",
};
// Replied and the states that ask nothing: the page's own text and secondary greys, as the Mac's .primary and .secondary.
const replied = { mark: "text-ink", word: "text-ink" };
const quiet = { mark: "text-muted", word: "text-muted" };
type Tint = typeof quiet;

const icons: Record<BoardState, [IconName, Tint]> = {
  needsYou: ["hand-3", blue],
  blocked: ["circle-minus", red],
  trouble: ["triangle-warning", orange],
  handed: ["hand-holding-box", teal],
  working: ["arrow-rotate-clockwise", quiet],
  inTerminal: ["terminal", quiet],
  answered: ["message-check", replied],
  read: ["message-check", quiet],
  waiting: ["hourglass", quiet],
  paused: ["circle-pause", quiet],
  idle: ["moon", quiet],
  done: ["badge-check", purple],
  offline: ["power-off", quiet],
};
const tintOf = (state: BoardState) => (icons[state] ?? icons.idle)[1];

// 12 px in a pill, 16 on a row.
function glyphSize(size: "row" | "pill") {
  if (size === "pill") {
    return "size-3";
  }
  return "size-4";
}

function Glyph({ state, size }: { state: BoardState; size: "row" | "pill" }) {
  const [name, colours] = icons[state] ?? icons.idle;
  const tint = colours.mark;
  if (state === "working") {
    return <Spinner className={tint} size={size === "pill" ? 10 : 16} />;
  }
  return (
    <Icon
      className={`${glyphSize(size)} ${tint}`}
      fill={colours === quiet && state !== "read" ? "outline" : "glyph"}
      name={name}
    />
  );
}

// 16 px, in a 20 px box to a finger.
// `why`: the tip, when it says more than the state's name (lib/sidebar.ts).
export function StateIcon({ state, why }: { state: BoardState; why?: string }) {
  return (
    <span
      className="flex size-5 shrink-0 items-center justify-center md:size-4"
      title={why ?? stateTitle(state)}
    >
      <Glyph size="row" state={state} />
      <span className="sr-only">{stateTitle(state)}</span>
    </span>
  );
}

// A state in words, as a pill in its colour (the Mac's StatePill): its icon, then its name.
// Its word in the state's own colour. A task in the terminal names the app ("In Ghostty"), when zerod's settings say it.
export function StatePill({ state }: { state: BoardState }) {
  const { mark, word } = tintOf(state);
  const app = useZero((s) =>
    state === "inTerminal" ? s.settings?.terminalApp : undefined
  );
  const terminal = app
    ? (app.split("/").pop() ?? app).replace(APP_SUFFIX, "")
    : null;
  return (
    <span
      className={`inline-flex h-[22px] shrink-0 items-center gap-1 rounded-full pr-2 pl-[5px] text-[12px] font-medium ${mark} bg-current/12`}
    >
      <Glyph size="pill" state={state} />
      <span className={word}>
        {terminal ? `In ${terminal}` : stateTitle(state)}
      </span>
    </span>
  );
}

// A state's mark colour, as a text class: for marks drawn in it (`bg-current`).
export const stateTint = (state: BoardState) => tintOf(state).mark;
