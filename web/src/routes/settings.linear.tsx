import { createFileRoute } from "@tanstack/react-router";
import { LinearSettings } from "../components/Settings";

export const Route = createFileRoute("/settings/linear")({
  component: LinearSettings,
});
