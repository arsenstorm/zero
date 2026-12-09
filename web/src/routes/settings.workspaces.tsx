import { createFileRoute, redirect } from "@tanstack/react-router";

// Workspaces are Settings › Projects now.
export const Route = createFileRoute("/settings/workspaces")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/projects" });
  },
});
