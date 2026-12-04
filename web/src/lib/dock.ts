import type { Approval, Ask } from "./zero";

// The dock's order, the Mac's AskDock.ids: a provider's questions (their copies among the asks), the agent's asks, then
// approvals.
export const dockOrder = (asks: Ask[], approvals: Approval[]) => [
  ...asks.filter((a) => a.request).map((a) => ({ id: a.id, ask: a })),
  ...asks.filter((a) => !a.request).map((a) => ({ id: a.id, ask: a })),
  ...approvals.map((a) => ({ id: a.id, approval: a })),
];
