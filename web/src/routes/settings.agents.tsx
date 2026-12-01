import { createFileRoute } from "@tanstack/react-router";
import { AgentsSettings } from "../components/Settings";

export const Route = createFileRoute("/settings/agents")({ component: AgentsSettings });
