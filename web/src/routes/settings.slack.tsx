import { createFileRoute } from "@tanstack/react-router";
import { SlackSettings } from "../components/Settings";

export const Route = createFileRoute("/settings/slack")({
  component: SlackSettings,
});
