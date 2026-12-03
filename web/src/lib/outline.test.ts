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

const said = (id: string, text: string) => ({ id, kind: { type: "user" as const, text }, status: "done" as const });
const answered = (id: string, text: string, finalAnswer = true) => ({ id, kind: { type: "agent" as const, text, finalAnswer }, status: "done" as const });

test("the kept outline extended from the items held: the last mark's answer, then each new message, Zero's left out", async () => {
  const { extend } = await import("./outline");
  const kept = [{ id: "m1", text: "first", answer: "one" }, { id: "m2", text: "second", answer: null }];
  const items = [said("m2", "second"), answered("a2", "working", false), answered("a2f", "two"), said("z", "<!-- from: zero -->\nwoken"), said("m3", "third")];
  expect(extend(kept, items)).toEqual([kept[0], { id: "m2", text: "second", answer: "two" }, { id: "m3", text: "third", answer: null }]);
  // The items held don't reach the last mark (a rewind took it, or many turns came): read again.
  expect(extend(kept, [said("m9", "later")])).toBeNull();
  expect(extend([], items)).toBeNull();
  // Cut as zerod cuts, by characters.
  expect(extend([{ id: "m", text: "" }], [said("m", "😀".repeat(301))])![0].text).toBe("😀".repeat(300));
});
