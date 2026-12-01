import { expect, test } from "bun:test";
import { held, padTitle, quoted } from "./message";

test("a quote puts each line after > and leaves room for the reply", () => {
  expect(quoted("One\n\nTwo")).toBe("> One\n> \n> Two\n\n");
});

test("a pad's name is the first line, without its marks or a folder's slash", () => {
  expect(padTitle("\n## Plan / next\nmore")).toBe("Plan ∕ next");
  expect(padTitle("> quoted words")).toBe("quoted words");
  expect(padTitle("x".repeat(80))).toHaveLength(60);
  expect(padTitle("##")).toBe("Saved");
});

test("a message the CLI holds waits behind what runs; a command can be stopped", () => {
  const mine = { id: "u1", status: "done", kind: { type: "user", text: "Look at this", delivery: { written: 5 } } };
  const step = { id: "c1", status: "running", at: 3, kind: { type: "command", command: `bun test --watch\nmore` } };
  expect(held(mine, [step, mine])).toEqual({ written: 5, behind: "“bun test --watch”", command: "c1", since: 3 });
  expect(held(mine, [mine])).toEqual({ written: 5, behind: "the model" });
  expect(held({ ...mine, kind: { ...mine.kind, delivery: { written: 5, received: 6 } } }, [step])).toBeNull();
  expect(held({ ...mine, kind: { ...mine.kind, text: "<!-- from: zero -->\nhi" } }, [step])).toBeNull();
  expect(held({ id: "u2", status: "done", kind: { type: "user", text: "no word" } }, [step])).toBeNull();
  // Answered, it was read, though its CLI never said so; an answer before it says nothing.
  const answer = { id: "a1", status: "done", kind: { type: "agent", text: "Done." } };
  expect(held(mine, [mine, answer])).toBeNull();
  expect(held(mine, [answer, mine])).toEqual({ written: 5, behind: "the model" });
});
