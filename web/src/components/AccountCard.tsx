import { Link } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { accountServed, session } from "../lib/account";
import { useZero } from "../lib/zero";
import { ghost, primary } from "./ui/look";

// Apart from ZeroAccount so New task, on the first screen, doesn't bring the account pages and Settings with it.
export const accountPage = {
  to: "/settings/account",
  title: "Zero account",
  icon: "key",
} as const;

/** Whether this page has an account server: undefined until known. */
export function useAccountServed() {
  const [served, setServed] = useState<boolean>();
  useEffect(() => void accountServed().then(setServed), []);
  return served;
}

// New task's pointer while this page has an account server and no one is signed in.
const later = "zero.accountCard";

export function AccountCard() {
  const served = useAccountServed();
  // After NoAccount: an agent signed in comes first, so the two cards never stack.
  const agent = useZero((s) => s.accounts?.signins.some((x) => !x.pending));
  const [signedOut, setOut] = useState(false);
  const [hidden, setHidden] = useState(
    () => localStorage.getItem(later) === "hidden"
  );
  useEffect(() => {
    if (served && !hidden) {
      session().then(
        (who) => setOut(!who),
        () => {}
      );
    }
  }, [served, hidden]);
  if (!signedOut || !agent || hidden) {
    return null;
  }
  return (
    <div className="flex items-center gap-3 rounded-[14px] border border-menu-stroke bg-menu py-2.5 pr-2.5 pl-4 text-menu-text shadow-float">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-[15px] font-medium text-menu-hot md:text-[13px]">
          A Zero account
        </span>
        <span className="text-[13px] text-muted text-pretty md:text-xs">
          Your machines in one account, signed in from any browser.
        </span>
      </div>
      <button
        type="button"
        onClick={() => (localStorage.setItem(later, "hidden"), setHidden(true))}
        className={`${ghost} shrink-0`}
      >
        Not now
      </button>
      <Link
        to={accountPage.to}
        className={`${primary} flex shrink-0 items-center`}
      >
        Sign up
      </Link>
    </div>
  );
}
