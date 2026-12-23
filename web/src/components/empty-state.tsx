import type { ReactNode } from "react";
import { surface } from "./ui/look";

// The ghost's one tint, about 5% over the page in either theme (--hover), for its bars, blocks and dividers.
const bar = "rounded-full bg-hover";
const block = "bg-hover";
const divider = "border-b border-hover";

// Widths that read as words of different lengths, one per row.
const widths = [
  "w-[44%]",
  "w-[30%]",
  "w-[56%]",
  "w-[38%]",
  "w-[50%]",
  "w-[26%]",
  "w-[46%]",
  "w-[34%]",
  "w-[52%]",
  "w-[40%]",
  "w-[32%]",
  "w-[48%]",
  "w-[28%]",
  "w-[42%]",
];
// Enough rows or cards to run past the fade on the tallest pane.
const many = Array.from({ length: 24 }, (_, i) => ({
  key: `ghost-${i}`,
  width: widths[i % widths.length],
}));

// A list of one-line rows (Inbox, a list view of scratchpads or loops): 41 px, 52 on a phone.
const rows = (
  <div className="flex flex-col">
    {many.map(({ key, width }) => (
      <div
        className={`flex h-[52px] items-center gap-3 px-4 md:h-[41px] ${divider}`}
        key={key}
      >
        <span className={`size-3.5 shrink-0 rounded-full ${block}`} />
        <span className={`h-2 ${bar} ${width}`} />
        <span className={`ml-auto h-2 w-10 ${bar}`} />
      </div>
    ))}
  </div>
);

// A list of two-line rows (Later, Archived tasks, a settings card): 52 px, 60 on a phone.
const lines = (
  <div className="flex flex-col">
    {many.map(({ key, width }) => (
      <div
        className={`flex h-[60px] flex-col justify-center gap-2 px-4 md:h-[52px] ${divider}`}
        key={key}
      >
        <span className={`h-2 ${bar} ${width}`} />
        <span className={`h-1.5 w-24 ${bar}`} />
      </div>
    ))}
  </div>
);

// Lines of text running to the column's edge, every fifth a paragraph's short last line.
const paragraphs = [...widths, ...widths].map((width, i) => ({
  key: `line-${i}`,
  width: i % 5 === 4 ? width : "w-[94%]",
}));

// The grid view of scratchpads or loops: its cards, 132 px high, at least 200 wide.
const cards = (
  <div className="grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-3">
    {many.map(({ key, width }) => (
      <div
        className="border-hover flex h-[132px] flex-col rounded-2xl border p-4"
        key={key}
      >
        <span className={`size-5 rounded-md ${block}`} />
        <span className={`mt-4 h-2.5 ${bar} ${width}`} />
        <span className={`mt-auto h-2 w-16 ${bar}`} />
      </div>
    ))}
  </div>
);

// A task's conversation, in its column (Paper's offline task): the user's bubble (44 px, round as a bubble), an
// answer's lines as 16 px bars of radius 6.
const line = `h-4 rounded-md ${block}`;
const turn = (
  <>
    <span className={`ml-auto h-11 w-[55%] rounded-[22px] ${block}`} />
    <span className="flex flex-col gap-2.5">
      <span className={`w-[82%] ${line}`} />
      <span className={`w-[94%] ${line}`} />
      <span className={`w-[60%] ${line}`} />
    </span>
  </>
);
const conversation = (
  <div className="mx-auto flex max-w-[808px] flex-col gap-7 px-5 pt-5 md:px-6 md:pt-[54px]">
    {turn}
    {turn}
    {turn}
    {turn}
    {turn}
    {turn}
  </div>
);

// A page of text (a scratchpad, a note, a loop), in its column: its title, the line under it, its lines.
const text = (
  <div className="mx-auto flex max-w-[760px] flex-col gap-4 px-4 pt-5 md:px-6 md:pt-9">
    <span className={`h-6 w-1/2 ${bar}`} />
    <span className={`-mt-1 h-2 w-32 ${bar}`} />
    {paragraphs.map(({ key, width }) => (
      <span className={`h-2.5 ${bar} ${width}`} key={key} />
    ))}
  </div>
);

