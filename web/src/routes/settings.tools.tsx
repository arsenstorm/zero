import { createFileRoute } from "@tanstack/react-router";
import { McpSettings } from "../components/mcp-settings";

export const Route = createFileRoute("/settings/tools")({
  component: McpSettings,
});
