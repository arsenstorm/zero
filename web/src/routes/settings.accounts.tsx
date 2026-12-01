import { createFileRoute } from "@tanstack/react-router";
import { AccountsPage } from "../components/SignIns";

export const Route = createFileRoute("/settings/accounts")({ component: AccountsPage });
