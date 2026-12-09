import { createFileRoute } from "@tanstack/react-router";
import { AdvancedSettings } from "../components/general-settings";

export const Route = createFileRoute("/settings/advanced")({
  component: AdvancedSettings,
});
