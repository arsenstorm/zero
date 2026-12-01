import { Link } from "@tanstack/react-router";
import { useEffect } from "react";
import { useZero, zero } from "../lib/zero";
import { primary } from "./Later";

// New task's pointer while no agent has an account yet (the Mac's Set up Zero step): where to add one.
export function NoAccount() {
  const status = useZero((s) => s.status);
  const accounts = useZero((s) => s.accounts);
  useEffect(() => {
    if (status === "ready") zero.signIns().catch(() => {});
  }, [status]);
  if (!accounts || accounts.signins.some((s) => !s.pending)) return null;
  return (
    <div className="flex items-center gap-3 rounded-2xl border border-stroke py-3 pr-3 pl-4">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-[15px] font-medium md:text-sm">An account for an agent</span>
        <span className="text-[13px] text-muted text-pretty md:text-xs">Claude, ChatGPT or an API key, for your agents to run as.</span>
      </div>
      <Link to="/settings/accounts" className={`${primary} flex shrink-0 items-center`}>
        Add account
      </Link>
    </div>
  );
}
