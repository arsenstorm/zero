import { expect, test } from "bun:test";
import { zero } from "./zero";

// What the page sends zerod: the ops and their fields, as the socket gets them.
test("the advisor is in the start request and in setAdvisor", async () => {
  const sent: [string, Record<string, unknown>][] = [];
  zero.call = async (op, fields = {}) => {
    sent.push([op, fields]);
    return op === "start" ? { session: "s1" } : null;
  };
  expect(await zero.startTask("Hi", null, "claude", { model: "opus", advisor: "fable", permissions: "auto" })).toBe("s1");
  await zero.setAdvisor("s1", "opus");
  await zero.setAdvisor("s1", null);
  expect(sent[0]).toEqual(["start", { provider: "claude", prompt: "Hi", workspace: undefined, model: "opus", advisor: "fable", permissions: "auto", images: [] }]);
  expect(sent.slice(1)).toEqual([
    ["setAdvisor", { session: "s1", advisor: "opus" }],
    ["setAdvisor", { session: "s1", advisor: null }],
  ]);
});

// A task's follows, kept by task: a details pane opened again draws its Links at once, then reads them again.
test("a task's follows are kept in the store, each read replacing the last", async () => {
  const lists = [[{ topic: "github:pr:1" }], [{ topic: "github:pr:1" }, { topic: "slack:C1" }]];
  zero.call = async (op, fields = {}) => (op === "following" && fields.session === "s1" ? lists.shift() : []);
  await zero.loadFollowing("s1");
  expect(zero.state.follows?.s1).toEqual([{ topic: "github:pr:1" }] as never);
  await zero.loadFollowing("s2");
  await zero.loadFollowing("s1");
  expect(zero.state.follows?.s1?.map((f) => f.topic)).toEqual(["github:pr:1", "slack:C1"]);
  expect(zero.state.follows?.s2).toEqual([]);
});
