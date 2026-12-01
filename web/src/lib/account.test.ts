import { expect, test } from "bun:test";
import { type Machine, thisMachine } from "./account";

const machine = (mac: string): Machine => ({ signing: `s-${mac}`, noise: "n", relay: "wss://relay.example", mac });

test("this Mac's row: by its id, else the account's only machine", () => {
  const two = [machine("a1"), machine("b2")];
  expect(thisMachine(two, "b2")?.mac).toBe("b2");
  // A code-paired page on a later Mac: no relay id, so only its own accountKept finds it among several.
  expect(thisMachine(two, null)).toBeUndefined();
  expect(thisMachine([machine("a1")], null)?.mac).toBe("a1");
  expect(thisMachine(two, "c3")).toBeUndefined();
  expect(thisMachine(undefined, "a1")).toBeUndefined();
});
