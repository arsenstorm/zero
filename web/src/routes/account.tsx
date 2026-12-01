import { createFileRoute } from "@tanstack/react-router";
import { ZeroAccount } from "../components/ZeroAccount";

// The account on its own: the mail's links (confirm, reset) open here, in any browser, paired with a Mac or not.
export const Route = createFileRoute("/account")({
  component: () => (
    <main className="h-dvh bg-page">
      <ZeroAccount standalone />
    </main>
  ),
});
