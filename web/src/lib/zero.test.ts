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
