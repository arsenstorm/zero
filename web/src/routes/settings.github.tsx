import { createFileRoute } from "@tanstack/react-router";
import { GitHubSettings } from "../components/Settings";

export const Route = createFileRoute("/settings/github")({
  component: GitHubSettings,
});
