import { expect, test } from "bun:test";
import { dockOrder } from "./dock";

test("the dock shows a provider's questions, then the agent's asks, then approvals", () => {
  const asks = [
    { id: "a1" },
    { id: "q1", request: "r1" },
    { id: "a2" },
  ] as never;
  expect(dockOrder(asks, [{ id: "p1" }] as never).map((c) => c.id)).toEqual([
    "q1",
    "a1",
    "a2",
    "p1",
  ]);
});
