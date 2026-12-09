import { createFileRoute, redirect } from "@tanstack/react-router";

// Accounts are Settings › Agents' now.
export const Route = createFileRoute("/settings/accounts")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/agents", hash: "accounts" });
  },
});
