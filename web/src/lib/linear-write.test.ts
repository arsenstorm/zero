import { expect, test } from "bun:test";
import { hasFolds, linearFolds, linearTitle } from "./linear-write";

const issue = { id: "ENG-12", title: "Export", url: "https://linear.app/x" };
const state = (name: string) => ({ name, type: "started", color: "#f2c94c" });

test("a Linear write says what it does", () => {
  const move = { from: state("In Progress"), to: state("In Review") };
  expect(linearTitle({ issue, comment: "Done", state: move })).toBe(
    "Comment on ENG-12 and move it?"
  );
  expect(linearTitle({ issue, state: move })).toBe("Move ENG-12?");
  expect(linearTitle({ issue, comment: "Done" })).toBe("Comment on ENG-12?");
});

test("Linear's folded sections: the title alone, folded; open, the title in bold over its words", () => {
  const text =
    "PM: check it.\n\n+++ Further details for humans\n\nBefore and after.\n+++\n\nDone.";
  expect(linearFolds(text, false)).toBe(
    "PM: check it.\n\n▸ Further details for humans\n\nDone."
  );
  expect(linearFolds(text, true)).toBe(
    "PM: check it.\n\n**Further details for humans**\n\nBefore and after.\n\nDone."
  );
  expect(linearFolds("+++ Open\nruns on", false)).toBe("▸ Open\n");
  expect(hasFolds(text)).toBe(true);
  expect(hasFolds("no folds")).toBe(false);
});
