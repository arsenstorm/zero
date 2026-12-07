import { Link, useNavigate } from "@tanstack/react-router";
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
import {
  accountServed,
  machines,
  pairScreen,
  session,
  signInWithPasskey,
} from "../lib/account";
import { inMac, PAIR_STEP, post } from "../lib/app-shell";
import { joinAfterPasskey } from "../lib/join";
import { CANT_KEEP } from "../lib/remote-link";
import { useZero, zero } from "../lib/zero";
import { into, useKeeps } from "./join";
import { Logo } from "./logo";
import { CantUsePasskey, PasskeyButton, secondWide } from "./passkey-first";
import { PairByLink } from "./paste-link";
import { Icon } from "./ui/icon";

const TRAILING_PERIOD = /\.?$/u;

// zerod takes a code at /pair only on this machine (its Host check; its page's name is zero.localhost): a page
// from anywhere else, such as the console at console.withzero.dev, pairs by the link zerod prints.
// Zero for Mac pairs its local page itself (MacPair): the code step only if that fails.
export function Pairing() {
  const code = pairScreen(location.hostname, { served: false }) === "code";
  const [step, setStep] = useState(!(inMac && code));
  const failed = useCallback(() => setStep(true), []);
  useEffect(() => {
    if (step) {
      dispatchEvent(new Event(PAIR_STEP));
    }
  }, [step]);
  if (!step) {
    return <MacPair failed={failed} />;
  }
  return code ? <WithCode /> : <WithLink />;
}

// The app is asked for zerod's code (needPair) and pairs with it as the code step would; the splash stays meanwhile.
// No code within 3 s, or one refused: the code step.
const MAC_WAIT = 3000;
function MacPair({ failed }: { failed: () => void }) {
  useEffect(() => {
    let asked = false;
    const late = setTimeout(failed, MAC_WAIT);
    const heard = (e: Event) => {
      const { detail } = e as CustomEvent<{ type?: string; code?: unknown }>;
      if (detail?.type !== "pair" || typeof detail.code !== "string" || asked) {
        return;
      }
      asked = true;
      clearTimeout(late);
      zero.pair(detail.code).catch(failed);
    };
    addEventListener("zero-shell", heard);
    post({ type: "needPair" });
    return () => {
      clearTimeout(late);
      removeEventListener("zero-shell", heard);
    };
  }, [failed]);
  return null;
}

// How to get a new code, as zerod says it (`GET /pair`): the command that restarts it, and the one that reads the
// code it then makes (null: the code is in its output). A code is made only as zerod starts.
// On the tailnet, zerod gives no commands: its words say where a code is made instead (`error`).
interface Again {
  code?: string | null;
  error?: string;
  restart?: string;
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
  const readAccount = useCallback(
    () =>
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
      }),
    []
  );
  useEffect(() => {
    // An account server that hangs leaves no blank page: after 4 s the screen is drawn as with none answering (a
    // console still leads to Sign in), and the answer, when it comes, takes its place.
    const late = setTimeout(
      () => setAccount((now) => now ?? { served: false }),
      4000
    );
    readAccount();
    return () => clearTimeout(late);
  }, [readAccount]);
  // A browser that can't keep the key pairs and joins in vain: said first, the ways in disabled in place.
  const cant = useKeeps() === false;
  // The passkey first; the other ways (a password, the Secret Key, Ask, a pair link) behind "Can't use a passkey?".
  const [others, setOthers] = useState(false);
  const showOthers = useCallback(() => setOthers(true), []);
  const [busy, setBusy] = useState<string | false>(false);
  const [said, setSaid] = useState<string | null>(null);
  const navigate = useNavigate();
  // Signed in with the passkey, in at once (lib/join joinAfterPasskey). No key kept: the account page, its machines'
  // Join. The kept key refused: why, here, with the other ways open (signed in now: Join a machine).
  const passkey = useCallback(() => {
    setBusy("Signing in…");
    setSaid(null);
    signInWithPasskey()
      .then(() => {
        setBusy("Joining…");
        return joinAfterPasskey();
      })
      .then(
        (joined) => {
          if (joined === "in") {
            return into();
          }
          if (!joined) {
            return navigate({ to: "/account" });
          }
          setSaid(joined.said);
          setOthers(true);
          setBusy(false);
          return readAccount();
        },
        (e: Error) => {
          setSaid(e.message);
          setBusy(false);
        }
      );
  }, [navigate, readAccount]);
  const first = cant && (
    <p
      className="text-red text-[15px] leading-relaxed text-pretty"
      role="alert"
    >
      {CANT_KEEP}
    </p>
  );
  const alert = (refused || said) && (
    <p className="text-red text-sm text-pretty" role="alert">
      {(said ?? refused ?? "").replace(TRAILING_PERIOD, ".")}
    </p>
  );
  const pair = (
    <PairByLink cant={cant} className="text-[15px] leading-relaxed" />
  );
  // Nothing until the account answers: signed in or not, a console leads with another screen, so neither shows and then
  // swaps.
  if (!account) {
    return <main className="bg-page min-h-dvh" />;
  }
  const screen = pairScreen(location.hostname, account);
  if (screen === "link") {
    return (
      <Screen title="Pair this browser with Zero">
        {first}
        {pair}
        {alert}
      </Screen>
    );
  }
  // A console: the passkey first, with why this browser is here again; the other ways behind one quiet line. A first
  // machine is paired by a link alone, said openly.
  const pairSection = (
    <section
      aria-label="Pair by a link"
      className="border-line mt-3 flex flex-col gap-3 border-t pt-5"
    >
      <h2 className="text-[15px] font-semibold">Pair by a link</h2>
      {pair}
    </section>
  );
  if (account.none) {
    return (
      <Screen title="Pair your first machine">
        {first}
        <p className="text-muted text-[15px] leading-relaxed text-pretty">
          <JoinWords email={account.email} none />
        </p>
        {alert}
        {pairSection}
      </Screen>
    );
  }
  return (
    <Screen title="Join your machines">
      {first}
      <p className="text-muted text-[15px] leading-relaxed text-pretty">
        <JoinWords email={account.email} />
      </p>
      {alert}
      <div className="mt-1 flex flex-col gap-2">
        <PasskeyButton
          busy={busy}
          disabled={cant}
          onClick={passkey}
          title={cant ? CANT_KEEP : undefined}
        >
          Sign in with a passkey
        </PasskeyButton>
        {account.email ? null : (
          <Link className={secondWide()} hash="up" to="/account">
            Make an account
          </Link>
        )}
      </div>
      {others ? (
        <OtherWays cant={cant} email={account.email} pair={pair} />
      ) : (
        <CantUsePasskey disabled={!!busy} onClick={showOthers} />
      )}
    </Screen>
  );
}

