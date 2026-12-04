import { createFileRoute } from "@tanstack/react-router";
import { GeneralSettings } from "../components/general-settings";

export const Route = createFileRoute("/settings/general")({
  component: GeneralSettings,
});
