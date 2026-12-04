import { createFileRoute } from "@tanstack/react-router";
import { ZeroAccount } from "../components/zero-account";

export const Route = createFileRoute("/settings/account")({
  component: ZeroAccount,
});
