import { expect, test } from "bun:test";
import { inTurn } from "./in-turn";

test("steps run one after another, in order, each after the last ended", async () => {
  const seen: string[] = [];
  await inTurn([30, 0, 10], async (ms) => {
    seen.push(`start ${ms}`);
    await new Promise((done) => setTimeout(done, ms));
    seen.push(`end ${ms}`);
  });
  expect(seen).toEqual([
    "start 30",
    "end 30",
    "start 0",
    "end 0",
    "start 10",
    "end 10",
  ]);
});

test("a step that fails stops the rest", async () => {
  const seen: number[] = [];
  const run = inTurn(new Set([1, 2, 3]), (n) => {
    seen.push(n);
    return n === 2 ? Promise.reject(new Error("two")) : Promise.resolve();
  });
  await expect(run).rejects.toThrow("two");
  expect(seen).toEqual([1, 2]);
});
