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
      zero.signIns().catch(() => {});
    }
  }, [status]);
  if (!accounts || accounts.signins.some((s) => !s.pending)) {
    return null;
  }
  return (
    <div className="flex items-center gap-3 rounded-[14px] border border-menu-stroke bg-menu py-2.5 pr-2.5 pl-4 text-menu-text shadow-float">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-[15px] font-medium text-menu-hot md:text-[13px]">
          An account for an agent
        </span>
        <span className="text-[13px] text-muted text-pretty md:text-xs">
          Claude, ChatGPT or an API key, for your agents to run as.
        </span>
      </div>
      <Link
        to="/agents"
        hash="accounts"
        className={`${primary} flex shrink-0 items-center`}
      >
        Add account
      </Link>
    </div>
  );
}
