import { Link } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useState } from "react";
import type { Kept } from "../lib/account";
import { shown } from "../lib/rail";
import { useNarrow } from "../lib/stack";
import { useZero, zero } from "../lib/zero";
import { useNow } from "./rail";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { workspaceColors } from "./workspace-mark";

const UsageCard = lazy(() => import("./usage-card"));

// The phone drawer's foot (Paper's account row; a wider screen has the rail's foot instead): the Mac's account, its
// name and how many machines this page reaches, and Settings. Its menu, upwards: every agent account's use, then
// Account, Settings and Keyboard shortcuts.
export function AccountRow({ machines }: { machines: number }) {
  const narrow = useNarrow();
  if (!narrow) {
    return null;
  }
  return <Row machines={machines} />;
}

function Row({ machines }: { machines: number }) {
  const ready = useZero((s) => s.status === "ready");
  const accounts = useZero((s) => s.accounts);
  const now = useNow();
  const [kept, setKept] = useState<Kept | null>(null);
  useEffect(() => {
    if (ready) {
      // As lib/account.ts keptHere, which would bring the account's code into the first load.
      zero.call("accountKept", {}).then(
        (k) => setKept(k as Kept),
        () => undefined
      );
    }
  }, [ready]);
  const name = kept?.email || "Account";
  const usage = accounts ? shown(accounts, now) : [];
  return (
    <div className="border-stroke flex h-[calc(56px+env(safe-area-inset-bottom))] shrink-0 items-center gap-1 border-t pr-3 pb-[env(safe-area-inset-bottom)] pl-1.5 md:hidden">
      <DropdownMenu>
        <DropdownMenuTrigger className="hover:bg-hover data-popup-open:bg-hover flex h-11 min-w-0 flex-1 items-center gap-2.5 rounded-lg px-2.5 text-left transition-colors duration-150">
          <span
            aria-hidden
            className="flex size-6 shrink-0 items-center justify-center rounded-full text-xs font-semibold text-white"
            style={{ backgroundColor: workspaceColors.indigo }}
          >
            {name.slice(0, 1).toUpperCase()}
          </span>
          <span className="flex min-w-0 flex-col">
            <span className="truncate text-sm leading-[18px]">{name}</span>
            <span className="text-faint truncate text-xs leading-4">
              {machines === 1 ? "1 machine" : `${machines} machines`}
            </span>
          </span>
        </DropdownMenuTrigger>
        <DropdownMenuContent className="w-[244px]" side="top">
          {usage.length ? (
            <>
              <Suspense fallback={null}>
                <UsageCard flat now={now} rows={usage} />
              </Suspense>
              <DropdownMenuSeparator />
            </>
          ) : null}
          <DropdownMenuItem render={<Link to="/settings/account" />}>
            <Icon name="key" />
            Account
          </DropdownMenuItem>
          <DropdownMenuItem render={<Link to="/settings" />}>
            <Icon name="gear" />
            Settings
          </DropdownMenuItem>
          <DropdownMenuItem render={<Link to="/settings/shortcuts" />}>
            <Icon name="keyboard" />
            Keyboard shortcuts
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <Link
        aria-label="Settings"
        className="text-muted hover:bg-hover hover:text-ink relative flex size-9 shrink-0 items-center justify-center rounded-full transition-colors duration-150 after:absolute after:-inset-1"
        to="/settings"
      >
        <Icon className="size-5" name="gear" />
      </Link>
    </div>
  );
}
