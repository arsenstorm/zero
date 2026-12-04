import { createFileRoute } from "@tanstack/react-router";
import { InboxSettings } from "../components/settings";

export const Route = createFileRoute("/settings/inbox")({
  component: InboxSettings,
});
