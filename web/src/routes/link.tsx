import { createFileRoute } from "@tanstack/react-router";
import { LinkPage } from "../components/link-page";

// Add a machine by the code `zero login` shows (lib/link.ts): any browser, paired with a machine or not.
export const Route = createFileRoute("/link")({
  component: () => (
    <main className="bg-page h-dvh">
      <LinkPage />
    </main>
  ),
});
