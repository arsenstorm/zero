import { createFileRoute } from "@tanstack/react-router";
import { cn } from "cn";
import { useCallback, useEffect, useRef, useState } from "react";
import { primary } from "../components/ui/look";
import { BUILD } from "../lib/account";
import { closes } from "../lib/closes";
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
import { inTurn } from "../lib/in-turn";
import { withKeys } from "../lib/with-keys";

// What this browser keeps of a key, for a screenshot (lib/diag.ts): needs no pairing, account or Mac, as /account.
export const Route = createFileRoute("/diag")({ component: Diag });

// The last run's lines, in a plain record: a reload compares against them.
const LAST = "zero.diag.last";
interface Run {
  at: string;
  lines: Line[];
}

function reload() {
  location.reload();
}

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
  const [shut] = useState<Line[]>(() =>
    closes().map((c) => ({
      name: new Date(c.at).toLocaleString(),
      ok: null,
      said: c.why,
    }))
  );
  const started = useRef<boolean>(false);
  useEffect(() => {
    if (started.current) {
      return;
    }
    started.current = true;
    (async () => {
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
      // One at a time, so each is timed alone and its lines show as it ends.
      await inTurn(
        [afterReload, inWorkers, inIndexedDB, storage, passkeys, () => link()],
        async (run) => {
          all.push(
            ...(await run().catch((e) => [
              { name: run.name, ok: false, said: String(e) },
            ]))
          );
          setLines([...all]);
        }
      );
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
  const testPrf = useCallback(() => {
    setPrf("asking");
    prfRoundTrip().then(setPrf);
  }, []);
  return (
    <main className="bg-page min-h-dvh px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-10">
      <div className="mx-auto flex max-w-2xl flex-col gap-4">
        <div className="flex flex-col gap-1">
          <h1 className="text-[28px] leading-tight font-semibold">
            Zero diagnostics
          </h1>
          <p className="text-muted text-sm text-pretty">
            What this browser keeps of a key. Throwaway keys only: nothing here
            is secret, so a screenshot is safe.
            {BUILD ? ` Build ${BUILD}.` : ""}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            className={cn(primary, "h-11 md:h-9")}
            disabled={running}
            onClick={reload}
            type="button"
          >
            {running ? "Checking…" : "Reload and check again"}
          </button>
          <span className="text-muted text-[13px]">
            {last
              ? `Last run ${new Date(last.at).toLocaleTimeString()}: ${count(last.lines)}`
              : "No last run"}
          </span>
        </div>
        <Lines lines={lines} />
        <section
          aria-label="PRF"
          className="border-line flex flex-col gap-2 border-t pt-4"
        >
          <h2 className="text-[15px] font-semibold">Passkey PRF</h2>
          <p className="text-muted text-sm text-pretty">
            This makes a passkey for this site named "Zero diagnostics, delete
            me", then asks for Face ID twice. It signs in to nothing. Delete it
            afterwards in Settings › Passwords.
          </p>
          <div>
            <button
              className={cn(primary, "h-11 md:h-9")}
              disabled={prf === "asking"}
              onClick={testPrf}
              type="button"
            >
              {prf === "asking" ? "Testing…" : "Test PRF"}
            </button>
          </div>
          {Array.isArray(prf) && <Lines lines={prf} />}
        </section>
        <section
          aria-label="Link closes"
          className="border-line flex flex-col gap-2 border-t pt-4"
        >
          <h2 className="text-[15px] font-semibold">The link's last closes</h2>
          <p className="text-muted text-sm text-pretty">
            Newest first. Code 1000 with words: a side closed it and said why.
            1006: the network, the tab or the relay's edge.
          </p>
          {shut.length ? (
            <Lines lines={shut} />
          ) : (
            <p className="text-muted text-[13px]">None kept yet.</p>
          )}
        </section>
        {last ? (
          <details className="text-sm">
            <summary className="text-muted cursor-default">
              Last run's lines ({new Date(last.at).toLocaleTimeString()})
            </summary>
            <Lines lines={last.lines} />
          </details>
        ) : null}
      </div>
    </main>
  );
}

const count = (lines: Line[]) =>
  `${lines.filter((l) => l.ok === true).length} pass, ${lines.filter((l) => l.ok === false).length} fail`;

// A line's verdict: passed, failed, or only said.
function verdictOf(ok: boolean | null) {
  if (ok === true) {
    return { tone: "text-green", word: "pass" };
  }
  return ok === false
    ? { tone: "text-red", word: "FAIL" }
    : { tone: "text-muted", word: "info" };
}

function Lines({ lines }: { lines: Line[] }) {
  return (
    <ul className="divide-line ring-line flex flex-col divide-y rounded-lg ring-1">
      {withKeys(lines, (l) => l.name).map(({ key, item: line }) => (
        <li className="flex gap-3 px-3 py-1.5 text-[13px]" key={key}>
          <span
            className={cn("w-9 shrink-0 font-medium", verdictOf(line.ok).tone)}
          >
            {verdictOf(line.ok).word}
          </span>
          <span className="flex min-w-0 flex-col">
            <span className="font-medium">{line.name}</span>
            <span className="text-muted font-mono text-[12px] break-all">
              {line.said}
            </span>
          </span>
        </li>
      ))}
    </ul>
  );
}
