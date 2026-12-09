import { createFileRoute } from "@tanstack/react-router";
import { DiskSettings } from "../components/storage-settings";

export const Route = createFileRoute("/settings/disk")({
  component: DiskSettings,
});
