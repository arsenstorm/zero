import { type FormEvent, useEffect, useRef, useState } from "react";
import type { Machine } from "../lib/account";
import { joinByAsk, joinByKey, keyProblem } from "../lib/join";
import { primary } from "./Later";
import { button, field } from "./Settings";

// Join one of the account's machines from this browser (accounts-plan.md, section 3): the account lists it, but only
// the network's Secret Key or an approval on a machine already in lets this browser in. Two ways on one screen; in,
// the page opens the machine's tasks.
export function Join({ machine, statement, back }: { machine: Machine; statement: React.ReactNode; back: () => void }) {
  const [busy, setBusy] = useState<"key" | "ask" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [code, setCode] = useState<string | null>(null);
  const asking = useRef<AbortController | null>(null);
  useEffect(() => () => asking.current?.abort(), []);
  const into = () => location.assign("/");

  function key(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const typed = String(new FormData(e.currentTarget).get("key") ?? "");
    const wrong = keyProblem(typed);
    if (wrong) return setError(wrong);
    setBusy("key");
    setError(null);
    joinByKey(machine, typed).then(into, (e: Error) => (setError(e.message), setBusy(null)));
  }

  function ask() {
    const stop = new AbortController();
    asking.current = stop;
    setBusy("ask");
    setError(null);
    joinByAsk(machine, setCode, stop.signal).then(into, (e: Error) => {
      if (!stop.signal.aborted) setError(e.message);
      setCode(null);
      setBusy(null);
    });
  }

  const name = `${machine.mac.slice(0, 8)} · ${host(machine.relay)}`;
  return (
    <div className="flex flex-col gap-8">
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[17px] font-semibold">Join a Mac</h2>
        <p className="text-sm text-pretty text-muted">
          <span className="font-mono text-ink">{name}</span> is in your account. Your account alone doesn't let this browser in: use your
          Secret Key, or ask on a machine already in.
        </p>
      </div>
      {error && (
        <p role="alert" className="text-sm text-pretty text-red">
          {error}
        </p>
      )}
      <form onSubmit={key} aria-label="With your Secret Key" className="flex max-w-sm flex-col gap-3">
        <h3 className="text-[15px] font-semibold">With your Secret Key</h3>
        <input
          name="key"
          required
          autoComplete="off"
          spellCheck={false}
          autoCapitalize="characters"
          data-1p-ignore
          placeholder="Z1-XXXXXX-XXXXX-XXXXX-XXXXX-XXXXX"
          aria-label="Secret Key"
          disabled={!!busy}
          onChange={() => setError(null)}
          className={`${field} font-mono`}
        />
        {statement}
        <div>
          <button type="submit" disabled={!!busy} className={primary}>
            {busy === "key" ? "Joining…" : "Join"}
          </button>
        </div>
      </form>
      <section aria-label="Ask on a machine" className="flex max-w-sm flex-col gap-3">
        <h3 className="text-[15px] font-semibold">Ask on a machine</h3>
        {code ? (
          <>
            <p className="text-sm text-pretty text-muted">On your Mac, or a browser already in, admit the request that shows this code. Refuse it if the code differs.</p>
            <p aria-label="The code" className="font-mono text-[32px] leading-none font-semibold tracking-[0.08em] tabular-nums">
              {`${code.slice(0, 3)} ${code.slice(3)}`}
            </p>
            <p role="status" className="text-sm text-muted">
              Waiting for an answer…
            </p>
            <div>
              <button type="button" onClick={() => asking.current?.abort()} className={button}>
                Cancel
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="text-sm text-pretty text-muted">Zero on that Mac, or a browser already in, gets your request in its inbox.</p>
            <div>
              <button type="button" disabled={!!busy} onClick={ask} className={button}>
                {busy === "ask" ? "Asking…" : "Ask…"}
              </button>
            </div>
          </>
        )}
      </section>
      <div>
        <button type="button" disabled={busy === "key"} onClick={back} className={button}>
          Back
        </button>
      </div>
    </div>
  );
}

const host = (relay: string) => {
  try {
    return new URL(relay).host;
  } catch {
    return relay;
  }
};
