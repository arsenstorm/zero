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
  // The writes zerod names beyond those, by their action.
  const fields = [{ name: "Title", from: "Old", to: "New" }];
  expect(linearTitle({ issue, action: "update", fields })).toBe(
    "Change ENG-12?"
  );
  expect(linearTitle({ issue, action: "reply", comment: "Yes" })).toBe(
    "Reply on ENG-12?"
  );
  expect(linearTitle({ issue, action: "edit", comment: "Yes" })).toBe(
    "Edit a comment on ENG-12?"
  );
  const link = [
    { name: "Link", from: null, to: "https://github.com/o/r/pull/4" },
  ];
  expect(linearTitle({ issue, action: "link", fields: link })).toBe(
    "Link ENG-12 to github.com?"
  );
  expect(linearTitle({ issue, action: "link", fields: [] })).toBe(
    "Link ENG-12?"
  );
  // A new issue has none yet: named by its team's key when it has one.
  const team = [{ name: "Team", from: null, to: "BET · Better Stack" }];
  expect(linearTitle({ issue: null, action: "create", fields: team })).toBe(
    "Create an issue in BET?"
  );
  expect(linearTitle({ issue: null, action: "create", fields: [] })).toBe(
    "Create an issue?"
  );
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
