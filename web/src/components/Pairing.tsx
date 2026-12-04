import { Link } from "@tanstack/react-router";
import { cn } from "cn";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { accountServed, machines, pairScreen, session } from "../lib/account";
import { CANT_KEEP } from "../lib/remote-link";
import { useZero, zero } from "../lib/zero";
import { useKeeps } from "./Join";
import { Logo } from "./Logo";
import { Icon } from "./ui/icon";
import { field, primary } from "./ui/look";

// zerod takes a code at /pair only on this machine (its Host check; its page's name is zero.localhost): a page
// from anywhere else, such as the console at console.withzero.dev, pairs by the link zerod prints.
export function Pairing() {
  return pairScreen(location.hostname, { served: false }) === "code" ? (
    <WithCode />
  ) : (
    <WithLink />
  );
}

// How to get a new code, as zerod says it (`GET /pair`): the command that restarts it, and the one that reads the
// code it then makes (null: the code is in its output). A code is made only as zerod starts.
type Again = { restart: string; code: string | null };

function WithLink() {
  const refused = useZero((s) => s.refused);
  // With an account server beside the page (the console): who is signed in, whose machines this browser can join.
  // `none`: signed in, and the account lists no machine: no Secret Key was made yet, so Join has nothing to ask for.
  const [account, setAccount] = useState<{
    served: boolean;
    email?: string;
    none?: boolean;
  } | null>(null);
  useEffect(() => {
    // An account server that hangs leaves no blank page: after 4 s the screen is drawn as with none answering (a
    // console still leads to Sign in), and the answer, when it comes, takes its place.
    const late = setTimeout(
      () => setAccount((now) => now ?? { served: false }),
      4000
    );
    accountServed().then(async (served) => {
      const email = served
        ? (await session().catch(() => null))?.user.email
        : undefined;
      const none = email
        ? await machines().then(
            (m) => m.length === 0,
            () => false
          )
        : false;
      setAccount({ served, email, none });
    });
    return () => clearTimeout(late);
  }, []);
  // A browser that can't keep the key pairs and joins in vain: said first, the ways in disabled in place.
  const cant = useKeeps() === false;
  const first = cant && (
    <p
      role="alert"
      className="text-[15px] leading-relaxed text-pretty text-red"
    >
      {CANT_KEEP}
    </p>
  );
  const alert = refused && (
    <p role="alert" className="text-sm text-pretty text-red">
      {refused.replace(/\.?$/, ".")}
    </p>
  );
  // zerod prints a link to console.withzero.dev alone; any other page takes the pair link pasted.
  const hosted = location.host === "console.withzero.dev";
  const pair = (
    <>
      <p className="text-[15px] leading-relaxed text-muted text-pretty">
        On the machine where Zero runs, start it on the relay:
      </p>
      <Command
        text="zerod serve --relay wss://relay.withzero.dev"
        label="Copy the command"
      />
      <p className="text-[15px] leading-relaxed text-muted text-pretty">
        {hosted
          ? "It prints two links. Open the one to console.withzero.dev in this browser. It works once, for 5 minutes."
          : "It prints a pair link that starts with zero://pair. Paste it here. It works once, for 5 minutes."}
      </p>
      {!hosted && <PasteLink cant={cant} />}
    </>
  );
  // Nothing until the account answers: signed in or not, a console leads with another screen, so neither shows and then
  // swaps.
  if (!account) {
    return <main className="min-h-dvh bg-page" />;
  }
  const screen = pairScreen(location.hostname, account);
  if (screen === "link") {
    return (
      <main className="flex min-h-dvh items-center justify-center bg-page px-6">
        <div className="flex w-full max-w-sm flex-col gap-3">
          <Logo className="size-9" />
          <h1 className="text-[28px] leading-tight font-semibold text-balance">
            Pair this browser with Zero
          </h1>
          {first}
          {pair}
          {alert}
        </div>
      </main>
    );
  }
  // A console: the account first, with why this browser is here again; zerod's command only after, for a machine
  // at hand.
  const disabled = cn(
    primary,
    "mt-1 flex h-11 items-center justify-center opacity-60 md:h-9"
  );
  return (
    <main className="flex min-h-dvh items-center justify-center bg-page px-6">
      <div className="flex w-full max-w-sm flex-col gap-3">
        <Logo className="size-9" />
        <h1 className="text-[28px] leading-tight font-semibold text-balance">
          {account.none ? "Pair your first machine" : "Join your machines"}
        </h1>
        {first}
        <p className="text-[15px] leading-relaxed text-muted text-pretty">
          {account.email && account.none ? (
            <>
              You're signed in as{" "}
              <span className="font-medium text-ink">{account.email}</span>. No
              machine is in your account yet, so there is no Secret Key yet.
              Pair this browser with your machine by a link. Then add the
              machine on your account page: your Secret Key is made and shown
              then.
            </>
          ) : account.email ? (
            <>
              You're signed in as{" "}
              <span className="font-medium text-ink">{account.email}</span>.
              Join one of your account's machines with your Secret Key, or ask
              on a machine already in.
            </>
          ) : (
            "Sign in to your Zero account, then join one of its machines with your Secret Key, or ask on a machine already in."
          )}
        </p>
        {alert}
        {account.none ? null : cant ? (
          <span aria-disabled="true" title={CANT_KEEP} className={disabled}>
            {account.email ? "Join a machine" : "Sign in"}
          </span>
        ) : (
          <Link
            to="/account"
            hash={account.email ? undefined : "in"}
            className={cn(
              primary,
              "mt-1 flex h-11 items-center justify-center md:h-9"
            )}
          >
            {account.email ? "Join a machine" : "Sign in"}
          </Link>
        )}
        <section
          aria-label="Pair by a link"
          className="mt-3 flex flex-col gap-3 border-t border-line pt-5"
        >
          <h2 className="text-[15px] font-semibold">
            {account.none ? "Pair by a link" : "Or pair by a link"}
          </h2>
          {pair}
        </section>
      </div>
    </main>
  );
}

