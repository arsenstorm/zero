import { createFileRoute } from "@tanstack/react-router";
import { ZeroAccount } from "../components/ZeroAccount";

export const Route = createFileRoute("/settings/account")({
  component: ZeroAccount,
});
