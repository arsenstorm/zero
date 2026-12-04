import { expect, test } from "bun:test";
import { forTask } from "./kept";

test("what was kept for a task is read on that task only", () => {
  expect(forTask({ id: "a", value: "Zero couldn't queue it" }, "a")).toBe(
    "Zero couldn't queue it"
  );
  expect(forTask({ id: "a", value: "Zero couldn't queue it" }, "b")).toBeNull();
  expect(forTask(null, "a")).toBeNull();
});

test("rows read for one task never show on another", () => {
  expect(forTask({ id: "a", value: [{ driving: true }] }, "b") ?? []).toEqual(
    []
  );
});
