import { createFileRoute } from "@tanstack/react-router";
import { AppsSettings } from "../components/settings";

export const Route = createFileRoute("/settings/apps")({
  component: AppsSettings,
});
