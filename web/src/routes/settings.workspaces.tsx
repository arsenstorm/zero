import { createFileRoute } from "@tanstack/react-router";
import { WorkspacesSettings } from "../components/settings";

export const Route = createFileRoute("/settings/workspaces")({
  component: WorkspacesSettings,
});
