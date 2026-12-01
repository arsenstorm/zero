import { expect, test } from "bun:test";
import { stamp } from "./timeline";

test("a stamp says the day only before today, and the year only before this year", () => {
  const now = new Date(2026, 11, 1, 23, 0).getTime();
  expect(stamp(new Date(2026, 11, 1, 22, 42).getTime(), now, "en-GB")).toBe("22:42");
  expect(stamp(new Date(2026, 11, 1, 17, 39).getTime(), now, "en-US")).toBe("5:39 PM");
  expect(stamp(new Date(2026, 9, 7, 17, 39).getTime(), now, "en-US")).toMatch(/^Oct 7\D+5:39 PM$/);
  expect(stamp(new Date(2025, 9, 7, 17, 39).getTime(), now, "en-US")).toMatch(/^Oct 7, 2025\D+5:39 PM$/);
});
