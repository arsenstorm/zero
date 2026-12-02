import { createFileRoute, redirect } from "@tanstack/react-router";

// Accounts moved to the Agents page.
export const Route = createFileRoute("/settings/accounts")({
  beforeLoad: () => {
    throw redirect({ to: "/agents", hash: "accounts" });
  },
});
