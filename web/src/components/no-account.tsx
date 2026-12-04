import { Link } from "@tanstack/react-router";
import { useEffect } from "react";
import { useZero, zero } from "../lib/zero";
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
    <div className="border-menu-stroke bg-menu text-menu-text shadow-float flex items-center gap-3 rounded-[14px] border py-2.5 pr-2.5 pl-4">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-menu-hot text-[15px] font-medium md:text-[13px]">
          An account for an agent
        </span>
        <span className="text-muted text-[13px] text-pretty md:text-xs">
          Claude, ChatGPT or an API key, for your agents to run as.
        </span>
      </div>
      <Link
        className={`${primary} flex shrink-0 items-center`}
        hash="accounts"
        to="/agents"
      >
        Add account
      </Link>
    </div>
  );
}
