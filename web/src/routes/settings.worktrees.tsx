import { createFileRoute, redirect } from "@tanstack/react-router";

// Worktrees are Settings › Disk space's project copies now.
export const Route = createFileRoute("/settings/worktrees")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/disk", hash: "project-copies" });
  },
});
