import { createFileRoute } from "@tanstack/react-router";
import { CommandsSettings } from "../components/commands-settings";

export const Route = createFileRoute("/settings/commands")({
  component: CommandsSettings,
});
