import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { together } from "skullet";
import { SkeletonBox, SkulletProvider } from "skullet/react";
import {
  type ActivityAnswer,
  activityOf,
  columns,
  dayKey,
  shade,
  tip,
  weeksIn,
} from "../lib/activity";
import {
  level,
  limited,
  resets,
  stale,
  type Usage,
  usageDetails,
  windowUsed,
} from "../lib/rail";
import { UsageRing } from "./rail";
import { surface } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// The Mac's shades: none, then green from faint to full.
const swatches = [
  "bg-ink/7",
  "bg-green/35",
  "bg-green/55",
  "bg-green/78",
  "bg-green",
];
const empty: ActivityAnswer = { hours: {}, accounts: {} };

// The Agents page's Activity, under its heading: turns by day, a cell each, as the Mac's ActivityGraph. Its
// height fixed, its weeks as many as fit the width; until zerod answers, Skullet draws it empty, a block for each cell. Shown with no turns
// too ("Counted from today"), so the sections under it never move.
export function ActivityCard({ answer }: { answer: ActivityAnswer | null }) {
  const box = useRef<HTMLDivElement | null>(null);
  const [weeks, setWeeks] = useState(26);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) {
      return;
    }
    // Inside its 16 px padding.
    const fit = () => setWeeks(weeksIn(el.clientWidth - 32));
    fit();
    const watch = new ResizeObserver(fit);
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  return (
    <section
      aria-label="Turns by day"
      className={`flex h-[180px] flex-col gap-2 px-4 py-[18px] ${surface}`}
      ref={box}
    >
      <Graph answer={answer} weeks={weeks} />
      {/* The legend is there from the start, as it is: it waits on nothing. */}
      <div className="text-muted flex items-center gap-1 text-[11px] tabular-nums">
        <span className="flex-1" />
        <span>Less</span>
        {swatches.map((s) => (
          <span className={`size-2.5 rounded-[2px] ${s}`} key={s} />
        ))}
        <span>More</span>
      </div>
    </section>
  );
}

const shown = { ...together, hold: 0 };

// The days' and months' names are there from the start (the calendar says them); only the cells wait, a block each.
function Graph({
  answer,
  weeks,
}: {
  answer: ActivityAnswer | null;
  weeks: number;
}) {
  // This card only: its skeleton shows at once and for 150 ms at least, then fades to the cells whole. Elsewhere
  // Skullet holds a skeleton back that long, and data that beats it lands with no fade: here the cells would jump in.
  const [held, setHeld] = useState(true);
  useEffect(() => {
    const timer = setTimeout(() => setHeld(false), 150);
    return () => clearTimeout(timer);
  }, []);
  const today = new Date();
  const cols = columns(weeks, today);
  // A month's name over the column it starts in; the first column's only when it has room (its next two the same month).
  const month = (w: number) => {
    const m = cols[w][0].getMonth();
    if (w === 0) {
      return cols[1][0].getMonth() === m && cols[2][0].getMonth() === m;
    }
    return cols[w - 1][0].getMonth() !== m;
  };
  return (
    <div
      aria-label="Turns by day"
      className="text-muted flex h-[122px] shrink-0 gap-[3px]"
      role="img"
    >
      <div
        aria-hidden
        className="flex w-[23px] shrink-0 flex-col gap-[3px] pt-[17px] text-[9.5px] leading-3"
      >
        {cols[0].map((day, d) => (
          <span className="h-3" key={dayKey(day)}>
            {d % 2 === 1 &&
              day.toLocaleDateString(undefined, { weekday: "short" })}
          </span>
        ))}
      </div>
      <div className="flex flex-col gap-[3px]">
        <div aria-hidden className="flex gap-[3px] text-[10px] leading-[14px]">
          {cols.map((col, w) => (
            <span
              className="h-[14px] w-3 shrink-0 whitespace-nowrap"
              key={dayKey(col[0])}
            >
              {month(w) &&
                col[0].toLocaleDateString(undefined, { month: "short" })}
            </span>
          ))}
        </div>
        {/* Elements, not a drawing: Skullet draws one block for a drawing, and a block for each day (Day.Skeleton). */}
        <SkulletProvider reveal={shown}>
          <Skeleton
            data={held ? null : answer}
            label="Loading activity"
            sample={empty}
          >
            {(a) => {
              const activity = activityOf(a);
              const busiest = Math.max(1, ...activity.totals.values());
              return (
                <div className="flex gap-[3px]">
                  {cols.map((col) => (
                    <div
                      className="flex w-3 shrink-0 flex-col gap-[3px]"
                      key={dayKey(col[0])}
                    >
                      {col.map((day) =>
                        day > today ? null : (
                          <Day
                            className={`${swatches[shade(activity.totals.get(dayKey(day)) ?? 0, busiest)]} ${dayKey(day) === dayKey(today) ? "ring-ink/35 ring-1 ring-inset" : ""}`}
                            key={dayKey(day)}
                            title={tip(activity, day)}
                          />
                        )
                      )}
                    </div>
                  ))}
                </div>
              );
            }}
          </Skeleton>
        </SkulletProvider>
      </div>
    </div>
  );
}

