import { expect, test } from "bun:test";
import { streaming } from "./streaming";

const before = "The files:\n\n";

test("a table is held back until the line under its head is whole", () => {
  for (const part of [
    "| File",
    "| File | Lines |",
    "| File | Lines |\n",
    "| File | Lines |\n| --- |",
    "| File | Lines |\n| --- | :",
  ]) {
    expect(streaming(before + part)).toBe("The files:");
  }
  expect(streaming(`${before}| File | Lines |\n| --- | --- |\n| a.rs`)).toBe(
    `${before}| File | Lines |\n| --- | --- |\n| a.rs`
  );
});

test("a table that opens the reply is held back too", () => {
  expect(streaming("| File | Lines |")).toBe("");
});

test("a | in a code block or within a paragraph is left alone", () => {
  expect(streaming("```sh\n\n| grep x")).toBe("```sh\n\n| grep x");
  expect(streaming("a | b")).toBe("a | b");
});

test("the marks before a held table are still closed", () => {
  expect(streaming("**Files\n\n| File")).toBe("**Files**");
});
