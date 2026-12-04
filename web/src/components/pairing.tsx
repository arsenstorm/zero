import { Link } from "@tanstack/react-router";
import { cn } from "cn";
import {
  type ChangeEvent,
  type FormEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { accountServed, machines, pairScreen, session } from "../lib/account";
import { CANT_KEEP } from "../lib/remote-link";
import { useZero, zero } from "../lib/zero";
import { useKeeps } from "./join";
import { Logo } from "./logo";
import { Icon } from "./ui/icon";
import { field, primary } from "./ui/look";

const TRAILING_PERIOD = /\.?$/u;
const ZERO_PAIR = /^zero:\/\/pair\?(?<query>.+)$/u;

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
interface Again {
  code: string | null;
  restart: string;
}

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
      let email: string | undefined;
      let none = false;
      try {
        email = served ? (await session())?.user.email : undefined;
        none = email ? (await machines()).length === 0 : false;
      } catch {
        // Not signed in, or the account server didn't answer: no account to show.
      }
      setAccount({ served, email, none });
    });
    return () => clearTimeout(late);
  }, []);
  // A browser that can't keep the key pairs and joins in vain: said first, the ways in disabled in place.
  const cant = useKeeps() === false;
  const first = cant && (
    <p
      className="text-red text-[15px] leading-relaxed text-pretty"
      role="alert"
    >
      {CANT_KEEP}
    </p>
  );
  const alert = refused && (
    <p className="text-red text-sm text-pretty" role="alert">
      {refused.replace(TRAILING_PERIOD, ".")}
    </p>
  );
  // zerod prints a link to console.withzero.dev alone; any other page takes the pair link pasted.
  const hosted = location.host === "console.withzero.dev";
  const pair = (
    <>
      <p className="text-muted text-[15px] leading-relaxed text-pretty">
        On the machine where Zero runs, start it on the relay:
      </p>
      <Command
        label="Copy the command"
        text="zerod serve --relay wss://relay.withzero.dev"
      />
      <p className="text-muted text-[15px] leading-relaxed text-pretty">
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
    return <main className="bg-page min-h-dvh" />;
  }
  const screen = pairScreen(location.hostname, account);
  if (screen === "link") {
    return (
      <main className="bg-page flex min-h-dvh items-center justify-center px-6">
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
  // A first machine is paired by a link alone; else Join (Sign in first), held where this browser can't keep a key.
  let join: ReactNode = null;
  if (!account.none) {
    join = cant ? (
      <span aria-disabled="true" className={disabled} title={CANT_KEEP}>
        {account.email ? "Join a machine" : "Sign in"}
      </span>
    ) : (
      <Link
        className={cn(
          primary,
          "mt-1 flex h-11 items-center justify-center md:h-9"
        )}
        hash={account.email ? undefined : "in"}
        to="/account"
      >
        {account.email ? "Join a machine" : "Sign in"}
      </Link>
    );
  }
  return (
    <main className="bg-page flex min-h-dvh items-center justify-center px-6">
      <div className="flex w-full max-w-sm flex-col gap-3">
        <Logo className="size-9" />
        <h1 className="text-[28px] leading-tight font-semibold text-balance">
          {account.none ? "Pair your first machine" : "Join your machines"}
        </h1>
        {first}
        <p className="text-muted text-[15px] leading-relaxed text-pretty">
          <JoinWords email={account.email} none={account.none} />
        </p>
        {alert}
        {join}
        <section
          aria-label="Pair by a link"
          className="border-line mt-3 flex flex-col gap-3 border-t pt-5"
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
// Where this browser stands with the account: signed in with no machine yet, signed in, or not signed in.
function JoinWords({ email, none }: { email?: string; none?: boolean }) {
  if (!email) {
    return "Sign in to your Zero account, then join one of its machines with your Secret Key, or ask on a machine already in.";
  }
  if (none) {
    return (
      <>
        You're signed in as{" "}
        <span className="text-ink font-medium">{email}</span>. No machine is in
        your account yet, so there is no Secret Key yet. Pair this browser with
        your machine by a link. Then add the machine on your account page: your
        Secret Key is made and shown then.
      </>
    );
  }
  return (
    <>
      You're signed in as <span className="text-ink font-medium">{email}</span>.
      Join one of your account's machines with your Secret Key, or ask on a
      machine already in.
    </>
  );
}

function PasteLink({ cant }: { cant: boolean }) {
  const [wrong, setWrong] = useState(false);
  const submit = useCallback((event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const query = String(new FormData(event.currentTarget).get("link") ?? "")
      .trim()
      .match(ZERO_PAIR)?.[1];
    if (!query) {
      return setWrong(true);
    }
    location.hash = query;
    location.reload();
  }, []);
  const typed = useCallback(() => setWrong(false), []);
  return (
    <form className="flex flex-col gap-2" onSubmit={submit}>
      <div className="flex gap-2">
        <input
          aria-invalid={wrong}
          aria-label="Pair link"
          autoCapitalize="none"
          autoComplete="off"
          className={`${field} min-w-0 flex-1 font-mono`}
          disabled={cant}
          name="link"
          onChange={typed}
          placeholder="zero://pair?relay=…"
          required
          spellCheck={false}
          title={cant ? CANT_KEEP : undefined}
        />
        <button
          className={cn(primary, "h-11 md:h-9")}
          disabled={cant}
          title={cant ? CANT_KEEP : undefined}
          type="submit"
        >
          Pair
        </button>
      </div>
      {wrong ? (
        <p className="text-red text-sm" role="alert">
          That isn't a pair link: it starts with zero://pair?
        </p>
      ) : null}
    </form>
  );
}

function WithCode() {
  // A pair link opened here and not taken: why, until a code is tried.
  const refused = useZero((s) => s.refused);
  const [code, setCode] = useState("");
  const [pairing, setPairing] = useState(false);
  const [tried, setError] = useState<string | null>(null);
  const error =
    tried ?? (refused ? refused.replace(TRAILING_PERIOD, ".") : null);
  const [again, setAgain] = useState<Again | null>(null);
  // The page's one field, ready to type in; on touch, the keyboard waits for a tap.
  const input = useRef<HTMLInputElement | null>(null);
  useEffect(() => {
    if (!matchMedia("(pointer: coarse)").matches) {
      input.current?.focus();
    }
  }, []);
  useEffect(() => {
    fetch("/pair")
      .then((r) => (r.ok ? (r.json() as Promise<Again>) : null))
      .then(setAgain, () => undefined);
  }, []);

  const submit = useCallback(
    async (event: FormEvent) => {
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
        input.current?.select();
      } finally {
        setPairing(false);
      }
    },
    [code, pairing]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setCode(e.target.value),
    []
  );

  return (
    <main className="bg-page flex min-h-dvh items-center justify-center px-6">
      <form className="flex w-full max-w-sm flex-col gap-6" onSubmit={submit}>
        <div className="flex flex-col gap-3">
          <Logo className="size-9" />
          <h1 className="text-[28px] leading-tight font-semibold text-balance">
            Pair this browser with Zero
          </h1>
          <p className="text-muted text-[15px] leading-relaxed text-pretty">
            Type the code that{" "}
            <code className="text-ink font-mono text-[0.9em]">zerod serve</code>{" "}
            printed in your terminal. This browser keeps the pairing.
          </p>
        </div>
        <div className="flex flex-col gap-2">
          <label className="text-sm font-medium" htmlFor="code">
            Pairing code
          </label>
          <input
            aria-describedby={error ? "code-error" : undefined}
            aria-invalid={!!error}
            autoComplete="one-time-code"
            className="bg-raised ring-line placeholder:text-faint aria-[invalid=true]:ring-red h-12 rounded-xl px-4 font-mono text-lg tracking-[0.12em] tabular-nums ring-1 transition-shadow duration-150 outline-none focus-visible:ring-2 focus-visible:ring-[var(--focus)]"
            data-1p-ignore
            id="code"
            inputMode="numeric"
            name="code"
            onChange={type}
            placeholder="000 000"
            ref={input}
            spellCheck={false}
            value={code}
          />
          {/* Its line kept: the button below doesn't move when an error shows. */}
          <p className="text-red min-h-5 text-sm" id="code-error" role="alert">
            {error}
          </p>
        </div>
        <button
          className="bg-knob text-on-knob h-11 rounded-xl text-[15px] font-medium transition-[scale,opacity] duration-150 ease-out active:scale-[0.96] disabled:opacity-40"
          disabled={!code.trim() || pairing}
          type="submit"
        >
          {pairing ? "Pairing…" : "Pair"}
        </button>
        {/* Below the button: they come a moment after the page. Their room is kept from the first paint (two lines
            and two commands), as the form is centred: nothing above them moves when they come. */}
        <div className="text-muted flex min-h-[150px] flex-col gap-2 text-sm">
          {again ? (
            <>
              <p className="text-pretty">
                No code, or it expired? Restart Zero:
              </p>
              <Command label="Copy the restart command" text={again.restart} />
              {again.code ? (
                <>
                  <p>Then read the new code:</p>
                  <Command
                    label="Copy the command for the code"
                    text={again.code}
                  />
                </>
              ) : (
                <p>Then type the new code it prints.</p>
              )}
            </>
          ) : null}
        </div>
      </form>
    </main>
  );
}

function Command({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);
  const copyIt = useCallback(
    () =>
      navigator.clipboard
        ?.writeText(text)
        .then(() => {
          setCopied(true);
          return setTimeout(() => setCopied(false), 1500);
        })
        .catch(() => undefined),
    [text]
  );
  return (
    <div className="bg-raised ring-line flex items-center gap-1 rounded-lg py-1 pr-1 pl-3 ring-1">
      {/* One line, as typed: it scrolls sideways rather than breaking mid-word on a phone. */}
      <code className="text-ink min-w-0 flex-1 overflow-x-auto py-1 font-mono text-[13px] leading-relaxed whitespace-pre select-all">
        {text}
      </code>
      <button
        aria-label={label}
        className="text-muted hover:bg-hover hover:text-ink relative flex size-8 shrink-0 items-center justify-center rounded-md transition-colors duration-150 after:absolute after:-inset-1.5 md:after:hidden"
        onClick={copyIt}
        title={copied ? "Copied" : "Copy"}
        type="button"
      >
        <Icon className="size-4" name={copied ? "check" : "copy"} />
      </button>
    </div>
  );
}
