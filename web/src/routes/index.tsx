import { createFileRoute } from "@tanstack/react-router";
import { NewTask } from "../components/new-task";

// Home: on a wide screen, New task beside the list; on a phone, the list alone (the root hides this page).
export const Route = createFileRoute("/")({
  component: () => <NewTask home />,
});
