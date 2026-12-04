import { type BoardState, stateTitle, useZero } from "../lib/zero";
import { Icon, type IconName } from "./ui/icon";

const APP_SUFFIX = /\.app$/u;

// A task's state as the Mac's sidebar draws it (TaskRow's glyphs): Nucleo's filled icon, a colour each, the words for
// screen readers and on hover. Working spins, as on the Mac. Paused has the outline, as the Mac's. The states that ask
// nothing of the user are one grey (Theme.quiet), told apart by their glyphs.
const icons: Record<BoardState, [IconName, string]> = {
  needsYou: ["hand-3", "text-blue"],
  blocked: ["circle-minus", "text-red"],
  trouble: ["triangle-warning", "text-orange"],
  handed: ["hand-holding-box", "text-teal"],
  working: ["loader", "text-muted animate-spin [animation-duration:1.2s]"],
  inTerminal: ["terminal", "text-muted"],
  answered: ["message-check", "text-ink"],
  read: ["message-check", "text-muted"],
  waiting: ["hourglass", "text-muted"],
  paused: ["circle-pause", "text-muted"],
  idle: ["moon", "text-muted"],
  done: ["badge-check", "text-purple"],
  offline: ["power-off", "text-muted"],
};

// 12 px in a pill; on a row 16 to a finger, 14 with a mouse (the spinner 12).
function glyphSize(size: "row" | "pill", state: BoardState) {
  if (size === "pill") {
    return "size-3";
  }
  return state === "working" ? "size-4 md:size-3" : "size-4 md:size-3.5";
}

function Glyph({ state, size }: { state: BoardState; size: "row" | "pill" }) {
  const [name, tint] = icons[state] ?? icons.idle;
  return (
    <Icon
      className={`${glyphSize(size, state)} ${tint}`}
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
  const [, tint] = icons[state] ?? icons.idle;
  const app = useZero((s) =>
    state === "inTerminal" ? s.settings?.terminalApp : undefined
  );
  const terminal = app
    ? (app.split("/").pop() ?? app).replace(APP_SUFFIX, "")
    : null;
  return (
    <span
      className={`inline-flex h-[22px] shrink-0 items-center gap-1 rounded-full pr-2 pl-[5px] text-[12px] font-medium ${tint.split(" ")[0]} bg-current/12`}
    >
      <Glyph size="pill" state={state} />
      <span>{terminal ? `In ${terminal}` : stateTitle(state)}</span>
    </span>
  );
}

// A state's colour, as a text class: for marks drawn in it (`bg-current`).
export const stateTint = (state: BoardState) =>
  (icons[state] ?? icons.idle)[1].split(" ")[0];
