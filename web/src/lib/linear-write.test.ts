import { expect, test } from "bun:test";
import { linearTitle } from "./linear-write";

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
