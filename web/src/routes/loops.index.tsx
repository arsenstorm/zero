import { createFileRoute } from "@tanstack/react-router";
import { LoopsPage } from "../components/Loops";
import { PhoneBar } from "../components/PhoneBar";

export const Route = createFileRoute("/loops/")({ component: LoopsIndex });

// Loops: the workspace's loops in a grid.
function LoopsIndex() {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Loops" />
      <LoopsPage />
    </div>
  );
}
