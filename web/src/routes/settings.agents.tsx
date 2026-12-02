import { createFileRoute, redirect } from "@tanstack/react-router";

// The agents' defaults moved to the Agents page.
export const Route = createFileRoute("/settings/agents")({
  beforeLoad: () => {
    throw redirect({ to: "/agents", hash: "defaults" });
  },
});
