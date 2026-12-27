import { expect, test } from "bun:test";
import { placeOf, workersOf } from "./zero";

const task = (id: string, parent?: string) => ({
  id,
  provider: "claude" as const,
  cwd: "/x",
  parent,
});
const tasks = [
  task("b-lead"),
  task("c-one", "b-lead"),
  task("a-two", "b-lead"),
  task("d-deep", "c-one"),
  task("e-deeper", "d-deep"),
];

test("a lead's workers, oldest first; theirs aren't its", () => {
  expect(workersOf(tasks, "b-lead").map((t) => t.id)).toEqual([
    "a-two",
    "c-one",
  ]);
});

test("a lead's workers as dragged, one never dragged after them", () => {
  const three = [...tasks, task("b-three", "b-lead")];
  expect(
    workersOf(three, "b-lead", ["c-one", "b-lead", "a-two"]).map((t) => t.id)
  ).toEqual(["c-one", "a-two", "b-three"]);
});

test("where a task sits: under its lead, by the rows from its lead's worker down to it", () => {
  expect(placeOf(tasks, "b-lead")).toBeNull();
  expect(placeOf(tasks, "c-one")).toEqual({ lead: "b-lead", path: ["c-one"] });
  expect(placeOf(tasks, "e-deeper")).toEqual({
    lead: "b-lead",
    path: ["c-one", "d-deep", "e-deeper"],
  });
  expect(placeOf(tasks, "unknown")).toBeNull();
});
