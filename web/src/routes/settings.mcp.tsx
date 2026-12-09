import { createFileRoute, redirect } from "@tanstack/react-router";

// MCP servers are Settings › Tools now.
export const Route = createFileRoute("/settings/mcp")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/tools" });
  },
});
