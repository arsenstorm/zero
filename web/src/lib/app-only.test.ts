import { expect, test } from "bun:test";
import { changedKeys, machineLines, machinesOf } from "./app-only";

test("the Macs are told on the first look, then only when the set changes", () => {
  expect(changedKeys(null, [])).toEqual([]);
  expect(changedKeys(null, ["b", "a"])).toEqual(["a", "b"]);
  expect(changedKeys(["a", "b"], ["b", "a", "a"])).toBeNull();
  expect(changedKeys(["a", "b"], ["a"])).toEqual(["a"]);
  expect(changedKeys([], [])).toBeNull();
});

test("the machines are told again when a relay, an id or a key changes, not only the keys", () => {
  const one = { relay: "wss://r/a", mac: "m1", macKey: "K1" };
  const told = changedKeys(null, machineLines(machinesOf([one])));
  expect(machinesOf([one])).toEqual([
    { relay: "wss://r/a", mac: "m1", key: "K1" },
  ]);
  expect(changedKeys(told, machineLines(machinesOf([one])))).toBeNull();
  expect(
    changedKeys(
      told,
      machineLines(machinesOf([{ ...one, relay: "wss://r/b" }]))
    )
  ).not.toBeNull();
});
