import { expect, test } from "bun:test";
import { activityOf, columns, dayKey, shade, tip, weeksIn } from "./activity";

test("turns go into local days by account; a CLI's own id is named for it", () => {
  const noon = new Date(2026, 10, 30, 12);
  const hour = Math.floor(noon.getTime() / 3_600_000);
  const a = activityOf({
    hours: { "c-1": { [hour]: 3, [hour + 1]: 2 }, codex: { [hour]: 1 } },
    accounts: { "c-1": { label: "you@work" } },
  });
  expect(a.totals.get(dayKey(noon))).toBe(6);
  expect(a.names.codex).toBe("Codex's own sign-in");
  expect(tip(a, noon).split("\n").slice(1)).toEqual([
    "you@work: 5",
    "Codex's own sign-in: 1",
  ]);
  expect(tip(a, noon)).toStartWith("6 turns · ");
});

test("the grid: Sundays first, the last column holds today; shades against the busiest day", () => {
  const today = new Date(2026, 11, 1); // a Tuesday
  const cols = columns(26, today);
  expect(cols).toHaveLength(26);
  expect(cols[0][0].getDay()).toBe(0);
  expect(cols[25].map(dayKey)).toContain(dayKey(today));
  expect(weeksIn(400)).toBe(25);
  expect(weeksIn(100)).toBe(8);
  expect([0, 1, 5, 10].map((n) => shade(n, 10))).toEqual([0, 1, 2, 4]);
});

test("a day of another year says its year: the graph spans a year back", () => {
  const empty = activityOf({ hours: {}, accounts: {} });
  const today = new Date(2026, 11, 4);
  expect(tip(empty, new Date(2025, 11, 28), today)).toContain("2025");
  expect(tip(empty, new Date(2026, 0, 4), today)).not.toContain("2026");
});
