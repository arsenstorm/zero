import { expect, test } from "bun:test";
import { padTitle, quoted } from "./message";

test("a quote puts each line after > and leaves room for the reply", () => {
  expect(quoted("One\n\nTwo")).toBe("> One\n> \n> Two\n\n");
});

test("a pad's name is the first line, without its marks or a folder's slash", () => {
  expect(padTitle("\n## Plan / next\nmore")).toBe("Plan ∕ next");
  expect(padTitle("> quoted words")).toBe("quoted words");
  expect(padTitle("x".repeat(80))).toHaveLength(60);
  expect(padTitle("##")).toBe("Saved");
});
