import { createFileRoute, redirect } from "@tanstack/react-router";

// Storage is Settings › Disk space now.
export const Route = createFileRoute("/settings/storage")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/disk" });
  },
});
