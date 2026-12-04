import { createFileRoute } from "@tanstack/react-router";
import { LinearSettings } from "../components/settings";

export const Route = createFileRoute("/settings/linear")({
  component: LinearSettings,
});
