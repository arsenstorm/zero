import { useLayoutEffect, useRef, useState } from "react";
import { type Activity, type ActivityAnswer, activityOf, columns, dayKey, shade, tip, turns, weeksIn } from "../lib/activity";
import { level, limited, resets, stale, type Usage, usageDetails, windowUsed } from "../lib/rail";
import { UsageRing } from "./Rail";
import { Skeleton } from "./ui/skeleton";

// The Mac's shades: none, then green from faint to full.
const shades = ["fill-ink/7", "fill-green/35", "fill-green/55", "fill-green/78", "fill-green"];
const swatches = ["bg-ink/7", "bg-green/35", "bg-green/55", "bg-green/78", "bg-green"];
const [cell, gap, labels] = [12, 3, 26];
const empty: ActivityAnswer = { hours: {}, accounts: {} };

// Settings › Accounts' Activity, above the agents' sections: turns by day, a cell each, as the Mac's ActivityGraph. Its
// height fixed, its weeks as many as fit the width; until zerod answers, Skullet draws it empty. Shown with no turns
// too ("Counted from today"), so the sections under it never move.
export function ActivityCard({ answer }: { answer: ActivityAnswer | null }) {
  return (
    <section aria-label="Activity" className="flex flex-col gap-2">
      <h2 className="pl-1 text-[15px] font-semibold">Activity</h2>
      <Skeleton data={answer} sample={empty} label="Loading activity">
        {(a) => <Graph activity={activityOf(a)} />}
      </Skeleton>
    </section>
  );
}

function Graph({ activity }: { activity: Activity }) {
  const box = useRef<HTMLDivElement>(null);
  const [weeks, setWeeks] = useState(26);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    // Inside its 18 px padding.
    const fit = () => setWeeks(weeksIn(el.clientWidth - 36));
    fit();
    const watch = new ResizeObserver(fit);
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  const today = new Date();
  const cols = columns(weeks, today);
  const start = cols[0][0];
  const busiest = Math.max(1, ...activity.totals.values());
  let total = 0;
  for (const [key, n] of activity.totals) {
    const [y, m, d] = key.split("-").map(Number);
    if (new Date(y, m - 1, d) >= start) total += n;
  }
  const since = start.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  const summary = total ? `${turns(total)} since ${since}` : "Counted from today";
  const width = labels + weeks * (cell + gap) - gap;
  // A month's name over the column it starts in; the first column's only when it has room (its next two the same month).
  const month = (w: number) => {
    const m = cols[w][0].getMonth();
    if (w === 0) return cols[1][0].getMonth() === m && cols[2][0].getMonth() === m;
    return cols[w - 1][0].getMonth() !== m;
  };
  return (
    <div ref={box} className="flex h-[180px] flex-col gap-2 rounded-2xl border border-stroke p-[18px]">
      <svg role="img" aria-label={`Turns by day: ${summary}`} width={width} height={122} viewBox={`0 0 ${width} 122`} className="shrink-0 overflow-visible">
        {cols.map((col, w) =>
          month(w) ? (
            <text key={`m${w}`} x={labels + w * (cell + gap)} y={10} className="fill-muted text-[10px]">
              {col[0].toLocaleDateString(undefined, { month: "short" })}
            </text>
          ) : null,
        )}
        {[1, 3, 5].map((d) => (
          <text key={`d${d}`} x={0} y={17 + d * (cell + gap) + 9} className="fill-muted text-[9.5px]">
            {cols[0][d].toLocaleDateString(undefined, { weekday: "short" })}
          </text>
        ))}
        {cols.flatMap((col, w) =>
          col.map((day, d) => {
            if (day > today) return null;
            const isToday = dayKey(day) === dayKey(today);
            return (
              <rect
                key={`${w}-${d}`}
                x={labels + w * (cell + gap) + (isToday ? 0.5 : 0)}
                y={17 + d * (cell + gap) + (isToday ? 0.5 : 0)}
                width={isToday ? cell - 1 : cell}
                height={isToday ? cell - 1 : cell}
                rx={3}
                strokeWidth={isToday ? 1 : 0}
                className={`${shades[shade(activity.totals.get(dayKey(day)) ?? 0, busiest)]} ${isToday ? "stroke-ink/35" : ""}`}
              >
                <title>{tip(activity, day)}</title>
              </rect>
            );
          }),
        )}
      </svg>
      <div className="flex items-center gap-1 text-[11px] text-muted tabular-nums">
        <span className="flex-1">{summary}</span>
        <span>Less</span>
        {swatches.map((s) => (
          <span key={s} className={`size-2.5 rounded-[2px] ${s}`} />
        ))}
        <span>More</span>
      </div>
    </div>
  );
}

// An account's usage in its row, left of •••: its rings (the rail's), its figures in words on hover. Nothing for an
// account with nothing to show yet, in a slot that keeps its place.
export function AccountUsage({ cli, usage, now }: { cli: string; usage: Usage | undefined; now: number }) {
  if (!usage || !(usage.windows.length || limited(usage, now) || usage.noLimits)) return <span aria-hidden className="size-8 shrink-0" />;
  const details = usageDetails(usage, now);
  return (
    <span title={details} className="flex shrink-0">
      <UsageRing cli={cli} usage={usage} now={now} />
      <span className="sr-only">{details}</span>
    </span>
  );
}

const bars = { normal: "bg-ink/40", high: "bg-orange", critical: "bg-red" };

// An account opened, under its row (the Mac's AccountDetails): a tile for each window its plan has, what's used, its
// bar and when it resets; else why there are no figures.
export function UsageTiles({ usage, now }: { usage: Usage | undefined; now: number }) {
  const windows = ["5 hours", "7 days"].flatMap((name) => usage?.windows.filter((w) => w.name === name).slice(0, 1) ?? []);
  if (!windows.length)
    return (
      <p className="text-[13px] text-muted">
        {usage?.noLimits
          ? "No plan limits: its plan has no windows to use up."
          : usage && limited(usage, now)
            ? "At its limit. Its CLI hasn't said how much of each window it has used."
            : "No usage figures yet. A Claude Code token's usage comes from its tasks as they run, so it shows once one has."}
      </p>
    );
  const old = usage ? (stale(usage, now) ?? undefined) : undefined;
  return (
    <div className="flex gap-2.5">
      {windows.map((w) => {
        const live = (w.resetsAt ?? Infinity) > now;
        const share = windowUsed(w, now);
        return (
          <div key={w.name} title={old} className="flex min-w-0 flex-1 flex-col gap-2 rounded-lg bg-well p-3">
            <span className="text-xs text-muted">{w.name === "7 days" ? "This week" : "Last 5 hours"}</span>
            <span className={`text-xl font-semibold tabular-nums ${share >= 1 ? "text-red" : ""}`}>{Math.round(share * 100)}%</span>
            <span className="h-1 overflow-hidden rounded-full bg-hover">
              <span className={`block h-full rounded-full ${bars[level(share)]}`} style={{ width: `${share * 100}%` }} />
            </span>
            <span className="text-[11px] text-muted tabular-nums">{live ? (w.resetsAt ? resets(w.resetsAt, now) : "\u00a0") : "Reset since it was read"}</span>
          </div>
        );
      })}
    </div>
  );
}
