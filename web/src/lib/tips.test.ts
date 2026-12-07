import { expect, test } from "bun:test";
import { tipOf } from "./tips";

// An element's attributes and words, as tipOf reads them.
function control(attrs: Record<string, string>, text = "") {
  const a = new Map(Object.entries(attrs));
  return {
    textContent: text,
    getAttribute: (k: string) => a.get(k) ?? null,
    setAttribute: (k: string, v: string) => a.set(k, v),
    hasAttribute: (k: string) => a.has(k),
    removeAttribute: (k: string) => a.delete(k),
    a,
  };
}

test("a control's title becomes its tip, and stays its name or description", () => {
  const icon = control({ title: "Back" });
  expect(tipOf(icon as unknown as Element)).toBe("Back");
  expect([icon.a.has("title"), icon.a.get("aria-label")]).toEqual([
    false,
    "Back",
  ]);
  // The title changed by the page: the name follows.
  icon.a.set("title", "Nothing to go back to");
  expect(tipOf(icon as unknown as Element)).toBe("Nothing to go back to");
  expect(icon.a.get("aria-label")).toBe("Nothing to go back to");

  const worded = control({ title: "Sort, pause or unarchive tasks" }, "Tasks");
  tipOf(worded as unknown as Element);
  expect([
    worded.a.get("aria-label"),
    worded.a.get("aria-description"),
  ]).toEqual([undefined, "Sort, pause or unarchive tasks"]);

  const same = control({ title: "More", "aria-label": "More" });
  tipOf(same as unknown as Element);
  expect(same.a.has("aria-description")).toBe(false);
  // Hovered again, no title left: the words kept.
  expect(tipOf(same as unknown as Element)).toBe("More");
});
