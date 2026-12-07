import { expect, test } from "bun:test";
import { changedKeys } from "./app-only";

test("the Macs are told on the first look, then only when the set changes", () => {
  expect(changedKeys(null, [])).toEqual([]);
  expect(changedKeys(null, ["b", "a"])).toEqual(["a", "b"]);
  expect(changedKeys(["a", "b"], ["b", "a", "a"])).toBeNull();
  expect(changedKeys(["a", "b"], ["a"])).toEqual(["a"]);
  expect(changedKeys([], [])).toBeNull();
});
