import { expect, test } from "bun:test";
import { age, counts, kept, sorted } from "./issues";
import type { Issue } from "./zero";

const issue = (
  ticket: string,
  state: Issue["state"],
  since: number
): Issue => ({ ticket, state, text: "", since });

test("on the user first, the longest in a state first", () => {
  const all = [
    issue("A", "done", 1),
    issue("B", "working", 5),
    issue("C", "you", 9),
    issue("D", "working", 2),
  ];
  expect(sorted(all).map((i) => i.ticket)).toEqual(["C", "D", "B", "A"]);
  expect(counts(all)).toEqual([
    { state: "you", count: 1 },
    { state: "working", count: 2 },
    { state: "done", count: 1 },
  ]);
});

test("rows keep the order they were shown in; a new one goes last", () => {
  const all = [
    issue("A", "done", 1),
    issue("B", "you", 5),
    issue("N", "you", 0),
  ];
  expect(kept(all, ["A", "B", "Gone"]).map((i) => i.ticket)).toEqual([
    "A",
    "B",
    "N",
  ]);
});

test("an age in minutes, hours, then days", () => {
  const minute = 60_000;
  expect([
    age(0, 14 * minute),
    age(0, 3 * 60 * minute),
    age(0, 49 * 60 * minute),
    age(5, 0),
  ]).toEqual(["14m", "3h", "2d", "0m"]);
});
