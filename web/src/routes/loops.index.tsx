import { createFileRoute } from "@tanstack/react-router";
import { LoopsPage } from "../components/loops";
import { PhoneBar } from "../components/phone-bar";

export const Route = createFileRoute("/loops/")({ component: LoopsIndex });

// Loops: every workspace's loops in a grid.
function LoopsIndex() {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Loops" />
      <LoopsPage />
    </div>
  );
}
