import { expect, test } from "bun:test";
import { zero } from "../lib/zero";
import { fileUpTo } from "./ops";

test("a file read up to a point: part after part, each from where the last ended, joined from 0", async () => {
  const asked: (number | undefined)[] = [];
  const parts: Record<number, { text: string; more?: number }> = {
    0: { text: "aa", more: 2 },
    2: { text: "bb", more: 4 },
    4: { text: "cc", more: 6 },
  };
  (zero as { call?: unknown }).call = (
    _op: string,
    fields: { at?: number }
  ) => {
    asked.push(fields.at);
    const part = parts[fields.at ?? 0];
    return Promise.resolve({
      path: "a.txt",
      size: 8,
      at: fields.at ?? 0,
      ...part,
    });
  };
  const got = await fileUpTo("s1", "a.txt", 5);
  expect(asked).toEqual([undefined, 2, 4]);
  expect(got).toMatchObject({ at: 0, text: "aabbcc", more: 6 });
  (zero as { call?: unknown }).call = Object.getPrototypeOf(zero).call;
});
