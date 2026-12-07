import { Link } from "@tanstack/react-router";
import { useCallback } from "react";
import { type OpenTerminal, useZero, zero } from "../lib/zero";

// A terminal open on this Mac shows on every page, on every device, until it ends: who has it, since when, and End
// (ending is always safe, from any device, with no passkey).
export function TerminalBand() {
  const open = useZero((s) => s.terminals);
  if (!open?.length) {
    return null;
  }
  return (
    <div
      className="bg-red fixed inset-x-0 top-0 z-50 flex flex-col pt-[env(safe-area-inset-top)] text-[13px] text-white"
      role="status"
    >
      {open.map((t) => (
        <Row key={t.key} terminal={t} />
      ))}
    </div>
  );
}

const TIME = new Intl.DateTimeFormat(undefined, { timeStyle: "short" });

function Row({ terminal }: { terminal: OpenTerminal }) {
  const end = useCallback(() => {
    zero.call("terminalEnd", { key: terminal.key }).catch(() => undefined);
  }, [terminal.key]);
  return (
    <div className="flex h-8 items-center justify-center gap-3 px-3">
      <Link className="truncate font-medium" to="/terminal">
        Terminal open on this Mac from {terminal.name}, since{" "}
        {TIME.format(terminal.since * 1000)}
      </Link>
      <button
        className="h-6 shrink-0 rounded-md bg-white/20 px-2 font-medium"
        onClick={end}
        type="button"
      >
        End
      </button>
    </div>
  );
}
