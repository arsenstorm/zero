import { expect, test } from "bun:test";
import {
  budgetChoices,
  idleChoices,
  type Limits,
  limitRows,
  limitsLine,
  workChoices,
} from "./machine-limits";
import type { Device } from "./settings";

const GB = 1024 ** 3;
const mac = (key: string, name: string) =>
  ({ key, name, kind: "mac" }) as Device;
const limits = (device: string, more: Partial<Limits> = {}): Limits => ({
  device,
  memoryBudget: null,
  heavyWorkOn: null,
  ...more,
});

test("this machine first, then the linked ones by name; a removed one's limits show nowhere", () => {
  const rows = limitRows(
    [
      limits("gone", { memoryBudget: 4 * GB }),
      limits("m1", { memoryBudget: 8 * GB, heavyWorkOn: "compute" }),
      limits("own", { me: true }),
    ],
    [
      mac("m1", "M1"),
      mac("compute", "compute"),
      { key: "p", name: "Phone", kind: "phone" } as Device,
    ]
  );
  expect(rows.map((r) => [r.name, r.limits.memoryBudget])).toEqual([
    ["This machine", null],
    ["compute", null],
    ["M1", 8 * GB],
  ]);
});

test("a zerod that doesn't say which machine it is shows none", () => {
  expect(limitRows([limits("own")], [mac("m1", "M1")])).toEqual([]);
});

test("a budget set elsewhere, between the usual ones, is offered too", () => {
  expect(budgetChoices(null)[0]).toEqual(["No memory limit", 0]);
  const values = budgetChoices(10 * GB).map(([, v]) => v / GB);
  expect(values).toEqual([0, 2, 4, 6, 8, 10, 12, 16, 24, 32, 48, 64]);
});

test("heavy work goes to any machine but its own", () => {
  const rows = limitRows(
    [limits("own", { me: true })],
    [mac("m1", "M1"), mac("compute", "compute")]
  );
  expect(workChoices(rows[2], rows)).toEqual([
    ["Heavy work runs here", ""],
    ["Heavy work on this machine", "own"],
    ["Heavy work on compute", "compute"],
  ]);
  // Its target removed since: said, not shown as here.
  const lost = { ...rows[2], limits: limits("m1", { heavyWorkOn: "gone" }) };
  expect(workChoices(lost, rows).at(-1)).toEqual([
    "Heavy work on a machine that was removed",
    "gone",
  ]);
});

test("a row says what its limits do", () => {
  expect(limitsLine(limits("a"))).toBe("No limit: tasks use the memory they need.");
  expect(limitsLine(limits("a", { memoryBudget: 8 * GB }))).toBe(
    "Over 8 GB, its tasks are warned, and slowed on Linux. When memory runs low, Zero stops their largest command."
  );
});

test("servers sleep after 15 minutes unless set, and never at 0", () => {
  expect(idleChoices(15).map(([, m]) => m)).toEqual([5, 15, 30, 60, 0]);
  expect(idleChoices(45).map(([, m]) => m)).toEqual([5, 15, 30, 45, 60, 0]);
  expect(idleChoices(0).at(-1)).toEqual(["Servers never sleep", 0]);
});
