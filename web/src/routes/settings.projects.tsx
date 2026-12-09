import { createFileRoute } from "@tanstack/react-router";
import { ProjectsSettings } from "../components/settings";

export const Route = createFileRoute("/settings/projects")({
  component: ProjectsSettings,
});
