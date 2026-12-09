import { createFileRoute, redirect } from "@tanstack/react-router";

// GitHub is a part of Settings › Apps now.
export const Route = createFileRoute("/settings/github")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/apps", hash: "github" });
  },
});
