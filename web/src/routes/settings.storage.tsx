import { createFileRoute } from "@tanstack/react-router";
import { StorageSettings } from "../components/storage-settings";

export const Route = createFileRoute("/settings/storage")({
  component: StorageSettings,
});