const ghosts = { rows, lines, cards, conversation, text };
export type Ghost = keyof typeof ghosts;

// In a pane, the ghost is a region around the words, as high as 480 px (360 on a phone), not the page: it fades from
// its top, gone by 70%, and clears in an oval behind the words, which sit 45% down it, so they read on any fill.
const region = "h-[360px] max-h-full md:h-[480px]";
const fade =
  "[mask-composite:intersect] [mask-image:linear-gradient(black,transparent_70%),radial-gradient(250px_95px_at_50%_45%,transparent_55%,black)]";
const words =
  "absolute inset-x-0 top-[162px] -translate-y-1/2 px-6 md:top-[216px]";
// In a settings card, its two rows: held, then faded, cleared behind the words in its middle.
const cardFade =
  "[mask-composite:intersect] [mask-image:linear-gradient(black_30%,transparent_85%),radial-gradient(200px_90px_at_50%_50%,transparent_50%,black)]";

// One small outlined button for every empty state's way out: 28 px, a hairline, the page's own fill; 44 px to hit on
// a phone.
export const emptyAction =
  "relative inline-flex h-7 items-center gap-1.5 rounded-lg border border-stroke bg-page px-[11px] text-[13px] font-medium text-ink transition-[background-color] duration-150 after:absolute after:-inset-y-2 after:inset-x-0 hover:bg-hover disabled:opacity-60 md:after:hidden";

// Nothing to show, said the same way everywhere: what is missing (`title`), why or where it may be (`detail`), and the
// way out (`children`, `emptyAction` buttons or links). Behind the words, the page itself, ghosted (`ghost`): its own
// rows, cards, conversation or text where they would be, at the top of what is left of the pane and fading down. In settings, `card` (the settings' raised card) or `row` (an <li> inside a settings group): the
// card's own rows ghosted inside it. `waiting`: a list read empty the last time, until it is read again: its ghost
// alone, the words held in their place, so a read that is empty again only adds them.
export function EmptyState({
  title,
  detail,
  children,
  ghost,
  card,
  row,
  role,
  waiting,
  className = "",
}: {
  waiting?: boolean;
  title: string;
  detail?: ReactNode;
  children?: ReactNode;
  ghost?: Ghost;
  card?: boolean;
  row?: boolean;
  role?: "alert" | "status";
  className?: string;
}) {
  const inSettings = card || row;
  const shown = inSettings ? "lines" : ghost;
  const Tag = row ? "li" : "div";
  let shape = "min-h-[300px] flex-1 overflow-hidden md:min-h-[360px]";
  let ghostPlace = `top-0 ${region} ${fade}`;
  let wordsPlace = words;
  if (inSettings) {
    shape = `min-h-[104px] justify-center overflow-hidden px-6 py-5 ${card ? surface : ""}`;
    ghostPlace = `inset-y-0 ${cardFade}`;
    wordsPlace = "";
  }
  return (
    <Tag
      className={`relative isolate flex flex-col items-center text-center ${shape} ${className}`}
      role={role}
    >
      {shown ? (
        <div
          aria-hidden
          className={`pointer-events-none absolute inset-x-0 -z-10 overflow-hidden ${ghostPlace}`}
        >
          {ghosts[shown]}
        </div>
      ) : null}
      <div
        aria-hidden={waiting}
        className={`flex flex-col items-center ${wordsPlace} ${waiting ? "invisible" : ""}`}
      >
        <h2 className="text-sm font-medium text-balance">{title}</h2>
        {detail ? (
          <p className="text-muted mt-0.5 max-w-[340px] text-[13px] text-pretty wrap-anywhere">
            {detail}
          </p>
        ) : null}
        {children ? (
          <div className="mt-3 flex flex-wrap items-center justify-center gap-1.5">
            {children}
          </div>
        ) : null}
      </div>
    </Tag>
  );
}
