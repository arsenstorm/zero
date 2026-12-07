import { createFileRoute, lazyRouteComponent } from "@tanstack/react-router";

// Loaded when opened: xterm.js stays out of the first load.
export const Route = createFileRoute("/terminal")({
  component: lazyRouteComponent(
    () => import("../components/terminal-pane"),
    "TerminalPane"
  ),
});
