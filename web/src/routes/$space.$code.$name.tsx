import { createFileRoute, Link } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { EmptyState, emptyAction } from "../components/empty-state";
import { TaskPage } from "../components/task-page";
import type { Kept } from "../lib/kept";
import { byCode, learnCode } from "../lib/task-path";
import { useZero, zero } from "../lib/zero";

// A task's page by its address (lib/task-path.ts): the code finds it, among the tasks listed, else zerod resolves it
// (archived, moved, another machine's not listed yet: urls.rs locate).
export const Route = createFileRoute("/$space/$code/$name")({
  component: CodedTask,
});

function CodedTask() {
  const { code } = Route.useParams();
  const listed = useZero((s) => byCode(code, s.tasks));
  const ready = useZero((s) => s.status === "ready");
  const [resolved, setResolved] = useState<Kept<string | null>>(null);
  const answer = resolved?.id === code ? resolved.value : undefined;
  useEffect(() => {
    if (listed || !ready) {
      return;
    }
    let gone = false;
    zero.call("locate", { short: code }).then(
      (reply) => {
        const { id } = reply as { id: string };
        learnCode(code, id);
        if (!gone) {
          setResolved({ id: code, value: id });
        }
      },
      () => !gone && setResolved({ id: code, value: null })
    );
    return () => {
      gone = true;
    };
  }, [code, listed, ready]);
  const id = listed ?? answer;
  if (id) {
    return <TaskPage id={id} />;
  }
  if (answer === null) {
    return (
      <EmptyState
        detail="It may be in Archived tasks, or saved in Later."
        role="alert"
        title="No task has this address"
      >
        <Link className={emptyAction} to="/archived">
          Archived tasks
        </Link>
        <Link className={emptyAction} to="/">
          Go to the tasks
        </Link>
      </EmptyState>
    );
  }
  return null;
}