// A day's square in the graph: loading, one block of its size.
function Day({ className, title }: { className: string; title: string }) {
  return <span className={`size-3 rounded-[3px] ${className}`} title={title} />;
}
Day.Skeleton = () => <SkeletonBox height={12} radius={3} width={12} />;

// An account's usage in its row, left of •••: its rings (the rail's), its figures in words on hover. An account with
// no figures yet shows its empty ring (its agent's mark on a bare track), so every row's ring is in the same place.
// No figures: an empty ring.
const NONE: Usage = { limited: false, windows: [] };

export function AccountUsage({
  cli,
  usage,
  now,
}: {
  cli: string;
  usage: Usage | undefined;
  now: number;
}) {
  if (
    !(usage && (usage.windows.length || limited(usage, now) || usage.noLimits))
  ) {
    return (
      <span className="flex shrink-0" title={noWindows(usage, now)}>
        <UsageRing cli={cli} now={now} usage={NONE} />
      </span>
    );
  }
  const details = usageDetails(usage, now);
  return (
    <span className="flex shrink-0" title={details}>
      <UsageRing cli={cli} now={now} usage={usage} />
      <span className="sr-only">{details}</span>
    </span>
  );
}

const bars = { normal: "bg-ink/40", high: "bg-orange", critical: "bg-red" };

// An account opened, under its row (the Mac's AccountDetails): a tile for each window its plan has, what's used, its
// bar and when it resets; else why there are no figures.
// Why an account shows no windows: its plan has none, it is at its limit, or no figures came yet.
function noWindows(usage: Usage | undefined, now: number) {
  if (usage?.noLimits) {
    return "No plan limits: its plan has no windows to use up.";
  }
  return usage && limited(usage, now)
    ? "At its limit. Its CLI hasn't said how much of each window it has used."
    : "No usage figures yet. A Claude Code token's usage comes from its tasks as they run, so it shows once one has.";
}

export function UsageTiles({
  usage,
  now,
}: {
  usage: Usage | undefined;
  now: number;
}) {
  const windows = ["5 hours", "7 days"].flatMap(
    (name) => usage?.windows.filter((w) => w.name === name).slice(0, 1) ?? []
  );
  if (!windows.length) {
    return <p className="text-muted text-[13px]">{noWindows(usage, now)}</p>;
  }
  const old = usage ? (stale(usage, now) ?? undefined) : undefined;
  return (
    <div className="flex gap-2.5">
      {windows.map((w) => {
        const live = (w.resetsAt ?? Number.POSITIVE_INFINITY) > now;
        const share = windowUsed(w, now);
        // A non-breaking space while it doesn't say: the line keeps its height.
        const resetAt = w.resetsAt ? resets(w.resetsAt, now) : "\u00a0";
        return (
          <div
            className="bg-well flex min-w-0 flex-1 flex-col gap-2 rounded-lg p-3"
            key={w.name}
            title={old}
          >
            <span className="text-muted text-xs">
              {w.name === "7 days" ? "This week" : "Last 5 hours"}
            </span>
            <span
              className={`text-xl font-semibold tabular-nums ${share >= 1 ? "text-red" : ""}`}
            >
              {Math.round(share * 100)}%
            </span>
            <span className="bg-hover h-1 overflow-hidden rounded-full">
              <span
                className={`block h-full rounded-full ${bars[level(share)]}`}
                style={{ width: `${share * 100}%` }}
              />
            </span>
            <span className="text-muted text-[11px] tabular-nums">
              {live ? resetAt : "Reset since it was read"}
            </span>
          </div>
        );
      })}
    </div>
  );
}
