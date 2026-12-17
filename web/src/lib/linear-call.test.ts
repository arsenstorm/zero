import { expect, test } from "bun:test";
import { changeRows, changeWords, linearCall } from "./linear-call";

test("a call zerod couldn't name: each change with its arguments, variables filled in", () => {
  const call = `mutation Edit($id: String!, $input: IssueUpdateInput!) {
  issueUpdate(id: $id, input: $input) { success issue { identifier } }
  reply: commentCreate(input: { issueId: "U-12", parentId: "c1", body: """Done.
Shipped in #4""" }) { success }
}

variables: {"id":"U-12","input":{"description":"## Why\\n\\nIt broke.","priority":2,"labelIds":["l1","l2"]}}`;
  expect(linearCall(call)).toEqual([
    {
      field: "issueUpdate",
      args: {
        id: "U-12",
        input: {
          description: "## Why\n\nIt broke.",
          priority: 2,
          labelIds: ["l1", "l2"],
        },
      },
    },
    {
      field: "commentCreate",
      args: {
        input: {
          issueId: "U-12",
          parentId: "c1",
          body: "Done.\nShipped in #4",
        },
      },
    },
  ]);
});

test("literal values: strings with escapes, numbers, enums, lists, null; a query or junk is none", () => {
  expect(
    linearCall(
      'mutation { issueUpdate(id: "a\\"b", input: { estimate: 3.5, dueDate: null, sort: DESC, ids: [1, 2] }) { success } }'
    )
  ).toEqual([
    {
      field: "issueUpdate",
      args: {
        id: 'a"b',
        input: { estimate: 3.5, dueDate: null, sort: "DESC", ids: [1, 2] },
      },
    },
  ]);
  expect(linearCall("query { viewer { id } }")).toBeNull();
  expect(linearCall("mutation { issueUpdate(")).toBeNull();
  expect(linearCall("echo hi")).toBeNull();
});

test("each change in words, its issue named once, and its fields as rows with input's at the top", () => {
  const [update, reply] =
    linearCall(`mutation {
  issueUpdate(id: "U-12", input: { stateId: "s1", assigneeId: null }) { success }
  commentCreate(input: { issueId: "U-12", parentId: "c1", body: "ok" }) { success }
}`) ?? [];
  expect(update && changeWords(update)).toBe("Update U-12");
  expect(update && changeRows(update)).toEqual([
    { key: "stateId", value: "s1" },
    { key: "assigneeId", value: null },
  ]);
  expect(reply && changeWords(reply)).toBe("Reply on U-12");
  expect(changeWords({ field: "projectUpdate", args: {} })).toBe(
    "projectUpdate"
  );
});
