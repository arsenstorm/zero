import { createFileRoute, redirect } from "@tanstack/react-router";

// Slack is a part of Settings › Apps now.
export const Route = createFileRoute("/settings/slack")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/apps", hash: "slack" });
  },
});
