import { expect, test } from "bun:test";
import { findLoops, type Loop, refusal, slug } from "./loops";

const loop = (name: string, description = ""): Loop => ({ name, description, body: "", workspace: "zero", children: [], uses: [] });

test("a typed name becomes a slug, as the Mac's", () => {
  expect(slug("  Ship It! now ")).toBe("ship-it-now");
  expect(slug("Café—plan")).toBe("caf-plan");
  expect(slug("---")).toBe("");
});

test("a name that exists or runs long is refused", () => {
  expect(refusal("Review", [loop("review")])).toBe("@review exists already");
  expect(refusal("a".repeat(61), [])).toBe("At most 60 characters");
  expect(refusal("new one", [loop("review")])).toBeNull();
});

test("found by name or description, numbers in order", () => {
  const all = [loop("loop-10"), loop("loop-2", "Checks the PR"), loop("ship")];
  expect(findLoops(all, "").map((l) => l.name)).toEqual(["loop-2", "loop-10", "ship"]);
  expect(findLoops(all, "pr").map((l) => l.name)).toEqual(["loop-2"]);
});
