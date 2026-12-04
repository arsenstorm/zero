// The Agents page's Activity, worked out as the Mac's AccountActivity and ActivityGraph do: zerod counts the turns
// each account's tasks finished, by the hour since 1970; here they're the user's local days, a column per week (Sunday
// on top), the last column this week's. Pure: the call is zero.ts's.

// accountActivity's answer: turns by account id, then by hour; the accounts by id (removed ones too). An id that's a
// CLI's name counted turns from before accounts were.
export interface ActivityAnswer {
  accounts: Record<string, { label?: string } | undefined>;
  hours: Record<string, Record<string, number>>;
}

export interface Activity {
  // Turns by local day ("2026-12-1"), each day's by account id.
  days: Map<string, Map<string, number>>;
  names: Record<string, string>;
  totals: Map<string, number>;
}

const cliTitles: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex",
  opencode: "OpenCode",
};

export const dayKey = (d: Date) =>
  `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;

export function activityOf(
  answer: ActivityAnswer | null | undefined
): Activity {
  const days = new Map<string, Map<string, number>>();
  const totals = new Map<string, number>();
  const names: Record<string, string> = {};
  for (const [id, hours] of Object.entries(answer?.hours ?? {})) {
    names[id] =
      answer?.accounts[id]?.label ??
      (cliTitles[id] ? `${cliTitles[id]}'s own sign-in` : id);
    for (const [hour, turns] of Object.entries(hours)) {
      if (!Number.isFinite(Number(hour))) {
        continue;
      }
      const day = dayKey(new Date(Number(hour) * 3_600_000));
      const byAccount = days.get(day) ?? new Map<string, number>();
      byAccount.set(id, (byAccount.get(id) ?? 0) + turns);
      days.set(day, byAccount);
      totals.set(day, (totals.get(day) ?? 0) + turns);
    }
  }
  return { days, totals, names };
}

// How many weeks fit a width: a 26 px column of weekday names, then 12 px cells 3 apart; 8 to 53.
export const weeksIn = (width: number) =>
  Math.max(8, Math.min(53, Math.floor((width - 26 + 3) / 15)));

// The grid's columns, each a week of 7 days from Sunday, the last holding today.
export function columns(weeks: number, today: Date): Date[][] {
  const start = new Date(
    today.getFullYear(),
    today.getMonth(),
    today.getDate() - (weeks - 1) * 7 - today.getDay()
  );
  return Array.from({ length: weeks }, (_, w) =>
    Array.from(
      { length: 7 },
      (_day, d) =>
        new Date(
          start.getFullYear(),
          start.getMonth(),
          start.getDate() + w * 7 + d
        )
    )
  );
}

// A day's shade, 0 (none) to 4, against the busiest day's turns.
export const shade = (count: number, busiest: number) =>
  count
    ? Math.min(4, 1 + Math.floor((count / Math.max(1, busiest)) * 3.999))
    : 0;

export const turns = (n: number) => {
  if (n === 1) {
    return "1 turn";
  }
  return n ? `${n} turns` : "No turns";
};

// A cell's hover text: the day's turns, then each account's, the busiest first.
// A day of another year than `today`'s says its year: the graph's first weeks are last year's.
export function tip(activity: Activity, day: Date, today = new Date()) {
  const key = dayKey(day);
  const when = day.toLocaleDateString(undefined, {
    weekday: "short",
    day: "numeric",
    month: "short",
    ...(day.getFullYear() !== today.getFullYear() && { year: "numeric" }),
  });
  const accounts = [...(activity.days.get(key) ?? [])]
    .sort((a, b) => b[1] - a[1])
    .map(([id, n]) => `${activity.names[id] ?? id}: ${n}`);
  return [
    `${turns(activity.totals.get(key) ?? 0)} · ${when}`,
    ...accounts,
  ].join("\n");
}