// Behind "Can't use a passkey?": a password sign-in (or, signed in, the Join screen: Secret Key or Ask), and a pair link.
function OtherWays({
  email,
  cant,
  pair,
}: {
  email?: string;
  cant: boolean;
  pair: ReactNode;
}) {
  const otherWay = email ? "Join a machine" : "Sign in with a password";
  return (
    <section
      aria-label="Other ways in"
      className="border-line mt-3 flex flex-col gap-3 border-t pt-5"
    >
      <h2 className="text-[15px] font-semibold">Other ways in</h2>
      <p className="text-muted text-[15px] leading-relaxed text-pretty">
        {email
          ? "Join a machine with your Secret Key, or ask on a machine already in."
          : "Sign in with your e-mail and password, then join a machine with your Secret Key, or ask on a machine already in."}
      </p>
      {cant ? (
        <span
          aria-disabled="true"
          className={cn(secondWide(), "opacity-40")}
          title={CANT_KEEP}
        >
          {otherWay}
        </span>
      ) : (
        <Link
          className={secondWide()}
          hash={email ? undefined : "password"}
          to="/account"
        >
          {otherWay}
        </Link>
      )}
      <h2 className="mt-3 text-[15px] font-semibold">Pair by a link</h2>
      {pair}
    </section>
  );
}

// The console's screens: Zero's mark, a title, one column, held from the top as the account page's (Alone): the other
// ways opening under it move nothing above.
function Screen({ title, children }: { title: string; children: ReactNode }) {
  return (
    <main className="bg-page flex min-h-dvh justify-center px-6 pt-[max(24px,12vh)] pb-10">
      <div className="flex w-full max-w-sm flex-col gap-3">
        <Logo className="size-9" />
        <h1 className="text-[28px] leading-tight font-semibold text-balance">
          {title}
        </h1>
        {children}
      </div>
    </main>
  );
}

// The pair link zerod prints, pasted: its query is taken from the page's fragment as the console's link gives it
// (remote.ts), so the page opens again with it there.
// Where this browser stands with the account: signed in with no machine yet, signed in, or not signed in.
function JoinWords({ email, none }: { email?: string; none?: boolean }) {
  if (!email) {
    return "Sign in with your passkey: if it keeps your Secret Key, this browser joins your machine at once.";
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
      Sign in with your passkey: if it keeps your Secret Key, this browser joins
      your machine at once.
    </>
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
      .then((r) =>
        r.ok || r.status === 404 ? (r.json() as Promise<Again>) : null
      )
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
          className="bg-knob text-on-knob h-11 rounded-xl text-[15px] font-medium transition-[opacity] duration-150 ease-out active:brightness-90 disabled:opacity-40"
          disabled={!code.trim() || pairing}
          type="submit"
        >
          {pairing ? "Pairing…" : "Pair"}
        </button>
        {/* Below the button: they come a moment after the page. Their room is kept from the first paint (two lines
            and two commands), as the form is centred: nothing above them moves when they come. */}
        <div className="text-muted flex min-h-[150px] flex-col gap-2 text-sm">
          {again?.error ? (
            <p className="text-pretty">
              {again.error.replace(TRAILING_PERIOD, ".")}
            </p>
          ) : null}
          {again?.restart ? (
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
