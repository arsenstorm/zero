import { Link } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";
import { useZero } from "../lib/zero";
import { PointerCard } from "./pointer-card";
import { ghost, primary } from "./ui/look";

// Apart from ZeroAccount so New task, on the first screen, doesn't bring the account pages and Settings with it; the
// account's code itself read only once asked, out of the first load.
const account = () => import("../lib/account");
export const accountPage = {
  to: "/settings/account",
  title: "Account",
  icon: "key",
} as const;

/** Whether this page has an account server: undefined until known. */
export function useAccountServed() {
  const [served, setServed] = useState<boolean | undefined>(undefined);
  useEffect(() => {
    account()
      .then((a) => a.accountServed())
      .then(setServed, () => setServed(false));
  }, []);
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
      account()
        .then((a) => a.session())
        .then(
          (who) => setOut(!who),
          () => undefined
        );
    }
  }, [served, hidden]);
  const notNow = useCallback(() => {
    localStorage.setItem(later, "hidden");
    setHidden(true);
  }, []);
  if (!(signedOut && agent) || hidden) {
    return null;
  }
  return (
    <PointerCard
      detail="Your machines in one account, signed in from any browser."
      title="A Zero account"
    >
      <button className={`${ghost} shrink-0`} onClick={notNow} type="button">
        Not now
      </button>
      <Link
        className={`${primary} flex shrink-0 items-center`}
        to={accountPage.to}
      >
        Sign up
      </Link>
    </PointerCard>
  );
}
