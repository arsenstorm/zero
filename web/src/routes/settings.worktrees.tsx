import { createFileRoute } from "@tanstack/react-router";
import { WorktreesSettings } from "../components/storage-settings";

export const Route = createFileRoute("/settings/worktrees")({
  component: WorktreesSettings,
});
