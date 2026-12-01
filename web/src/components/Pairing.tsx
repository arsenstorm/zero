import { type FormEvent, useState } from "react";
import { useZero, zero } from "../lib/zero";
import { Logo } from "./Logo";

// zero-beta takes a code at /pair only on this machine (its Host check): a page from anywhere else, such as the
// console at console.withzero.dev, pairs by the link zero-beta prints.
export function Pairing() {
  return /^(127\.0\.0\.1|localhost|\[::1\])$/.test(location.hostname) ? <WithCode /> : <WithLink />;
}

function WithLink() {
  const refused = useZero((s) => s.refused);
  return (
    <main className="flex min-h-dvh items-center justify-center bg-page px-6">
      <div className="flex w-full max-w-sm flex-col gap-3">
        <Logo className="size-9" />
        <h1 className="text-2xl font-semibold tracking-[-0.01em] text-balance">Pair this browser with Zero</h1>
        <p className="text-[15px] leading-relaxed text-muted text-pretty">Where zero-beta runs, start it on the relay:</p>
        <code className="select-all rounded-lg bg-raised px-3 py-2 font-mono text-[13px] leading-relaxed text-ink ring-1 ring-line">
          zero-beta serve --relay <span className="whitespace-nowrap">wss://beta-relay.withzero.dev</span>
        </code>
        <p className="text-[15px] leading-relaxed text-muted text-pretty">
          It prints two links. Open the one to console.withzero.dev in this browser. It works once, for 5 minutes.
        </p>
        {refused && (
          <p role="alert" className="text-sm text-red">
            {refused.replace(/\.?$/, ".")}
          </p>
        )}
      </div>
    </main>
  );
}

function WithCode() {
  // A pair link opened here and not taken: why, until a code is tried.
  const refused = useZero((s) => s.refused);
  const [code, setCode] = useState("");
  const [pairing, setPairing] = useState(false);
  const [tried, setError] = useState<string | null>(null);
  const error = tried ?? (refused ? refused.replace(/\.?$/, ".") : null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!code.trim() || pairing) return;
    setPairing(true);
    setError(null);
    try {
      await zero.pair(code);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setPairing(false);
    }
  }

  return (
    <main className="flex min-h-dvh items-center justify-center bg-page px-6">
      <form onSubmit={submit} className="flex w-full max-w-sm flex-col gap-6">
        <div className="flex flex-col gap-3">
          <Logo className="size-9" />
          <h1 className="text-2xl font-semibold tracking-[-0.01em] text-balance">Pair this browser with Zero</h1>
          <p className="text-[15px] leading-relaxed text-muted text-pretty">
            Type the code that <code className="font-mono text-[0.9em] text-ink">zero-beta serve</code> printed in your
            terminal. This browser keeps the pairing.
          </p>
        </div>
        <div className="flex flex-col gap-2">
          <label htmlFor="code" className="text-sm font-medium">
            Pairing code
          </label>
          <input
            id="code"
            name="code"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            autoComplete="one-time-code"
            inputMode="numeric"
            placeholder="000 000"
            spellCheck={false}
            data-1p-ignore
            aria-invalid={!!error}
            aria-describedby={error ? "code-error" : undefined}
            className="h-12 rounded-xl bg-raised px-4 font-mono text-lg tabular-nums tracking-[0.12em] outline-none ring-1 ring-line transition-shadow duration-150 placeholder:text-faint focus-visible:ring-2 focus-visible:ring-[var(--focus)] aria-[invalid=true]:ring-red"
          />
          {error && (
            <p id="code-error" role="alert" className="text-sm text-red">
              {error}
            </p>
          )}
        </div>
        <button
          type="submit"
          disabled={!code.trim() || pairing}
          className="h-11 rounded-xl bg-knob text-[15px] font-medium text-on-knob transition-[scale,opacity] duration-150 ease-out active:scale-[0.97] disabled:opacity-40"
        >
          {pairing ? "Pairing…" : "Pair"}
        </button>
      </form>
    </main>
  );
}
