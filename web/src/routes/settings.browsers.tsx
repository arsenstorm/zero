import { createFileRoute } from "@tanstack/react-router";
import { BrowsersSettings } from "../components/browsers-settings";

export const Route = createFileRoute("/settings/browsers")({
  component: BrowsersSettings,
});
