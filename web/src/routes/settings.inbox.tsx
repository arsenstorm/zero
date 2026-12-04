import { createFileRoute } from "@tanstack/react-router";
import { InboxSettings } from "../components/Settings";

export const Route = createFileRoute("/settings/inbox")({
  component: InboxSettings,
});
