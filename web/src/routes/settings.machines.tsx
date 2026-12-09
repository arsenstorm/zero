import { createFileRoute } from "@tanstack/react-router";
import { MachinesSettings } from "../components/devices-settings";

export const Route = createFileRoute("/settings/machines")({
  component: MachinesSettings,
});
