import { createFileRoute } from "@tanstack/react-router";
import { TaskPage } from "../components/task-page";

// A task's old address (lib/task-path.ts): still opens it, and gives way to its new one once its code is known.
export const Route = createFileRoute("/t/$id")({ component: OldTask });

function OldTask() {
  const { id } = Route.useParams();
  return <TaskPage id={id} />;
}
