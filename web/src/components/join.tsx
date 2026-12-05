import {
  type FormEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  keepKey,
  type Machine,
  passkeyKeeps,
  signInWithPasskey,
  unlocked,
} from "../lib/account";
import { joinByAsk, joinByKey, joinKept, keyProblem } from "../lib/join";
import { must } from "../lib/must";
import { CANT_KEEP, keepsKeys } from "../lib/remote-link";
import { symbolsOf } from "../lib/secret-key";
import { zero } from "../lib/zero";
import { CantUsePasskey, PasskeyButton } from "./passkey-first";
import { PairByLink } from "./paste-link";

import { Icon } from "./ui/icon";
import { button, field, primary } from "./ui/look";

// In: the page opens the machine's tasks. The relay link is let go first, for every tab: the pairing in use may be
// another machine's now (a join, or Use), and a link left up would keep the page on the one before.
export function into() {
  zero.dropLink();
  location.assign("/");
}

// Join one of the account's machines from this browser (accounts-plan.md, section 3): the account lists it, but only
// the network's Secret Key or an approval on a machine already in lets this browser in. Two ways on one screen; in,
// the page opens the machine's tasks. `said`: why the Secret Key a passkey kept didn't join, under the key's field.
export function Join({
  machine,
  back,
  said: fallback,
}: {
  machine: Machine;
  back: () => void;
  said?: string;
}) {
  const [busy, setBusy] = useState<"passkey" | "key" | "ask" | null>(null);
  // Each way's refusal under its own form.
  const [error, setError] = useState<{
    way: "passkey" | "key" | "ask";
    said: string;
  } | null>(fallback ? { way: "key", said: fallback } : null);
  // The passkey first; the Secret Key, Ask and a pair link behind "Can't use a passkey?". Open at once when the
  // passkey already had its say: it is unlocked here and keeps no key for this machine, or its key failed.
  const [others, setOthers] = useState(() => unlocked() || !!fallback);
  // The passkey signed in here can keep the key, and keeps none for this machine yet: typed once, it does.
  const sealsNext = unlocked() && !passkeyKeeps(machine.signing);
  const showOthers = useCallback(() => setOthers(true), []);
  const [code, setCode] = useState<string | null>(null);
  // A browser that can't keep the key joins in vain: said first, both ways disabled in place.
  const cant = useKeeps() === false;
  const why = cant ? CANT_KEEP : undefined;
  const asking = useRef<AbortController | null>(null);
  useEffect(() => () => asking.current?.abort(), []);

  const key = useCallback(
    (e: FormEvent<HTMLFormElement>) => {
      e.preventDefault();
      const typed = String(new FormData(e.currentTarget).get("key") ?? "");
      const wrong = keyProblem(typed);
      if (wrong) {
        return setError({ way: "key", said: wrong });
      }
      setBusy("key");
      setError(null);
      // Taken by the machine, the key is kept with the signed-in passkey (if one gave a wrap key): a typo never is.
      joinByKey(machine, typed)
        .then(() =>
          keepKey(must(symbolsOf(typed), "The typed key"), machine.signing)
        )
        .then(into, (failure: Error) => {
          setError({ way: "key", said: failure.message });
          setBusy(null);
          return setRefused((n) => n + 1);
        });
    },
    [machine]
  );
  // A key refused: the field was off while it was tried, which dropped focus to the page. Back in it, the key selected,
  // once the field is on again.
  const keyField = useRef<HTMLInputElement | null>(null);
  const [refused, setRefused] = useState(0);
  useEffect(() => {
    if (refused) {
      keyField.current?.focus();
      keyField.current?.select();
    }
  }, [refused]);

  const ask = useCallback(() => {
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
  }, [machine]);
  // Signed in again with the passkey: its kept key for this machine joins it; none kept, the other ways open.
  const passkey = useCallback(() => {
    setBusy("passkey");
    setError(null);
    signInWithPasskey()
      .then(() => {
        if (!passkeyKeeps(machine.signing)) {
          throw new Error(
            "Your passkey keeps no Secret Key for this machine yet"
          );
        }
        return joinKept(machine);
      })
      .then(into, (e: Error) => {
        setError({ way: "key", said: e.message });
        setOthers(true);
        setBusy(null);
      });
  }, [machine]);
  const keyRefused = error?.way === "key";
  const typed = useCallback(() => keyRefused && setError(null), [keyRefused]);
  const cancel = useCallback(() => asking.current?.abort(), []);

  // The second way's action, as a button rather than a bare word beside the first way's solid Join. Made here, not at
  // the module's top: Settings imports ZeroAccount, which imports this file, so `button` isn't set yet while it loads.
  const outlined = `${button} border border-stroke disabled:opacity-40`;
  const said = (way: "key" | "ask") =>
    error?.way === way && (
      <p className="text-red text-sm text-pretty" role="alert">
        {error.said}
      </p>
    );
  return (
    <div className="flex flex-col gap-8">
      <div className="flex flex-col gap-1.5">
        <button
          className={`${quietLink} mb-1 flex self-start`}
          disabled={busy === "key"}
          onClick={back}
          type="button"
        >
          <Icon className="size-3.5 rotate-180" name="chevron-right" />
          Zero account
        </button>
        <h2 className="text-[17px] font-semibold">Join a machine</h2>
        <p className="text-muted text-sm text-pretty">
          This machine is in your account, but your account alone doesn't let
          this browser in. Your passkey opens it if it keeps its Secret Key.
          Else use the key, or ask on a machine already in.
        </p>
        <p className="text-muted font-mono text-[13px]">{`${machine.mac.slice(0, 8)} · ${host(machine.relay)}`}</p>
      </div>
      {cant && (
        <p className="text-red -mt-4 text-sm text-pretty" role="alert">
          {CANT_KEEP}
        </p>
      )}
      {others ? (
        <>
          <form
            aria-label="With your Secret Key"
            className="flex max-w-sm flex-col gap-3"
            onSubmit={key}
          >
            <h3 className="text-[15px] font-semibold">With your Secret Key</h3>
            {/* Signed in with a passkey that keeps nothing for this machine yet (a key made before passkeys kept
                keys): why the key is asked for, and that it is the last time. */}
            {sealsNext ? (
              <p className="text-sm text-pretty">
                Type your Secret Key once here; after that your passkey joins by
                itself.
              </p>
            ) : null}
            <p className="text-muted text-sm text-pretty">
              It starts with Z1- and was shown once, when your first machine was
              added to your account. It is not your backup code (ZB-).
            </p>
            <input
              aria-label="Secret Key"
              autoCapitalize="characters"
              autoComplete="off"
              className={`${field} font-mono`}
              disabled={!!busy || cant}
              name="key"
              onChange={typed}
              placeholder="Z1-XXXXXX-XXXXX-XXXXX-XXXXX-XXXXX"
              ref={keyField}
              required
              spellCheck={false}
              title={why}
            />
            {said("key")}
            <div>
              <button
                className={primary}
                disabled={!!busy || cant}
                title={why}
                type="submit"
              >
                {busy === "key" ? "Joining…" : "Join"}
              </button>
            </div>
          </form>
          <section
            aria-label="Ask on a machine"
            className="flex max-w-sm flex-col gap-3"
          >
            <h3 className="text-[15px] font-semibold">Ask on a machine</h3>
            {code ? (
              <>
                <p className="text-muted text-sm text-pretty">
                  On your machine, or in a browser already in, open the request
                  in Zero's inbox and type this code to admit it.
                </p>
                <figure
                  aria-label="The code"
                  className="font-mono text-[28px] leading-none font-medium tracking-wide tabular-nums"
                >
                  {`${code.slice(0, 3)} ${code.slice(3)}`}
                </figure>
                <p className="text-muted text-sm" role="status">
                  Waiting for an answer…
                </p>
                <div>
                  <button className={outlined} onClick={cancel} type="button">
                    Cancel
                  </button>
                </div>
              </>
            ) : (
              <>
                <p className="text-muted text-sm text-pretty">
                  Zero on that machine, or a browser already in, gets your
                  request in its inbox.
                </p>
                {said("ask")}
                <div>
                  <button
                    className={outlined}
                    disabled={!!busy || cant}
                    onClick={ask}
                    title={why}
                    type="button"
                  >
                    {busy === "ask" ? "Asking…" : "Ask"}
                  </button>
                </div>
              </>
            )}
          </section>
          {/* No key and no machine at hand: the way on, named. */}
          <section
            aria-label="Neither"
            className="flex max-w-sm flex-col gap-3"
          >
            <h3 className="text-[15px] font-semibold">
              No Secret Key, and no machine to ask on?
            </h3>
            <PairByLink
              cant={cant}
              className="text-sm"
              then="Once in, your account page can make a new Secret Key for that machine."
            />
          </section>
        </>
      ) : (
        <div className="flex max-w-sm flex-col gap-2">
          <PasskeyButton
            busy={busy === "passkey" && "Joining…"}
            disabled={cant}
            onClick={passkey}
            title={why}
          >
            Use your passkey
          </PasskeyButton>
          <CantUsePasskey disabled={!!busy} onClick={showOthers} />
        </div>
      )}
    </div>
  );
}

/** Whether this browser keeps Zero's key (remote-link.ts canKeep): null until its test answers. */
export function useKeeps() {
  const [keeps, setKeeps] = useState<boolean | null>(null);
  useEffect(() => {
    keepsKeys().then(setKeeps);
  }, []);
  return keeps;
}

const quietLink =
  "h-11 items-center gap-1 text-[13px] text-muted transition-colors duration-150 hover:text-ink disabled:opacity-40 md:h-7";

const host = (relay: string) => {
  try {
    return new URL(relay).host;
  } catch {
    return relay;
  }
};
