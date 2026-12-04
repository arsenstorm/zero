import { createFileRoute } from "@tanstack/react-router";
import { WorkspacesSettings } from "../components/Settings";

export const Route = createFileRoute("/settings/workspaces")({
  component: WorkspacesSettings,
});
