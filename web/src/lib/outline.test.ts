import { expect, test } from "bun:test";
import { must } from "./must";
import { layout, pointAt } from "./outline";

test("a tick a message, 10 px apart, centred", () => {
  const l = layout(5, 500);
  expect(l.groups).toEqual([
    [0, 1],
    [1, 2],
    [2, 3],
    [3, 4],
    [4, 5],
  ]);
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

const said = (id: string, text: string) => ({
  id,
  kind: { type: "user" as const, text },
  status: "done" as const,
});
const answered = (id: string, text: string, finalAnswer = true) => ({
  id,
  kind: { type: "agent" as const, text, finalAnswer },
  status: "done" as const,
});

test("the kept outline extended from the items held: the last mark's answer, then each new message, Zero's left out", async () => {
  const { extend } = await import("./outline");
  const marks = [
    { id: "m1", text: "first", answer: "one" },
    { id: "m2", text: "second", answer: null },
  ];
  const items = [
    said("m2", "second"),
    answered("a2", "working", false),
    answered("a2f", "two"),
    said("z", "<!-- from: zero -->\nwoken"),
    said("m3", "third"),
  ];
  expect(extend({ marks }, items)).toEqual({
    marks: [
      marks[0],
      { id: "m2", text: "second", answer: "two" },
      { id: "m3", text: "third", answer: null },
    ],
    closed: false,
  });
  // Cut as zerod cuts, by characters.
  expect(
    must(
      extend({ marks: [{ id: "m", text: "" }] }, [said("m", "😀".repeat(301))]),
      "The cut outline"
    ).marks[0].text
  ).toBe("😀".repeat(300));
  // A mark held twice (a rewind back past the last one): read again.
  expect(extend({ marks, closed: true }, [said("m1", "first")])).toBeNull();
});

test("a task Zero and its workers drive: no message of the user's held, still extended", async () => {
  const { extend } = await import("./outline");
  const marks = [
    { id: "m1", text: "first", answer: "one" },
    { id: "m2", text: "go on", answer: null },
  ];
  const wake = (id: string) => said(id, `<!-- from: worker -->\nreport ${id}`);
  const tail = [
    wake("w1"),
    answered("w1a", "noted"),
    wake("w2"),
    answered("w2a", "noted again"),
  ];
  // As read: a message after the last mark is held, so its turn has ended; the answers after it aren't its.
  const kept = must(extend({ marks }, tail, true), "The outline read");
  expect(kept).toEqual({ marks, closed: true });
  // More reports and answers: nothing to read, nothing changes.
  expect(
    extend(kept, [...tail.slice(2), wake("w3"), answered("w3a", "and again")])
  ).toEqual(kept);
  // The user writes: a new mark, and its answer when it comes.
  expect(
    must(
      extend(kept, [...tail, said("m3", "stop")]),
      "The new mark's outline"
    ).marks.at(-1)
  ).toEqual({
    id: "m3",
    text: "stop",
    answer: null,
  });
  // A long turn of the last mark's, still going: its answer is its own when it comes.
  const long = must(
    extend({ marks, closed: false }, [
      answered("s1", "step", false),
      answered("f", "done"),
    ]),
    "The long turn's outline"
  );
  expect(long.marks.at(-1)?.answer).toBe("done");
  // Not known whether its turn ended, and a final answer comes: read again, rather than guess.
  expect(extend({ marks }, [answered("s1", "step", false)], true)).toEqual({
    marks,
    closed: undefined,
  });
  expect(
    extend({ marks, closed: undefined }, [answered("f", "done")])
  ).toBeNull();
});
