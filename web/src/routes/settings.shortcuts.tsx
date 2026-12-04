import { createFileRoute } from "@tanstack/react-router";
import { ShortcutsSettings } from "../components/GeneralSettings";

export const Route = createFileRoute("/settings/shortcuts")({
  component: ShortcutsSettings,
});
