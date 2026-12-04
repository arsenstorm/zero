import { expect, test } from "bun:test";
import { reasonAt } from "./tap-reason";

const control = (attrs: Record<string, string>) => {
  const box = { left: 10, top: 20, width: 100, height: 30 } as DOMRect;
  const el = {
    getAttribute: (name: string) => attrs[name] ?? null,
    getBoundingClientRect: () => box,
  };
  const matches =
    ("disabled" in attrs || attrs["aria-disabled"] === "true") &&
    "title" in attrs;
  return { closest: () => (matches ? el : null) } as unknown as Element;
};

test("a tap on a disabled control with a title says it; any other says nothing", () => {
  expect(
    reasonAt(control({ disabled: "", title: "Not through the relay" }))?.text
  ).toBe("Not through the relay");
  expect(
    reasonAt(control({ "aria-disabled": "true", title: "Why" }))?.text
  ).toBe("Why");
  expect(reasonAt(control({ disabled: "", title: "  " }))).toBeNull();
  expect(reasonAt(control({ title: "Enabled" }))).toBeNull();
  expect(reasonAt(null)).toBeNull();
});
