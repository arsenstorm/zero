import { createFileRoute } from "@tanstack/react-router";
import { AgentsSettings } from "../components/agents-settings";

export const Route = createFileRoute("/settings/agents")({
  component: AgentsSettings,
});
