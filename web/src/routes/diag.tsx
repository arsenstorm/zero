import { createFileRoute } from "@tanstack/react-router";
import { cn } from "cn";
import { useEffect, useRef, useState } from "react";
import { primary } from "../components/ui/look";
import { BUILD } from "../lib/account";
import {
  afterReload,
  host,
  inIndexedDB,
  inWorkers,
  type Line,
  link,
  passkeys,
  prfRoundTrip,
  storage,
} from "../lib/diag";

// What this browser keeps of a key, for a screenshot (lib/diag.ts): needs no pairing, account or Mac, as /account.
export const Route = createFileRoute("/diag")({ component: Diag });

// The last run's lines, in a plain record: a reload compares against them.
const LAST = "zero.diag.last";
type Run = { at: string; lines: Line[] };

function Diag() {
  const [lines, setLines] = useState<Line[]>([]);
  const [running, setRunning] = useState(true);
  const [last] = useState<Run | null>(() => {
    try {
      return JSON.parse(localStorage.getItem(LAST) ?? "null");
    } catch {
      return null;
    }
  });
  const [prf, setPrf] = useState<Line[] | "asking" | null>(null);
  const started = useRef(false);
  useEffect(() => {
    if (started.current) {
      return;
    }
    started.current = true;
    void (async () => {
      const all: Line[] = [
        { name: "Browser", ok: null, said: host(navigator.userAgent) },
        { name: "User agent", ok: null, said: navigator.userAgent },
        {
          name: "window.webkit.messageHandlers",
          ok: null,
          said:
            typeof (window as { webkit?: { messageHandlers?: unknown } }).webkit
              ?.messageHandlers === "object"
              ? "present (an app's web view)"
              : "absent",
        },
        {
          name: "Secure context",
          ok: isSecureContext,
          said: String(isSecureContext),
        },
      ];
      setLines([...all]);
      // The reload's reads first: this run's keys replace the last run's.
      for (const run of [
        afterReload,
        inWorkers,
        inIndexedDB,
        storage,
        passkeys,
        () => link(),
      ]) {
        all.push(
          ...(await run().catch((e) => [
            { name: run.name, ok: false, said: String(e) },
          ]))
        );
        setLines([...all]);
      }
      localStorage.setItem(
        LAST,
        JSON.stringify({
          at: new Date().toISOString(),
          lines: all,
        } satisfies Run)
      );
      setRunning(false);
    })();
  }, []);
  return (
    <main className="min-h-dvh bg-page px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-10">
      <div className="mx-auto flex max-w-2xl flex-col gap-4">
        <div className="flex flex-col gap-1">
          <h1 className="text-[22px] font-semibold">Zero diagnostics</h1>
          <p className="text-sm text-pretty text-muted">
            What this browser keeps of a key. Throwaway keys only: nothing here
            is secret, so a screenshot is safe.
            {BUILD ? ` Build ${BUILD}.` : ""}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={running}
            onClick={() => location.reload()}
            className={cn(primary, "h-11 md:h-9")}
          >
            {running ? "Checking…" : "Reload and check again"}
          </button>
          <span className="text-[13px] text-muted">
            {last
              ? `Last run ${new Date(last.at).toLocaleTimeString()}: ${count(last.lines)}`
              : "No last run"}
          </span>
        </div>
        <Lines lines={lines} />
        <section
          aria-label="PRF"
          className="flex flex-col gap-2 border-t border-line pt-4"
        >
          <h2 className="text-[15px] font-semibold">Passkey PRF</h2>
          <p className="text-sm text-pretty text-muted">
            This makes a passkey for this site named "Zero diagnostics, delete
            me", then asks for Face ID twice. It signs in to nothing. Delete it
            afterwards in Settings › Passwords.
          </p>
          <div>
            <button
              type="button"
              disabled={prf === "asking"}
              onClick={() => {
                setPrf("asking");
                prfRoundTrip().then(setPrf);
              }}
              className={cn(primary, "h-11 md:h-9")}
            >
              {prf === "asking" ? "Testing…" : "Test PRF"}
            </button>
          </div>
          {Array.isArray(prf) && <Lines lines={prf} />}
        </section>
        {last && (
          <details className="text-sm">
            <summary className="cursor-default text-muted">
              Last run's lines ({new Date(last.at).toLocaleTimeString()})
            </summary>
            <Lines lines={last.lines} />
          </details>
        )}
      </div>
    </main>
  );
}

const count = (lines: Line[]) =>
  `${lines.filter((l) => l.ok === true).length} pass, ${lines.filter((l) => l.ok === false).length} fail`;

function Lines({ lines }: { lines: Line[] }) {
  return (
    <ul className="flex flex-col divide-y divide-line rounded-lg ring-1 ring-line">
      {lines.map((line, i) => (
        <li key={i} className="flex gap-3 px-3 py-1.5 text-[13px]">
          <span
            className={cn(
              "w-9 shrink-0 font-medium",
              line.ok === true
                ? "text-green"
                : line.ok === false
                  ? "text-red"
                  : "text-muted"
            )}
          >
            {line.ok === true ? "pass" : line.ok === false ? "FAIL" : "info"}
          </span>
          <span className="flex min-w-0 flex-col">
            <span className="font-medium">{line.name}</span>
            <span className="font-mono text-[12px] break-all text-muted">
              {line.said}
            </span>
          </span>
        </li>
      ))}
    </ul>
  );
}
