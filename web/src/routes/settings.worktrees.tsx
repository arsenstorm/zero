import { createFileRoute } from "@tanstack/react-router";
import { WorktreesSettings } from "../components/StorageSettings";

export const Route = createFileRoute("/settings/worktrees")({
  component: WorktreesSettings,
});
