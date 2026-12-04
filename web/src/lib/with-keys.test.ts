import { expect, test } from "bun:test";
import { withKeys } from "./with-keys";

test("equal texts get keys of their own, each kept when another text goes", () => {
  expect(withKeys(["a", "b", "a"]).map((k) => k.key)).toEqual([
    "0:a",
    "0:b",
    "1:a",
  ]);
  expect(withKeys(["b", "a"]).map((k) => k.key)).toEqual(["0:b", "0:a"]);
});

test("a text that looks like a key doesn't take another's", () => {
  const keys = withKeys(["1:a", "a", "a"]).map((k) => k.key);
  expect(new Set(keys).size).toBe(3);
});

test("items keyed by a text of their own", () => {
  expect(withKeys([{ n: "x" }, { n: "x" }], (i) => i.n)[1]).toEqual({
    key: "1:x",
    item: { n: "x" },
  });
});
