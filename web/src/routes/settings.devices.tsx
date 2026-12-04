import { createFileRoute } from "@tanstack/react-router";
import { DevicesSettings } from "../components/devices-settings";

export const Route = createFileRoute("/settings/devices")({
  component: DevicesSettings,
});
