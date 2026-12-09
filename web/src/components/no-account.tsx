import { Link } from "@tanstack/react-router";
import { useEffect } from "react";
import { useZero, zero } from "../lib/zero";
import { PointerCard } from "./pointer-card";
import { primary } from "./ui/look";

// New task's pointer while no agent has an account yet (the Mac's Set up Zero step): where to add one. A card in the
// selector's look, placed beside the composer by New task without moving it.
export function NoAccount() {
  const status = useZero((s) => s.status);
  const accounts = useZero((s) => s.accounts);
  useEffect(() => {
    if (status === "ready") {
      zero.signIns().catch(() => undefined);
    }
  }, [status]);
  if (!accounts || accounts.signins.some((s) => !s.pending)) {
    return null;
  }
  return (
    <PointerCard
      detail="Claude, ChatGPT or an API key, for your agents to run as."
      title="An account for an agent"
    >
      <Link
        className={`${primary} flex shrink-0 items-center`}
        hash="accounts"
        to="/settings/agents"
      >
        Add account
      </Link>
    </PointerCard>
  );
}
