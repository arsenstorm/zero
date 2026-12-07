import { type BoardState, stateTitle, useZero } from "../lib/zero";
import { Icon, type IconName } from "./ui/icon";
import { Spinner } from "./ui/spinner";

const APP_SUFFIX = /\.app$/u;

// A task's state as the Mac's sidebar draws it (TaskRow's glyphs): Nucleo's filled icon, a colour each, the words for
// screen readers and on hover. Working is the Mac's Spinner (its glyph, arrow-rotate-clockwise, is for menus). Paused has
// the outline, as the Mac's. The states that ask nothing of the user are one grey (Theme.quiet), told apart by glyphs.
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

// 12 px in a pill; on a row 16 to a finger, 14 with a mouse.
function glyphSize(size: "row" | "pill") {
  if (size === "pill") {
    return "size-3";
  }
  return "size-4 md:size-3.5";
}

function Glyph({ state, size }: { state: BoardState; size: "row" | "pill" }) {
  const [name] = icons[state] ?? icons.idle;
  const tint = tintOf(state).mark;
  // The Mac's: 12 in a row's 14, and in a pill the row's icon at 0.86 (StateLabel).
  if (state === "working") {
    return (
      <Spinner
        className={`${tint} ${size === "pill" ? "" : "size-4 md:size-3"}`}
        size={size === "pill" ? 10 : 12}
      />
    );
  }
  return (
    <Icon
      className={`${glyphSize(size)} ${tint}`}
      fill={state === "paused" ? "outline" : "glyph"}
      name={name}
    />
  );
}

// With a mouse 14 px, as the Mac's (its spinner 12 in 14); 16 in a 20 px box to a finger.
// `why`: the tip, when it says more than the state's name (lib/sidebar.ts).
export function StateIcon({ state, why }: { state: BoardState; why?: string }) {
  return (
    <span
      className="flex size-5 shrink-0 items-center justify-center md:size-3.5"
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
