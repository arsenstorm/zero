import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { LoopsList, NewLoop, useLoops } from "../components/Loops";
import { PhoneBar } from "../components/PhoneBar";
import { EmptyState } from "../components/EmptyState";
import { PageSkeleton } from "../components/ui/skeleton";
import { primary } from "../components/ui/look";

export const Route = createFileRoute("/loops/")({ component: LoopsIndex });

// On a phone, Loops is its list; wider, the sidebar lists them and the first opens, or the page says there are none.
function LoopsIndex() {
  const { all, here } = useLoops();
  const navigate = useNavigate();
  const [naming, setNaming] = useState(false);
  const top = here?.[0]?.name;
  useEffect(() => {
    if (top && matchMedia("(min-width: 768px)").matches) navigate({ to: "/loops/$name", params: { name: top }, replace: true });
  }, [top, navigate]);
  const empty = here && !here.length;
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Loops" />
      {!empty && (
        <div className="flex min-h-0 flex-1 flex-col pt-3 md:hidden">
          <LoopsList />
        </div>
      )}
      {/* Wider, until the list is read and its first loop opens (a phone has the list's own). */}
      {!here && <PageSkeleton label="Loading the loops" className="max-md:hidden" />}
      {empty && (
        <EmptyState icon="repeat" title="No loops yet" detail="A loop is an instruction an agent follows when a message names it as @name.">
          <button type="button" onClick={() => setNaming(true)} className={primary}>
            New loop…
          </button>
        </EmptyState>
      )}
      {naming && <NewLoop loops={all ?? []} onClose={() => setNaming(false)} made={(name) => navigate({ to: "/loops/$name", params: { name } })} />}
    </div>
  );
}
