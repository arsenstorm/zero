import { createFileRoute, redirect } from "@tanstack/react-router";

// Linear is a part of Settings › Apps now.
export const Route = createFileRoute("/settings/linear")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/apps", hash: "linear" });
  },
});
