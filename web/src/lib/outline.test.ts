import { expect, test } from "bun:test";
import { layout, pointAt } from "./outline";

test("a tick a message, 10 px apart, centred", () => {
  const l = layout(5, 500);
  expect(l.groups).toEqual([[0, 1], [1, 2], [2, 3], [3, 4], [4, 5]]);
  expect(l.pitch).toBe(10);
  expect(l.top).toBe(225);
});

test("many messages: a tick stands for a run, scrubbed through within its zone", () => {
  const l = layout(200, 500);
  expect(l.groups.length).toBe(50);
  expect(l.groups[0]).toEqual([0, 4]);
  expect(l.pitch).toBe(8);
  expect(pointAt(l.top + 0.1, l)).toEqual({ tick: 0, mark: 0 });
  expect(pointAt(l.top + l.pitch * 1.8, l)).toEqual({ tick: 1, mark: 7 });
  expect(pointAt(0, l)).toBeNull();
});
