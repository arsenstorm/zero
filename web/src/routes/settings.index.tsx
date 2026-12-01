import { createFileRoute, redirect } from "@tanstack/react-router";

// Settings has one page so far: its accounts.
export const Route = createFileRoute("/settings/")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/accounts" });
  },
});
