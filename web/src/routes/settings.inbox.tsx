import { createFileRoute, redirect } from "@tanstack/react-router";

// The Inbox's settings are Settings › Notifications now.
export const Route = createFileRoute("/settings/inbox")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/notifications" });
  },
});
