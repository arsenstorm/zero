import { createFileRoute } from "@tanstack/react-router";
import { BrowsersSettings } from "../components/BrowsersSettings";

export const Route = createFileRoute("/settings/browsers")({
  component: BrowsersSettings,
});
