import { useCallback, useEffect, useState } from "react";
import { errorText, zero } from "../lib/zero";
import { Row, Section } from "./settings";
import { ghost, primary, propertyLink } from "./ui/look";

// zerod's `tailscale` answer: whether it can serve this page on the tailnet, and where it does.
interface Tailscale {
  https?: boolean;
  installed: boolean;
  name?: string;
  running?: boolean;
  serving?: boolean;
  taken?: boolean;
  url?: string;
}

// Why Use Tailscale can't be pressed now, in the words its tip shows; null when it can.
function blocked(ts: Tailscale) {
  if (!ts.installed) {
    return "Tailscale isn't installed on Zero's machine";
  }
  if (!ts.running) {
    return "Tailscale isn't running or signed in on Zero's machine";
  }
  if (!ts.https) {
    return "Turn on MagicDNS and HTTPS certificates for your tailnet";
  }
  return ts.taken
    ? "Something else is served on port 443 of this machine's Tailscale name"
    : null;
}

// Settings › Devices › Tailscale: this page served at the machine's ts.net name on a click, and a one-time code for a
// browser there. Not shown when zerod has no Tailscale ops (an older one).
export function TailscaleSettings() {
  const [ts, setTs] = useState<Tailscale | null>(null);
  const [gone, setGone] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [code, setCode] = useState<{ code: string; url: string } | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    zero.call("tailscale").then(
      (answer) => setTs(answer as Tailscale),
      () => setGone(true)
    );
  }, []);
  const run = useCallback((work: Promise<unknown>) => {
    setBusy(true);
    setError(null);
    setCode(null);
    work
      .then(
        (answer) => setTs(answer as Tailscale),
        (e) => setError(errorText(e))
      )
      .finally(() => setBusy(false));
  }, []);
  const serve = useCallback(() => run(zero.call("tailscaleServe")), [run]);
  const stop = useCallback(() => run(zero.call("tailscaleStop")), [run]);
  const newCode = useCallback(() => {
    setError(null);
    zero.call("tailscaleCode").then(
      (answer) => setCode(answer as { code: string; url: string }),
      (e) => setError(errorText(e))
    );
  }, []);
  if (gone) {
    return null;
  }
  const why = ts ? blocked(ts) : null;
  return (
    <Section title="Remote access">
      <Row
        detail={
          ts?.serving && ts.url ? (
            <a className={propertyLink} href={ts.url} rel="noreferrer">
              {ts.url}
            </a>
          ) : (
            "At this machine's ts.net name. Each browser there still pairs with a code."
          )
        }
        title="This page on your tailnet"
      >
        {ts?.serving ? (
          <button
            className={ghost}
            disabled={busy}
            onClick={stop}
            type="button"
          >
            Stop
          </button>
        ) : (
          <button
            className={primary}
            disabled={!ts || !!why || busy}
            onClick={serve}
            title={why ?? undefined}
            type="button"
          >
            Use Tailscale
          </button>
        )}
      </Row>
      <li className="text-muted py-2 text-[13px] text-pretty md:text-xs">
        Zero for Chrome on your other machines connects to this Mac over
        Tailscale while this is on, and through the relay when it isn't.
      </li>
      {ts?.serving ? (
        <Row
          detail={
            code ? (
              <>
                On the other device, open {code.url} and type{" "}
                <span className="text-ink font-mono font-medium tabular-nums">
                  {code.code}
                </span>
                . It works once, for 10 minutes.
              </>
            ) : (
              "A code pairs one browser on your tailnet."
            )
          }
          title="Pair a browser"
        >
          <button className={ghost} onClick={newCode} type="button">
            New code
          </button>
        </Row>
      ) : null}
      {error ? (
        <li className="text-red py-2 text-[13px] md:text-xs" role="alert">
          {error}
        </li>
      ) : null}
    </Section>
  );
}
