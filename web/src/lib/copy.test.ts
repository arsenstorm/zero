import { expect, test } from "bun:test";
import { copyWith } from "./copy";

test("a copy goes to the clipboard and says nothing", async () => {
  const said: string[] = [];
  let held = "";
  await copyWith({ writeText: async (text) => void (held = text) }, "zero://pad/p1", (s) => said.push(s));
  expect(held).toBe("zero://pad/p1");
  expect(said).toEqual([]);
});

test("a copy the browser refuses, or has no clipboard for, is said", async () => {
  const said: string[] = [];
  await copyWith({ writeText: () => Promise.reject(new Error("NotAllowedError")) }, "x", (s) => said.push(s));
  await copyWith(undefined, "x", (s) => said.push(s));
  expect(said).toHaveLength(2);
  expect(said[0]).toContain("couldn't copy");
});
