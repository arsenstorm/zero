import { createFileRoute } from "@tanstack/react-router";
import { ShortcutsSettings } from "../components/general-settings";

export const Route = createFileRoute("/settings/shortcuts")({
  component: ShortcutsSettings,
});
