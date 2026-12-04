import { type FormEvent, useEffect, useRef, useState } from "react";
import type { Machine } from "../lib/account";
import { joinByAsk, joinByKey, keyProblem } from "../lib/join";
import { CANT_KEEP, keepsKeys } from "../lib/remote-link";

import { Icon } from "./ui/icon";
import { button, field, primary } from "./ui/look";

// Join one of the account's machines from this browser (accounts-plan.md, section 3): the account lists it, but only
// the network's Secret Key or an approval on a machine already in lets this browser in. Two ways on one screen; in,
// the page opens the machine's tasks.
export function Join({
  machine,
  statement,
  back,
}: {
  machine: Machine;
  statement: React.ReactNode;
  back: () => void;
}) {
  const [busy, setBusy] = useState<"key" | "ask" | null>(null);
  // Each way's refusal under its own form.
  const [error, setError] = useState<{
    way: "key" | "ask";
    said: string;
  } | null>(null);
  const [code, setCode] = useState<string | null>(null);
  // A browser that can't keep the key joins in vain: said first, both ways disabled in place.
  const cant = useKeeps() === false;
  const why = cant ? CANT_KEEP : undefined;
  const asking = useRef<AbortController | null>(null);
  useEffect(() => () => asking.current?.abort(), []);
  const into = () => location.assign("/");

  function key(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const typed = String(new FormData(e.currentTarget).get("key") ?? "");
    const wrong = keyProblem(typed);
    if (wrong) {
      return setError({ way: "key", said: wrong });
    }
    setBusy("key");
    setError(null);
    joinByKey(machine, typed).then(
      into,
      (e: Error) => (
        setError({ way: "key", said: e.message }),
        setBusy(null),
        setRefused((n) => n + 1)
      )
    );
  }
  // A key refused: the field was off while it was tried, which dropped focus to the page. Back in it, the key selected,
  // once the field is on again.
  const keyField = useRef<HTMLInputElement>(null);
  const [refused, setRefused] = useState(0);
  useEffect(() => {
    if (refused) {
      keyField.current?.focus(), keyField.current?.select();
    }
  }, [refused]);

  function ask() {
    const stop = new AbortController();
    asking.current = stop;
    setBusy("ask");
    setError(null);
    joinByAsk(machine, setCode, stop.signal).then(into, (e: Error) => {
      if (!stop.signal.aborted) {
        setError({ way: "ask", said: e.message });
      }
      setCode(null);
      setBusy(null);
    });
  }

  // The second way's action, as a button rather than a bare word beside the first way's solid Join. Made here, not at
  // the module's top: Settings imports ZeroAccount, which imports this file, so `button` isn't set yet while it loads.
  const outlined = `${button} border border-stroke disabled:opacity-40`;
  const said = (way: "key" | "ask") =>
    error?.way === way && (
      <p role="alert" className="text-sm text-pretty text-red">
        {error.said}
      </p>
    );
  return (
    <div className="flex flex-col gap-8">
      <div className="flex flex-col gap-1.5">
        <button
          type="button"
          disabled={busy === "key"}
          onClick={back}
          className={`${quietLink} mb-1 flex self-start`}
        >
          <Icon name="chevron-right" className="size-3.5 rotate-180" />
          Zero account
        </button>
        <h2 className="text-[17px] font-semibold">Join a machine</h2>
        <p className="text-sm text-pretty text-muted">
          This machine is in your account, but your account alone doesn't let
          this browser in. Use your Secret Key, or ask on a machine already in.
        </p>
        <p className="font-mono text-[13px] text-muted">{`${machine.mac.slice(0, 8)} · ${host(machine.relay)}`}</p>
      </div>
      {cant && (
        <p role="alert" className="-mt-4 text-sm text-pretty text-red">
          {CANT_KEEP}
        </p>
      )}
      <form
        onSubmit={key}
        aria-label="With your Secret Key"
        className="flex max-w-sm flex-col gap-3"
      >
        <h3 className="text-[15px] font-semibold">With your Secret Key</h3>
        <p className="text-sm text-pretty text-muted">
          It starts with Z1- and was shown once, when your first machine was
          added to your account. It is not your backup code (ZB-).
        </p>
        <input
          ref={keyField}
          name="key"
          required
          autoComplete="off"
          spellCheck={false}
          autoCapitalize="characters"
          placeholder="Z1-XXXXXX-XXXXX-XXXXX-XXXXX-XXXXX"
          aria-label="Secret Key"
          disabled={!!busy || cant}
          title={why}
          onChange={() => error?.way === "key" && setError(null)}
          className={`${field} font-mono`}
        />
        {said("key")}
        <div>
          <button
            type="submit"
            disabled={!!busy || cant}
            title={why}
            className={primary}
          >
            {busy === "key" ? "Joining…" : "Join"}
          </button>
        </div>
        {statement}
      </form>
      <section
        aria-label="Ask on a machine"
        className="flex max-w-sm flex-col gap-3"
      >
        <h3 className="text-[15px] font-semibold">Ask on a machine</h3>
        {code ? (
          <>
            <p className="text-sm text-pretty text-muted">
              On your machine, or in a browser already in, open the request in
              Zero's inbox and type this code to admit it.
            </p>
            <p
              aria-label="The code"
              className="font-mono text-[28px] leading-none font-medium tracking-wide tabular-nums"
            >
              {`${code.slice(0, 3)} ${code.slice(3)}`}
            </p>
            <p role="status" className="text-sm text-muted">
              Waiting for an answer…
            </p>
            <div>
              <button
                type="button"
                onClick={() => asking.current?.abort()}
                className={outlined}
              >
                Cancel
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="text-sm text-pretty text-muted">
              Zero on that machine, or a browser already in, gets your request
              in its inbox.
            </p>
            {said("ask")}
            <div>
              <button
                type="button"
                disabled={!!busy || cant}
                title={why}
                onClick={ask}
                className={outlined}
              >
                {busy === "ask" ? "Asking…" : "Ask"}
              </button>
            </div>
          </>
        )}
      </section>
      {/* No key and no machine at hand: the way on, named. */}
      <section aria-label="Neither" className="flex max-w-sm flex-col gap-3">
        <h3 className="text-[15px] font-semibold">
          No Secret Key, and no machine to ask on?
        </h3>
        <p className="text-sm text-pretty text-muted">
          Pair this browser by a link from the machine itself. Once in, your
          account page can make a new Secret Key for that machine.
        </p>
        <div>
          {/* A plain link, as `into` leaves by the address too: this screen is drawn outside the router as well. */}
          <a href="/" className={`${outlined} flex w-fit items-center`}>
            Pair by a link
          </a>
        </div>
      </section>
    </div>
  );
}

/** Whether this browser keeps Zero's key (remote-link.ts canKeep): null until its test answers. */
export function useKeeps() {
  const [keeps, setKeeps] = useState<boolean | null>(null);
  useEffect(() => void keepsKeys().then(setKeeps), []);
  return keeps;
}

const quietLink =
  "h-11 items-center gap-1 text-[13px] text-muted transition-colors duration-150 hover:text-ink disabled:opacity-40 md:h-7";

export const host = (relay: string) => {
  try {
    return new URL(relay).host;
  } catch {
    return relay;
  }
};