// The pair link zerod prints, pasted: its query is taken from the page's fragment as the console's link gives it
// (remote.ts), so the page opens again with it there.
function PasteLink({ cant }: { cant: boolean }) {
  const [wrong, setWrong] = useState(false);
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const query = String(new FormData(event.currentTarget).get("link") ?? "")
      .trim()
      .match(/^zero:\/\/pair\?(.+)$/)?.[1];
    if (!query) {
      return setWrong(true);
    }
    location.hash = query;
    location.reload();
  }
  return (
    <form onSubmit={submit} className="flex flex-col gap-2">
      <div className="flex gap-2">
        <input
          name="link"
          required
          autoComplete="off"
          spellCheck={false}
          autoCapitalize="none"
          placeholder="zero://pair?relay=…"
          aria-label="Pair link"
          aria-invalid={wrong}
          disabled={cant}
          title={cant ? CANT_KEEP : undefined}
          onChange={() => setWrong(false)}
          className={`${field} min-w-0 flex-1 font-mono`}
        />
        <button
          type="submit"
          disabled={cant}
          title={cant ? CANT_KEEP : undefined}
          className={cn(primary, "h-11 md:h-9")}
        >
          Pair
        </button>
      </div>
      {wrong && (
        <p role="alert" className="text-sm text-red">
          That isn't a pair link: it starts with zero://pair?
        </p>
      )}
    </form>
  );
}

function WithCode() {
  // A pair link opened here and not taken: why, until a code is tried.
  const refused = useZero((s) => s.refused);
  const [code, setCode] = useState("");
  const [pairing, setPairing] = useState(false);
  const [tried, setError] = useState<string | null>(null);
  const error = tried ?? (refused ? refused.replace(/\.?$/, ".") : null);
  const [again, setAgain] = useState<Again | null>(null);
  // The page's one field, ready to type in; on touch, the keyboard waits for a tap.
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!matchMedia("(pointer: coarse)").matches) {
      field.current?.focus();
    }
  }, []);
  useEffect(() => {
    fetch("/pair")
      .then((r) => (r.ok ? (r.json() as Promise<Again>) : null))
      .then(setAgain, () => {});
  }, []);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!code.trim() || pairing) {
      return;
    }
    setPairing(true);
    setError(null);
    try {
      await zero.pair(code);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      // The wrong code selected: the next one typed takes its place.
      field.current?.select();
    } finally {
      setPairing(false);
    }
  }

  return (
    <main className="flex min-h-dvh items-center justify-center bg-page px-6">
      <form onSubmit={submit} className="flex w-full max-w-sm flex-col gap-6">
        <div className="flex flex-col gap-3">
          <Logo className="size-9" />
          <h1 className="text-[28px] leading-tight font-semibold text-balance">
            Pair this browser with Zero
          </h1>
          <p className="text-[15px] leading-relaxed text-muted text-pretty">
            Type the code that{" "}
            <code className="font-mono text-[0.9em] text-ink">zerod serve</code>{" "}
            printed in your terminal. This browser keeps the pairing.
          </p>
        </div>
        <div className="flex flex-col gap-2">
          <label htmlFor="code" className="text-sm font-medium">
            Pairing code
          </label>
          <input
            ref={field}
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
          {/* Its line kept: the button below doesn't move when an error shows. */}
          <p id="code-error" role="alert" className="min-h-5 text-sm text-red">
            {error}
          </p>
        </div>
        <button
          type="submit"
          disabled={!code.trim() || pairing}
          className="h-11 rounded-xl bg-knob text-[15px] font-medium text-on-knob transition-[scale,opacity] duration-150 ease-out active:scale-[0.96] disabled:opacity-40"
        >
          {pairing ? "Pairing…" : "Pair"}
        </button>
        {/* Below the button: they come a moment after the page. Their room is kept from the first paint (two lines
            and two commands), as the form is centred: nothing above them moves when they come. */}
        <div className="flex min-h-[150px] flex-col gap-2 text-sm text-muted">
          {again && (
            <>
              <p className="text-pretty">
                No code, or it expired? Restart Zero:
              </p>
              <Command text={again.restart} label="Copy the restart command" />
              {again.code ? (
                <>
                  <p>Then read the new code:</p>
                  <Command
                    text={again.code}
                    label="Copy the command for the code"
                  />
                </>
              ) : (
                <p>Then type the new code it prints.</p>
              )}
            </>
          )}
        </div>
      </form>
    </main>
  );
}

function Command({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex items-center gap-1 rounded-lg bg-raised py-1 pr-1 pl-3 ring-1 ring-line">
      {/* One line, as typed: it scrolls sideways rather than breaking mid-word on a phone. */}
      <code className="min-w-0 flex-1 overflow-x-auto py-1 font-mono text-[13px] leading-relaxed whitespace-pre text-ink select-all">
        {text}
      </code>
      <button
        type="button"
        aria-label={label}
        title={copied ? "Copied" : "Copy"}
        onClick={() =>
          navigator.clipboard
            ?.writeText(text)
            .then(
              () => (setCopied(true), setTimeout(() => setCopied(false), 1500))
            )
            .catch(() => {})
        }
        className="relative flex size-8 shrink-0 after:absolute after:-inset-1.5 md:after:hidden items-center justify-center rounded-md text-muted transition-colors duration-150 hover:bg-hover hover:text-ink"
      >
        <Icon name={copied ? "check" : "copy"} className="size-4" />
      </button>
    </div>
  );
}
