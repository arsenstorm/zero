import { createFileRoute, redirect } from "@tanstack/react-router";

// The agents' page is Settings › Agents now; the rail's usage ring and links already sent land there.
export const Route = createFileRoute("/agents")({
  beforeLoad: ({ location }) => {
    throw redirect({
      to: "/settings/agents",
      hash: location.hash || undefined,
    });
  },
});
