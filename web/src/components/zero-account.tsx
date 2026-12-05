import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import {
  type FormEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import {
  addPasskey,
  again,
  askReset,
  attachThisMac,
  backupSignIn,
  changeEmail,
  changePassword,
  changingEmail,
  confirmEmail,
  deleteAccount,
  droppedLink,
  type Hold,
  type Kept,
  keepKey,
  keepSecretKey,
  keptHere,
  linkWords,
  type Machine,
  machines,
  needsName,
  newBackupCode,
  noMachine,
  notAllowed,
  otherAccount,
  type Passkey,
  passkeyKeeps,
  passkeys,
  rekeep,
  removedNotice,
  removePasskey,
  resetPassword,
  type Session,
  sendAgain,
  session,
  signIn,
  signInWithPasskey,
  signOut,
  signUp,
  standing,
  thisMachine,
  unlocked,
} from "../lib/account";
import {
  codeProblem,
  joinAfterPasskey,
  joinKept,
  keyProblem,
  LAST_JOINED,
} from "../lib/join";
import { must } from "../lib/must";
import { pairing } from "../lib/remote-link";
import { makeSecretKey, symbolsOf } from "../lib/secret-key";
import { useZero } from "../lib/zero";
import "./emergency-kit.css";

import { stamp } from "../lib/words";
import { accountPage, useAccountServed } from "./account-card";
import { Confirm } from "./confirm";
import { into, Join } from "./join";
import { Logo } from "./logo";
import { PasskeyButton, secondWide } from "./passkey-first";
import { Frame, Row, Section } from "./settings";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import { Icon } from "./ui/icon";
import { button, control, dangerSoft, field, ghost, primary } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

const LEADING_HASH = /^#/u;

// Settings › Zero account, and /account on its own (the mail's links open it in any browser, paired or not): only where
// the page has an account server beside it (build-dev/web/accounts-plan.md, section 0). A website account: e-mail and
// password, passkeys, a backup code. This Mac attaches after sign-in; the Secret Key is made then, shown once, and
// never sent.

function Alert({ said }: { said: string | null }) {
  return said ? (
    <p className="text-red text-sm" role="alert">
      {said}
    </p>
  ) : null;
}

// A step the Mac may hold for the user's Allow there (through the relay, 5 minutes): attaching a Mac kept in another
// account, and a new Secret Key. Waiting, a line takes the step's buttons' place at their height; a refusal or the
// time running out is said there too, calmly, with Try again.
type Held =
  | { waiting: true; cancel?: () => void; allow?: () => void; refused?: string }
  | { said: string; again: () => void; dismiss: () => void };

// New Secret Key's key, held outside the page's components: `made` until the machine keeps it (a Try again after a
// dropped link keeps the same key), then `unshown` until it is on screen. Settings › Account can be drawn again while
// the link reconnects; the key the machine kept is shown when it is (never stored, this tab's memory only).
const renewing: { made: string | null; unshown: string | null } = {
  made: null,
  unshown: null,
};

function useAllow() {
  const [held, setHeld] = useState<Held | null>(null);
  // From the click to the answer: no other step the Mac signs starts meanwhile, so none supersedes a keep.
  const [pending, setPending] = useState(false);
  const turn = useRef<number>(0);
  /** `then` runs only while the page still waits on this step; errors other than the Mac's no go to `fail`; Cancel
   *  calls `cancelled`. */
  const run = useCallback(function attempt<T>(
    work: (hold: Hold) => Promise<T>,
    then: (result: T) => void,
    fail: (e: Error) => void,
    cancelled?: () => void
  ) {
    turn.current += 1;
    const mine = turn.current;
    const current = () => turn.current === mine;
    const stop = new AbortController();
    const cancel = () => {
      stop.abort();
      turn.current += 1;
      setHeld(null);
      setPending(false);
      return cancelled?.();
    };
    setHeld(null);
    setPending(true);
    // An Allow zerod refuses keeps the step waiting (it can still be allowed on the machine), its reason under it.
    const waiting = (
      cancellable: boolean,
      allowing?: () => Promise<string | null>
    ) => {
      const holding = {
        waiting: true as const,
        cancel: cancellable ? cancel : undefined,
      };
      const allow =
        allowing &&
        (() => {
          allowing().then(
            (refused) =>
              current() && refused && setHeld({ ...holding, allow, refused })
          );
        });
      return current() && setHeld({ ...holding, allow });
    };
    const answered = () => current() && setHeld(null);
    work({ waiting, answered, signal: stop.signal }).then(
      (result) => {
        if (current()) {
          setHeld(null);
          setPending(false);
          then(result);
        }
      },
      (e: Error) => {
        if (!current()) {
          return;
        }
        setPending(false);
        const said = notAllowed(e.message);
        if (said) {
          return setHeld({
            said,
            again: () => attempt(work, then, fail, cancelled),
            dismiss: () => setHeld(null),
          });
        }
        setHeld(null);
        fail(e);
      }
    );
  }, []);
  return { held, pending, run };
}

// Who allows a step: this browser (paired with the machine before it), else the machine itself.
const allowWords = (held: { allow?: () => void }) =>
  held.allow
    ? "The machine asks you to allow this."
    : "Allow this in Zero on the machine itself.";

function AllowLine({ held }: { held: Held }) {
  const line = (
    <div
      className="text-muted flex h-9 min-w-0 items-center gap-2 text-sm max-md:w-full max-md:justify-between md:h-8"
      role="status"
    >
      {/* This browser gives the Allow itself when it was paired with the machine before the step; else the machine does. */}
      <span className="min-w-0 truncate">
        {"waiting" in held ? allowWords(held) : held.said}
      </span>
      {"waiting" in held ? (
        (held.allow || held.cancel) && (
          <span className="flex shrink-0">
            {held.allow ? (
              <button className={ghost} onClick={held.allow} type="button">
                Allow
              </button>
            ) : null}
            {held.cancel ? (
              <button className={ghost} onClick={held.cancel} type="button">
                Cancel
              </button>
            ) : null}
          </span>
        )
      ) : (
        <span className="flex shrink-0">
          <button className={ghost} onClick={held.again} type="button">
            Try again
          </button>
          <button
            aria-label="Dismiss"
            className={ghost}
            onClick={held.dismiss}
            type="button"
          >
            <Icon className="size-4" name="xmark" />
          </button>
        </span>
      )}
    </div>
  );
  if (!("waiting" in held && held.refused)) {
    return line;
  }
  return (
    <div className="flex min-w-0 flex-col max-md:w-full">
      {line}
      <p className="text-red text-sm text-pretty" role="alert">
        {held.refused}
      </p>
    </div>
  );
}

// A Secret Key just shown, and its machine: a passkey asked once seals it (SealStep), so a passkey sign-in joins with
// no key typed. After the key: the passkey offer (a sign-up), the seal (an account with a passkey this page holds no
// wrap key for), or the account.
interface Seal {
  key: string;
  signing: string;
}
type After = "passkey" | "seal" | "in";
// A new key, once shown: sealed with one of the account's passkeys, unless this page's passkey sealed it already
// (rekeep).
const keyAfter = (keyCount: number): After =>
  keyCount && !unlocked() ? "seal" : "in";

// `key`: the passkey first (the sign-in screen); `in`: e-mail and password, behind "Can't use a passkey?".
type Mode = "key" | "up" | "in" | "forgot" | "backup";
type Step =
  | { kind: "out"; mode?: Mode; note?: string }
  | { kind: "check"; email: string; why: "up" | "reset" }
  | { kind: "verify"; token: string }
  | { kind: "reset"; token: string }
  | { kind: "code"; code: string; email: string; noKey?: boolean; seal?: Seal }
  | { kind: "key"; key: string; email: string; after: After; seal?: Seal }
  | { kind: "passkey"; email: string; seal?: Seal }
  | { kind: "seal"; email: string; seal: Seal }
  | { kind: "in"; who: Session; note?: string }
  | { kind: "join"; who: Session; machine: Machine; said?: string };
const out: Step = { kind: "out" };

/** A link from the mail: its token is in the fragment, so it reaches no server log. */
function fromLink(hash: string): Step | null {
  const fields = new URLSearchParams(hash.replace(LEADING_HASH, ""));
  const verify = fields.get("verify");
  const reset = fields.get("reset");
  if (verify) {
    return { kind: "verify", token: verify };
  }
  return reset ? { kind: "reset", token: reset } : null;
}

// /account opened from a mail, outside the app's frame (no rail, no sidebar): one centred column under Zero's mark.
function Alone({
  title,
  error,
  back,
  children,
}: {
  title: string;
  error?: string | null;
  back?: { to: string; label: string };
  children: ReactNode;
}) {
  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto flex max-w-[560px] flex-col gap-8 px-4 pt-[max(24px,12vh)] pb-10">
        <div className="flex flex-col gap-2">
          {/* The way out, whatever the page shows under it: a dead link's error, a page with no account server. */}
          {back ? (
            <Link
              className="text-muted hover:text-ink flex h-11 items-center gap-1 self-start text-[13px] transition-colors duration-150 md:h-7"
              to={back.to}
            >
              <Icon className="size-3.5 rotate-180" name="chevron-right" />
              {back.label}
            </Link>
          ) : null}
          <h1 className="flex items-center gap-3 text-[28px] leading-tight font-semibold">
            <Logo className="size-7" />
            {title}
          </h1>
        </div>
        {error ? (
          <p className="text-red text-sm" role="alert">
            {error}
          </p>
        ) : null}
        {children}
      </div>
    </div>
  );
}

export function ZeroAccount({ standalone = false }: { standalone?: boolean }) {
  const served = useAccountServed();
  const [step, setStep] = useState<Step | null>(null);
  const [error, setError] = useState<string | null>(null);
  const refresh = useCallback(
    (note?: string, first?: Mode) =>
      session().then(
        // No one signed in: the passkey first, unless there is something to say after a password step (then the
        // password form), or the link asked for a form (#up, #password).
        (who) => {
          setError(null);
          return setStep(
            who
              ? { kind: "in", who, note }
              : { kind: "out", mode: first ?? (note ? "in" : "key"), note }
          );
        },
        (e: Error) => setError(e.message)
      ),
    []
  );
  // From the router's location, so a link opened in a tab already on this page (only its fragment changes) counts too.
  const hash = useRouterState({ select: (s) => s.location.hash });
  const navigate = useNavigate();
  // What the address says, with the step this page is at then.
  const arrived = useEffectEvent((at: string) => {
    const link = fromLink(at);
    if (!link) {
      if (step === null || step === undefined) {
        refresh(undefined, linked[at.replace(LEADING_HASH, "")]);
      }
      return;
    }
    setStep(link);
    // Read once, then taken off the address.
    navigate({ to: ".", hash: "", replace: true });
  });
  useEffect(() => {
    if (served) {
      arrived(hash);
    }
  }, [served, hash]);
  // One way back at a time: the Join step draws its own ("Zero account"), so the page's goes while it shows.
  const back =
    standalone && step?.kind !== "join"
      ? { to: "/", label: "Zero" }
      : undefined;
  const Shell = standalone ? Alone : Frame;
  // No account server, or one this browser couldn't reach (accountServed answers no for both): told apart by whether
  // anything answers at its address.
  const [unreached, setUnreached] = useState(false);
  useEffect(() => {
    if (served === false) {
      fetch("/api/auth/ok", { cache: "no-store" }).then(
        () => setUnreached(false),
        () => setUnreached(true)
      );
    }
  }, [served]);
  // After a sign-in the server took: the session read. None kept (cookies refused) is said, with the form usable again;
  // a read that fails goes back to the form's own error line.
  const signedIn = useCallback(
    () =>
      session().then((who) => {
        setError(null);
        setStep(
          who
            ? { kind: "in", who }
            : {
                kind: "out",
                mode: "in",
                note: "The account server took your sign-in, but this browser kept no session. Allow cookies for this site, then sign in again.",
              }
        );
      }),
    []
  );
  // After a passkey sign-in: in at once (lib/join joinAfterPasskey); the kept key refused, its Join screen with why;
  // nothing to join, the account.
  const passkeyIn = useCallback(async () => {
    const joined = await joinAfterPasskey();
    if (joined === "in") {
      return into();
    }
    const who = joined && (await session());
    if (joined && who) {
      return setStep({ kind: "join", who, ...joined });
    }
    return signedIn();
  }, [signedIn]);
  const check = useCallback(
    (email: string, why: "up" | "reset") =>
      setStep({ kind: "check", email, why }),
    []
  );
  const code = useCallback(
    (shown: string, email: string) =>
      setStep({ kind: "code", code: shown, email }),
    []
  );
  const toSignIn = useCallback(() => setStep({ kind: "out", mode: "key" }), []);
  const verified = useCallback((note?: string) => refresh(note), [refresh]);
  const passwordSet = useCallback(
    () =>
      setStep({
        kind: "out",
        mode: "in",
        note: "Your password is set, and every session is signed out. Sign in with it.",
      }),
    []
  );
  if (served === false) {
    return (
      <Shell back={back} title={accountPage.title}>
        {unreached ? (
          <div className="flex flex-col items-start gap-3">
            <p className="text-red text-sm text-pretty" role="alert">
              Zero couldn't reach the account server. Check this device's
              connection, then try again.
            </p>
            <button className={button} onClick={reload} type="button">
              Try again
            </button>
          </div>
        ) : (
          <p className="text-muted text-sm">
            This page has no account server: open Zero's console to sign up.
          </p>
        )}
      </Shell>
    );
  }
  return (
    <Shell back={back} error={error} title={accountPage.title}>
      {/* Until the session is known, Skullet draws the sign-up form's shape, so the page doesn't jump when it lands. */}
      <Skeleton
        data={step ?? (error ? out : null)}
        label="Loading your account"
        sample={out}
      >
        {(shown) => (
          <div className="flex flex-col gap-8">
            {shown.kind === "out" && (
              <SignedOut
                check={check}
                code={code}
                first={shown.mode}
                key={`${shown.mode}-${shown.note}`}
                note={shown.note}
                passkeyIn={passkeyIn}
                signedIn={signedIn}
              />
            )}
            {shown.kind === "check" && (
              <CheckMail back={toSignIn} email={shown.email} why={shown.why} />
            )}
            {shown.kind === "verify" && (
              <Verify done={verified} token={shown.token} />
            )}
            {shown.kind === "reset" && (
              <Reset done={passwordSet} token={shown.token} />
            )}
            {shown.kind === "code" && (
              <CodeStep setStep={setStep} shown={shown} signedIn={signedIn} />
            )}
            {shown.kind === "seal" && (
              <SealStep done={refresh} seal={shown.seal} />
            )}
            {shown.kind === "key" && (
              <KeyStep refresh={refresh} setStep={setStep} shown={shown} />
            )}
            {shown.kind === "passkey" && (
              <PasskeyStep
                email={shown.email}
                refresh={refresh}
                seal={shown.seal}
                setStep={setStep}
              />
            )}
            {shown.kind === "in" && (
              <InStep
                note={shown.note}
                out={toSignIn}
                setStep={setStep}
                who={shown.who}
              />
            )}
            {shown.kind === "join" && (
              <JoinStep
                machine={shown.machine}
                said={shown.said}
                setStep={setStep}
                who={shown.who}
              />
            )}
          </div>
        )}
      </Skeleton>
    </Shell>
  );
}

function reload() {
  location.reload();
}

type SetStep = (step: Step) => void;

// The Secret Key shown: then the passkey offer after a sign-up, or the account after a new key.
function KeyStep({
  shown,
  setStep,
  refresh,
}: {
  shown: Extract<Step, { kind: "key" }>;
  setStep: SetStep;
  refresh: () => unknown;
}) {
  const { after, email, seal } = shown;
  const done = useCallback(() => {
    if (after === "in" || !seal) {
      return refresh();
    }
    return setStep(
      after === "passkey"
        ? { kind: "passkey", email, seal }
        : { kind: "seal", email, seal }
    );
  }, [after, email, seal, refresh, setStep]);
  return <ShowKey done={done} email={email} secretKey={shown.key} />;
}

// A passkey offered: added, its backup code shown; skipped, the account.
function PasskeyStep({
  email,
  seal,
  setStep,
  refresh,
}: {
  email: string;
  seal?: Seal;
  setStep: SetStep;
  refresh: () => unknown;
}) {
  const done = useCallback(
    (code?: string) =>
      code ? setStep({ kind: "code", code, email, seal }) : refresh(),
    [email, seal, setStep, refresh]
  );
  return <OfferPasskey done={done} email={email} />;
}

// The backup code shown; then, after a sign-up's first key, the seal.
function CodeStep({
  shown,
  setStep,
  signedIn,
}: {
  shown: Extract<Step, { kind: "code" }>;
  setStep: SetStep;
  signedIn: () => unknown;
}) {
  const { email, seal } = shown;
  const done = useCallback(
    () => (seal ? setStep({ kind: "seal", email, seal }) : signedIn()),
    [email, seal, setStep, signedIn]
  );
  return (
    <ShowCode code={shown.code} done={done} email={email} noKey={shown.noKey} />
  );
}

// The Secret Key just shown, sealed with a passkey asked once: the account server keeps a seal only from a sign-in made
// by that passkey (design-passkey-join.md), so a passkey added after the key, or a password sign-in, asks it here.
// A passkey with no PRF can't keep it: said, and the key is typed when joining, as before.
function SealStep({ seal, done }: { seal: Seal; done: () => unknown }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const confirm = useCallback(() => {
    setBusy(true);
    setError(null);
    (async () => {
      await signInWithPasskey();
      if (!unlocked()) {
        throw new Error(
          "This passkey can't keep your Secret Key: its browser or password manager doesn't give Zero what it needs. Type the key when you join a machine."
        );
      }
      await keepKey(
        must(symbolsOf(seal.key), "The Secret Key's symbols"),
        seal.signing
      );
      if (!passkeyKeeps(seal.signing)) {
        throw new Error("Your passkey didn't keep it. Try again.");
      }
      return done();
    })().catch((e: Error) => {
      setError(e.message);
      setBusy(false);
    });
  }, [seal, done]);
  const notNow = useCallback(() => done(), [done]);
  return (
    <div className="flex max-w-sm flex-col gap-3">
      <h2 className="text-[17px] font-semibold">
        Let your passkey keep your Secret Key
      </h2>
      <p className="text-muted text-sm text-pretty">
        Confirm with your passkey once. Then a browser where you sign in with it
        joins this machine, with no key to type.
      </p>
      <PasskeyButton busy={busy && "Confirming…"} onClick={confirm}>
        Confirm with your passkey
      </PasskeyButton>
      <Alert said={error} />
      <button className={quiet} disabled={busy} onClick={notNow} type="button">
        Not now
      </button>
    </div>
  );
}

function InStep({
  who,
  note,
  out: leave,
  setStep,
}: {
  who: Session;
  note?: string;
  out: () => void;
  setStep: SetStep;
}) {
  const { email } = who.user;
  const join = useCallback(
    (machine: Machine, said?: string) =>
      setStep({ kind: "join", who, machine, said }),
    [who, setStep]
  );
  const newCode = useCallback(
    (code: string, noKey?: boolean) =>
      setStep({ kind: "code", code, email, noKey }),
    [email, setStep]
  );
  const newKey = useCallback(
    (key: string, after: After, signing?: string) =>
      setStep({
        kind: "key",
        key,
        email,
        after,
        seal: signing ? { key, signing } : undefined,
      }),
    [email, setStep]
  );
  return (
    <SignedIn
      join={join}
      newCode={newCode}
      newKey={newKey}
      note={note}
      out={leave}
      who={who}
    />
  );
}

function JoinStep({
  who,
  machine,
  said,
  setStep,
}: {
  who: Session;
  machine: Machine;
  said?: string;
  setStep: SetStep;
}) {
  const back = useCallback(() => setStep({ kind: "in", who }), [who, setStep]);
  return <Join back={back} machine={machine} said={said} />;
}

// The forms a link opens: #up (Make an account), #password (Can't use a passkey?). Any other: the passkey first.
const linked: Record<string, Mode | undefined> = { up: "up", password: "in" };

const intro: Record<Mode, string> = {
  key: "Sign in to see your machines. If your passkey keeps your Secret Key, this browser joins your machine at once.",
  up: "One account for your machines, from any browser. Your machines join it after you sign up.",
  in: "Sign in to see your machines and passkeys.",
  forgot:
    "We send a link to set a new password. An account with a passkey signs in with it, or with its backup code.",
  backup: "Your backup code signs you in once. A new one is shown then.",
};

// Sign up, sign in (a password or a passkey), ask for a reset link, or sign in with the backup code. None needs a Mac.
const quiet =
  "h-11 self-start text-sm text-muted transition-colors duration-150 hover:text-ink disabled:opacity-40 md:h-7 md:text-[13px]";

function SignedOut({
  first,
  note,
  signedIn,
  passkeyIn,
  check,
  code,
}: {
  first?: Mode;
  note?: string;
  signedIn: () => Promise<void>;
  passkeyIn: () => Promise<void>;
  check: (email: string, why: "up" | "reset") => void;
  code: (code: string, email: string) => void;
}) {
  const [mode, setMode] = useState<Mode>(first ?? "key");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = useCallback((work: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    work().catch((e: Error) => {
      setError(e.message);
      return setBusy(false);
    });
  }, []);
  const to = useCallback((next: Mode) => {
    setMode(next);
    return setError(null);
  }, []);
  const submit = useCallback(
    (e: FormEvent<HTMLFormElement>) => {
      e.preventDefault();
      const form = new FormData(e.currentTarget);
      const email = String(form.get("email"));
      const secret = String(form.get("password") ?? "");
      if (mode === "up") {
        return run(async () => {
          await signUp(email, secret);
          return check(email, "up");
        });
      }
      if (mode === "in") {
        return run(async () => {
          await signIn(email, secret);
          return await signedIn();
        });
      }
      if (mode === "forgot") {
        return run(async () => {
          await askReset(email);
          return check(email, "reset");
        });
      }
      // A Secret Key typed here never leaves the page (lib/join codeProblem).
      const typed = String(form.get("code"));
      const wrong = codeProblem(typed);
      if (wrong) {
        return setError(wrong);
      }
      run(async () => code((await backupSignIn(email, typed)).code, email));
    },
    [mode, run, check, signedIn, code]
  );
  const passkey = useCallback(
    () =>
      run(async () => {
        await signInWithPasskey();
        return await passkeyIn();
      }),
    [run, passkeyIn]
  );
  const toUp = useCallback(() => to("up"), [to]);
  if (mode === "key") {
    return (
      <div className="flex max-w-sm flex-col gap-3">
        {note ? <p className="text-sm text-pretty">{note}</p> : null}
        <p className="text-muted text-sm text-pretty">{intro.key}</p>
        <PasskeyButton busy={busy && "Signing in…"} onClick={passkey}>
          Sign in with a passkey
        </PasskeyButton>
        <button
          className={secondWide()}
          disabled={busy}
          onClick={toUp}
          type="button"
        >
          Make an account
        </button>
        <Alert said={error} />
        <ModeLink busy={busy} mode="in" to={to}>
          Can't use a passkey?
        </ModeLink>
      </div>
    );
  }
  return (
    <form className="flex max-w-sm flex-col gap-3" onSubmit={submit}>
      {note ? <p className="text-sm text-pretty">{note}</p> : null}
      <p className="text-muted text-sm text-pretty">{intro[mode]}</p>
      <input
        aria-label="E-mail"
        autoComplete="username"
        className={field}
        name="email"
        placeholder="E-mail"
        required
        type="email"
      />
      {(mode === "up" || mode === "in") && (
        <input
          aria-label="Password"
          autoComplete={mode === "up" ? "new-password" : "current-password"}
          className={field}
          key={mode}
          minLength={mode === "up" ? 12 : undefined}
          name="password"
          placeholder={
            mode === "up" ? "Password, 12 characters or more" : "Password"
          }
          required
          type="password"
        />
      )}
      {mode === "backup" && (
        <input
          aria-label="Backup code"
          autoComplete="off"
          className={`${field} font-mono`}
          name="code"
          placeholder="ZB-…"
          required
          spellCheck={false}
        />
      )}
      <Alert said={error} />
      <div className="flex flex-wrap items-center gap-2">
        <button className={primary} disabled={busy} type="submit">
          {busy
            ? {
                up: "Signing up…",
                in: "Signing in…",
                forgot: "Sending…",
                backup: "Signing in…",
              }[mode]
            : {
                up: "Sign up",
                in: "Sign in",
                forgot: "Send link",
                backup: "Sign in with code",
              }[mode]}
        </button>
      </div>
      {/* The other ways in, one quiet line under the form's own buttons. */}
      <div className="flex flex-wrap gap-x-4 pt-1">
        {mode !== "up" && (
          <ModeLink busy={busy} mode="key" to={to}>
            Use a passkey
          </ModeLink>
        )}
        {mode !== "up" && mode !== "forgot" && (
          <ModeLink busy={busy} mode="forgot" to={to}>
            Forgot password
          </ModeLink>
        )}
        {mode !== "up" && mode !== "backup" && (
          <ModeLink busy={busy} mode="backup" to={to}>
            Use a backup code
          </ModeLink>
        )}
        <ModeLink busy={busy} mode={mode === "up" ? "key" : "up"} to={to}>
          {mode === "up" ? "I have an account" : "Make an account"}
        </ModeLink>
      </div>
    </form>
  );
}

// Another way in, a quiet line under the form.
function ModeLink({
  mode,
  busy,
  to,
  children,
}: {
  mode: Mode;
  busy: boolean;
  to: (mode: Mode) => void;
  children: ReactNode;
}) {
  const go = useCallback(() => to(mode), [to, mode]);
  return (
    <button className={quiet} disabled={busy} onClick={go} type="button">
      {children}
    </button>
  );
}

// After sign-up or a reset ask: the same words whether or not the e-mail has an account.
function CheckMail({
  email,
  why,
  back,
}: {
  email: string;
  why: "up" | "reset";
  back: () => void;
}) {
  const [sent, setSent] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const resend = useCallback(
    () =>
      sendAgain(email).then(
        () => setSent(true),
        (e: Error) => setError(e.message)
      ),
    [email]
  );
  return (
    <div className="flex max-w-lg flex-col gap-4">
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[15px] font-semibold">Check your e-mail</h2>
        <p className="text-muted text-sm text-pretty">
          {why === "up"
            ? `We sent a mail to ${email}. Open its link here, and type your password to confirm the e-mail. If that e-mail has an account already, the mail says so.`
            : `If ${email} has an account, we've sent a link to it.`}
        </p>
      </div>
      <Alert said={error} />
      <div className="flex gap-2">
        {why === "up" && (
          <button
            className={button}
            disabled={sent}
            onClick={resend}
            type="button"
          >
            {sent ? "Sent again" : "Send it again"}
          </button>
        )}
        <button className={ghost} onClick={back} type="button">
          Sign in
        </button>
      </div>
    </div>
  );
}

// A confirm link: a sign-up's asks for its password (so a sign-up someone else made with this e-mail stays
// unconfirmed); an e-mail change's goes at once.
function Verify({
  token,
  done,
}: {
  token: string;
  done: (note?: string) => void;
}) {
  const changing = changingEmail(token);
  const [busy, setBusy] = useState(changing);
  const [error, setError] = useState<string | null>(null);
  const run = useCallback(
    (work: Promise<unknown>, note?: string) =>
      work.then(
        () => done(note),
        (e: Error) => {
          setError(e.message);
          return setBusy(false);
        }
      ),
    [done]
  );
  const confirm = useEffectEvent((link: string) =>
    run(
      confirmEmail(link),
      "Confirmed. If you changed your e-mail, open the link sent to the new address next."
    )
  );
  useEffect(() => {
    if (changing) {
      confirm(token);
    }
  }, [changing, token]);
  const submit = useCallback(
    (e: FormEvent<HTMLFormElement>) => {
      e.preventDefault();
      setBusy(true);
      setError(null);
      run(
        confirmEmail(
          token,
          String(new FormData(e.currentTarget).get("password"))
        )
      );
    },
    [token, run]
  );
  // An e-mail change confirms at once: a line while it does, so the page isn't blank.
  if (changing) {
    return error ? (
      <Alert said={error} />
    ) : (
      <p className="text-muted text-sm" role="status">
        Confirming your e-mail…
      </p>
    );
  }
  return (
    <form className="flex max-w-sm flex-col gap-3" onSubmit={submit}>
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[15px] font-semibold">Confirm your e-mail</h2>
        <p className="text-muted text-sm text-pretty">
          Type the password you signed up with. If you didn't sign up, close
          this page.
        </p>
      </div>
      <input
        aria-label="Password"
        autoComplete="current-password"
        autoFocus
        className={field}
        name="password"
        placeholder="Password"
        required
        type="password"
      />
      <Alert said={error} />
      <div>
        <button className={primary} disabled={busy} type="submit">
          Confirm
        </button>
      </div>
    </form>
  );
}

function Reset({ token, done }: { token: string; done: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = useCallback(
    (e: FormEvent<HTMLFormElement>) => {
      e.preventDefault();
      setBusy(true);
      setError(null);
      resetPassword(
        token,
        String(new FormData(e.currentTarget).get("password"))
      ).then(done, (failure: Error) => {
        setError(failure.message);
        return setBusy(false);
      });
    },
    [token, done]
  );
  return (
    <form className="flex max-w-sm flex-col gap-3" onSubmit={submit}>
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[15px] font-semibold">Set a new password</h2>
        <p className="text-muted text-sm text-pretty">
          Every session of your account is signed out then.
        </p>
      </div>
      <input
        aria-label="New password"
        autoComplete="new-password"
        autoFocus
        className={field}
        minLength={12}
        name="password"
        placeholder="New password, 12 characters or more"
        required
        type="password"
      />
      <Alert said={error} />
      <div>
        <button className={primary} disabled={busy} type="submit">
          Set password
        </button>
      </div>
    </form>
  );
}

// Something shown once, to keep, then "I kept it" (none asks the user to type it back). The two are drawn apart on
// purpose (the user took a backup code for the Secret Key, 2026-12-04): each says what it does in its title, the Secret
// Key in a large box with Copy as the main action, the backup code as a small line with an icon to copy it.
function useKept(kit: string, file: string, value: string) {
  const [kept, setKept] = useState(false);
  const [copied, setCopied] = useState(false);
  const save = useCallback(() => {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([kit], { type: "text/plain" }));
    link.download = file;
    link.click();
    setKept(true);
    // Later, not at once: Safari can drop a download whose address is revoked straight after the click.
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
  }, [kit, file]);
  // Refused (no permission, an old browser): said. The value is selectable, and a copy by hand counts as kept.
  const [refused, setRefused] = useState(false);
  const copy = useCallback(
    () =>
      (navigator.clipboard?.writeText(value) ?? Promise.reject()).then(
        () => {
          setKept(true);
          setCopied(true);
          return setRefused(false);
        },
        () => setRefused(true)
      ),
    [value]
  );
  const keep = useCallback(() => setKept(true), []);
  const said = refused ? (
    <p className="text-red text-sm text-pretty" role="alert">
      This browser didn't copy it. Select it above and copy it yourself.
    </p>
  ) : null;
  const print = useCallback(() => {
    window.print();
    return setKept(true);
  }, []);
  // What Print prints (emergency-kit.css): the kit alone.
  const page = createPortal(
    <pre className="hidden" id="emergency-kit">
      {kit}
    </pre>,
    document.body
  );
  return { kept, keep, copied, save, copy, print, page, said };
}

// The Secret Key, once: made here, never sent. A browser joins the account's machines with it. Copy gives the key
// itself and is the main action; the Emergency Kit (a text file with the key) is a second way to keep it.
function ShowKey({
  secretKey,
  email,
  done,
}: {
  secretKey: string;
  email: string;
  done: () => void;
}) {
  const kit = [
    "Zero Emergency Kit",
    "",
    `Account: ${email}`,
    `Console: ${location.origin}`,
    `Secret Key: ${secretKey}`,
    "",
    "A browser joins your machines with this Secret Key. Signing in to your account alone never does.",
    "Zero keeps no copy of the Secret Key and can't show it again. Keep this page where only you can reach it.",
    "This is not your backup code (ZB-...): that one only signs you in to your account.",
  ].join("\n");
  const k = useKept(kit, "Zero Emergency Kit.txt", secretKey);
  return (
    <div className="flex max-w-lg flex-col gap-4">
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[15px] font-semibold">
          Secret Key: joins a browser to your machines
        </h2>
        <p className="text-muted text-sm text-pretty">
          A browser joins your machines with this key. Signing in to your
          account never does. Zero shows it only now and keeps no copy: keep it
          in your password manager.
        </p>
      </div>
      <output
        aria-label="Secret Key"
        className="border-stroke rounded-xl border px-4 py-3 font-mono text-[17px] tracking-wide break-words select-all"
        onCopy={k.keep}
      >
        {secretKey}
      </output>
      <div className="flex flex-wrap items-center gap-2">
        {/* The icon turns to a check, so the row doesn't shift. */}
        <button
          className={`${primary} flex items-center gap-1.5`}
          onClick={k.copy}
          type="button"
        >
          <Icon className="size-4" name={k.copied ? "check" : "copy"} />
          Copy Secret Key
        </button>
        <button
          className={ghost}
          onClick={k.save}
          title="A text file with this key, your e-mail and this page's address"
          type="button"
        >
          Save Emergency Kit
        </button>
        <button className={ghost} onClick={k.print} type="button">
          Print
        </button>
      </div>
      <div>
        <button
          className={button}
          disabled={!k.kept}
          onClick={done}
          title={k.kept ? undefined : "Copy, save or print it first"}
          type="button"
        >
          I kept it
        </button>
      </div>
      {k.said}
      {k.page}
    </div>
  );
}

// The backup code, once: the way back into an account with a passkey (reset by e-mail is off there). The server
// keeps only its hash; it signs in once, and a new one is shown then. `noKey`: the account has no machine yet, so no
// Secret Key was made: said, so this code isn't taken for it.
function ShowCode({
  code,
  email,
  noKey,
  done,
}: {
  code: string;
  email: string;
  noKey?: boolean;
  done: () => void;
}) {
  const kit = [
    "Zero backup code",
    "",
    `Account: ${email}`,
    `Console: ${location.origin}`,
    `Backup code: ${code}`,
    "",
    "If you lose your passkeys, sign in with your e-mail and this code. It works once: a new one is shown then.",
    "It joins no machine: your Secret Key (Z1-...) does that.",
  ].join("\n");
  const k = useKept(kit, "Zero backup code.txt", code);
  return (
    <div className="flex max-w-lg flex-col gap-4">
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[15px] font-semibold">
          Backup code: signs you in if you lose your passkey
        </h2>
        <p className="text-muted text-sm text-pretty">
          It does not join a machine: only your Secret Key does, and that one
          starts with Z1-. This code works once, and a new one is shown then.
          Your account has a passkey, so a reset by e-mail is off. Zero shows
          the code only now.
        </p>
        {noKey ? (
          <p className="text-muted text-sm text-pretty">
            Your account has no Secret Key yet: it is made and shown when you
            add your first machine.
          </p>
        ) : null}
      </div>
      <div className="bg-well flex items-center gap-1 self-start rounded-lg py-1 pr-1 pl-3">
        <output
          aria-label="Backup code"
          className="min-w-0 py-1 font-mono text-[13px] break-all select-all"
          onCopy={k.keep}
        >
          {code}
        </output>
        <button
          aria-label="Copy backup code"
          className="text-muted hover:bg-hover hover:text-ink flex size-11 shrink-0 items-center justify-center rounded-md transition-colors duration-150 md:size-8"
          onClick={k.copy}
          title={k.copied ? "Copied" : "Copy backup code"}
          type="button"
        >
          <Icon className="size-4" name={k.copied ? "check" : "copy"} />
        </button>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <button
          className={primary}
          disabled={!k.kept}
          onClick={done}
          title={k.kept ? undefined : "Copy, save or print it first"}
          type="button"
        >
          I kept it
        </button>
        <button className={ghost} onClick={k.save} type="button">
          Save as file
        </button>
        <button className={ghost} onClick={k.print} type="button">
          Print
        </button>
      </div>
      {k.said}
      {k.page}
    </div>
  );
}

// "Confirm it's you" when the server asks: a fresh sign-in, and once the account has a passkey, by passkey only for the
// strong changes.
interface Asking {
  mode: "any" | "strong";
  retry: () => void;
}

function useSensitive(setError: (said: string | null) => void) {
  const [asking, setAsking] = useState<Asking | null>(null);
  /** Runs `work`; if the server asks who it is, the dialog asks, then runs it again. */
  const run = useCallback(
    function attempt<T>(
      work: () => Promise<T>,
      then: (result: T) => void,
      fail: (e: Error) => void = (e) => setError(e.message)
    ) {
      setError(null);
      work().then(then, (e: Error) => {
        const mode = again(e);
        if (mode) {
          return setAsking({ mode, retry: () => attempt(work, then, fail) });
        }
        fail(e);
      });
    },
    [setError]
  );
  return { asking, setAsking, run };
}

/** Adds a passkey while `stop` holds; its dialog goes when it ends. Cancelled, any answer after is dropped: the
 *  server's ask for a sign-in again too. */
const addingWith =
  (
    setAdding: (
      f: (now: AbortController | null) => AbortController | null
    ) => void
  ) =>
  (stop: AbortController) =>
    addPasskey(stop.signal)
      .catch((e: Error) => {
        throw stop.signal.aborted ? new Error("cancelled") : e;
      })
      .finally(() => setAdding((now) => (now === stop ? null : now)));

// After the Secret Key: a passkey or a security key, so a password isn't the only way in.
function OfferPasskey({
  email,
  done,
}: {
  email: string;
  done: (code?: string) => void;
}) {
  const [adding, setAdding] = useState<AbortController | null>(null);
  const [error, setError] = useState<string | null>(null);
  const sensitive = useSensitive(setError);
  const { run, setAsking } = sensitive;
  const add = useCallback(() => {
    const stop = new AbortController();
    setAdding(stop);
    run(
      () => addingWith(setAdding)(stop),
      (r) => done(r.backupCode),
      (e) => stop.signal.aborted || setError(e.message)
    );
  }, [run, done]);
  const cancel = useCallback(() => {
    adding?.abort();
    return setAdding(null);
  }, [adding]);
  const notNow = useCallback(() => done(), [done]);
  const closeAgain = useCallback(() => {
    setAsking(null);
    setAdding(null);
  }, [setAsking]);
  return (
    <div className="flex max-w-lg flex-col gap-4">
      {adding && !sensitive.asking && <Adding cancel={cancel} />}
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[15px] font-semibold">
          Add a passkey or a security key
        </h2>
        <p className="text-muted text-sm text-pretty">
          Sign in with your fingerprint, your face or a key on your keyring. It
          can't be phished.
        </p>
      </div>
      <Alert said={error} />
      <div className="flex gap-2">
        <button
          className={primary}
          disabled={!!adding}
          onClick={add}
          type="button"
        >
          Add passkey or security key
        </button>
        <button
          className={button}
          disabled={!!adding}
          onClick={notNow}
          type="button"
        >
          Not now
        </button>
      </div>
      {sensitive.asking ? (
        <Again
          email={email}
          {...sensitive.asking}
          onClose={closeAgain}
          passkey={false}
        />
      ) : null}
    </div>
  );
}

const sampleLists: { machines: Machine[]; keys: Passkey[] } = {
  machines: [
    {
      signing: "sample",
      noise: "",
      mac: "00000000",
      relay: "https://relay.example",
    },
  ],
  keys: [
    {
      id: "sample",
      deviceType: "multiDevice",
      createdAt: "2026-01-01",
      backedUp: true,
    },
  ],
};

type Ask =
  | "password"
  | "email"
  | "code"
  | "delete"
  | "key"
  | "set"
  | { remove: Passkey };

function SignedIn({
  who,
  note,
  out: signedOut,
  newKey,
  newCode,
  join,
}: {
  who: Session;
  note?: string;
  out: () => void;
  newKey: (key: string, after: After, signing?: string) => void;
  newCode: (code: string, noKey?: boolean) => void;
  join: (machine: Machine, said?: string) => void;
}) {
  const status = useZero((s) => s.status);
  const ready = status === "ready";
  const [listed, setListed] = useState<{
    machines: Machine[];
    keys: Passkey[];
  } | null>(null);
  const [mac, setMac] = useState<string | null>(null);
  // Whether this browser is paired with a machine at all: by a relay pairing, or connected (paired by code).
  const [kept, setKept] = useState<boolean | null>(null);
  // The machines this browser keeps a pairing with (one in use, `mac`), by Mac id; null until read.
  const [pairedWith, setPairedWith] = useState<Set<string> | null>(null);
  // A machine that forgot this browser while another kept one took over (remote-link.ts forgotten).
  const forgot = useZero((s) => s.forgot);
  // What the Mac this page talks to keeps (accountKept): null from a zerod without the op.
  const [here, setHere] = useState<Kept | null>(null);
  const [error, setError] = useState<string | null>(null);
  // An error the link's drop made goes as the link comes back: the step can be tried again then.
  const wasReady = useRef(ready);
  useEffect(() => {
    if (ready && !wasReady.current) {
      setError((e) => (e && droppedLink(e) ? null : e));
    }
    wasReady.current = ready;
  }, [ready]);
  const [said, setSaid] = useState<string | null>(note ?? null);
  const [ask, setAsk] = useState<Ask | null>(null);
  // What waits on the Mac: "attach" or "key".
  const [acting, setActing] = useState<string | null>(null);
  const allow = useAllow();
  const { run: whenAllowed } = allow;
  const sensitive = useSensitive(setError);
  const { run, setAsking } = sensitive;
  const held = (what: string) =>
    acting === what && allow.held ? <AllowLine held={allow.held} /> : null;
  const { email } = who.user;
  const load = useCallback(
    () =>
      Promise.all([machines(), passkeys()]).then(
        ([m, keys]) => setListed({ machines: m, keys }),
        (e: Error) => setError(e.message)
      ),
    []
  );
  useEffect(() => {
    load();
    // The Mac this browser is paired with through the relay: the one it has joined.
    Promise.all([pairing.get(), pairing.all().catch(() => [])]).then(
      ([p, all]) => {
        setMac(p?.mac ?? null);
        setPairedWith(
          new Set([...all.map((a) => a.mac), ...(p ? [p.mac] : [])])
        );
        return setKept(!!p);
      }
    );
  }, [load]);
  // A key the machine kept while this page was being drawn again: shown now.
  useEffect(() => {
    const key = renewing.unshown;
    if (key) {
      renewing.unshown = null;
      newKey(key, "in");
    }
  }, [newKey]);
  // Asked once connected: before that every call is refused.
  useEffect(() => {
    if (ready) {
      keptHere().then(setHere);
    }
  }, [ready]);
  // From the click to the server's answer: Zero's own dialog says what goes on, under the browser's or the manager's.
  const [adding, setAdding] = useState<AbortController | null>(null);
  const none = listed?.machines.length === 0;
  const add = useCallback(() => {
    const stop = new AbortController();
    setAdding(stop);
    run(
      () => addingWith(setAdding)(stop),
      (r) => (r.backupCode ? newCode(r.backupCode, none) : load()),
      (e) => stop.signal.aborted || setError(e.message)
    );
  }, [run, newCode, none, load]);
  const keysCount = listed?.keys.length ?? 0;
  // Attached, and the key not yet kept: a retry keeps that key, never attaches again.
  const made = useRef<{ first: boolean; network: string; key: string } | null>(
    null
  );
  const { paired, thisMac, joinable, canAttach, network, keyless } =
    whereThisIs({
      kept,
      ready,
      status,
      id: mac ?? here?.mac,
      listed: listed?.machines,
      made: made.current?.network,
      keeps: here?.secretKey,
      pairedWith,
    });
  // A Mac attached before names were kept: its name sent once, silently, so every browser's rows name it. Only a label:
  // any error leaves it.
  const named = useRef<boolean>(false);
  useEffect(() => {
    if (named.current || !ready || !needsName(thisMac, here?.name)) {
      return;
    }
    named.current = true;
    attachThisMac(email).then(load, () => undefined);
  }, [ready, thisMac, here?.name, email, load]);
  const attach = useCallback(
    function attachIt() {
      setActing("attach");
      setError(null);
      const work = (hold: Hold) =>
        (async () => {
          made.current ??= {
            ...(await attachThisMac(email, hold, here?.email)),
            key: makeSecretKey(),
          };
          // The first machine makes the Secret Key: the Mac keeps its public half, so the key the user saves admits.
          if (made.current.first) {
            const symbols = must(
              symbolsOf(made.current.key),
              "The new Secret Key's symbols"
            );
            await keepSecretKey(symbols, made.current.network, email, hold);
            await rekeep(symbols, made.current.network);
          }
          return made.current;
        })();
      whenAllowed(
        work,
        (done) => {
          if (done.first) {
            return newKey(
              done.key,
              keysCount ? keyAfter(keysCount) : "passkey",
              done.network
            );
          }
          load();
          keptHere().then((k) => {
            setHere(k);
            return k && !k.secretKey && setAsk("set");
          });
        },
        (e) => {
          const mode = again(e);
          if (mode) {
            return setAsking({ mode, retry: attachIt });
          }
          setError(
            otherAccount(e.message)
              ? "This machine is in another Zero account. Sign in to that account to add it."
              : linkWords(e.message)
          );
        }
      );
    },
    [whenAllowed, email, here?.email, keysCount, newKey, load, setAsking]
  );
  const renew = useCallback(() => {
    renewing.made ??= makeSecretKey();
    const key = renewing.made;
    const symbols = must(symbolsOf(key), "The new Secret Key's symbols");
    const signing = must(network, "This machine's network");
    setActing("key");
    setError(null);
    // Kept by the Mac, then the passkey's old keys for it dropped and the new one kept with this passkey.
    whenAllowed(
      async (hold) => {
        // It replaces the machine's key: zerod holds it for the Allow, said as it is sent.
        await keepSecretKey(symbols, signing, email, hold, true);
        // Kept by the machine: from here it must be shown, even if this page is drawn again meanwhile.
        renewing.made = null;
        renewing.unshown = key;
        await rekeep(symbols, signing);
      },
      () => {
        renewing.unshown = null;
        newKey(key, keyAfter(keysCount), signing);
      },
      (e) => setError(linkWords(e.message))
    );
  }, [network, whenAllowed, email, newKey, keysCount]);
  // The account's Secret Key, typed: E for this Mac's network. Through the relay a first one is kept at once.
  const set = useCallback(
    (typed: string) => {
      const problem = keyProblem(typed);
      const symbols = symbolsOf(typed);
      if (problem || !symbols) {
        return setError(problem);
      }
      const signing = must(network, "This machine's network");
      setActing("set");
      setError(null);
      whenAllowed(
        async (hold) => {
          await keepSecretKey(symbols, signing, email, hold);
          await rekeep(symbols, signing);
        },
        () => {
          setHere((h) => h && { ...h, secretKey: true });
          return setSaid(
            "This machine keeps your Secret Key now. Browsers join it with that key."
          );
        },
        (e) => setError(e.message)
      );
    },
    [network, whenAllowed, email]
  );
  const strongIn =
    who.session.method === "passkey" || who.session.method === "backup";
  // How this browser reaches a machine: joined to it (with its Secret Key or not), else only listed.
  const reach = (m: Machine) => {
    if (m !== thisMac) {
      if (pairedWith?.has(m.mac)) {
        return "Joined from this browser";
      }
      if (m.mac === forgot) {
        return "It forgot this browser: removed in Devices there. Join it again";
      }
      return passkeyKeeps(m.signing)
        ? "Your passkey unlocks it"
        : "Not joined from this browser";
    }
    const state = keyless
      ? "No Secret Key on this machine"
      : "This browser is using it";
    return (m.name ?? here?.name) ? `This machine · ${state}` : state;
  };
  const leave = useCallback(
    // Signed out whatever the server says (it ends every kind of session, and one already ended): never stranded.
    () => signOut().then(signedOut, signedOut),
    [signedOut]
  );
  const askSet = useCallback(() => setAsk("set"), []);
  const askDelete = useCallback(() => setAsk("delete"), []);
  const closeAsk = useCallback(() => setAsk(null), []);
  const cancelAdding = useCallback(() => {
    adding?.abort();
    return setAdding(null);
  }, [adding]);
  const closeAgain = useCallback(() => {
    setAsking(null);
    setAdding(null);
  }, [setAsking]);
  const passwordChanged = useCallback(
    () => setSaid("Your password is changed."),
    []
  );
  const changeTo = useCallback(
    (f: Record<string, string>) =>
      run(
        () => changeEmail(f.newEmail),
        () =>
          setSaid(
            `Open the link we sent to ${email}, then the one sent to ${f.newEmail}.`
          )
      ),
    [run, email]
  );
  const makeCode = useCallback(
    async () => run(newBackupCode, (r) => newCode(r.code, none)),
    [run, newCode, none]
  );
  const deleteIt = useCallback(
    async () => run(deleteAccount, signedOut),
    [run, signedOut]
  );
  const setTyped = useCallback(
    (f: Record<string, string>) => set(f.secretKey),
    [set]
  );
  const renewIt = useCallback(async () => renew(), [renew]);
  const removing = removingOf(ask);
  const listedMachines = listed?.machines;
  // Gone from the list at once; refused (or the sign-in again given up), the list is read again and says why. Removed,
  // the machines whose Secret Key it kept are named, each to get a New Secret Key.
  const removeKey = useCallback(() => {
    if (!removing) {
      return;
    }
    setListed(
      (l) => l && { ...l, keys: l.keys.filter((k) => k.id !== removing.id) }
    );
    run(
      () => removePasskey(removing),
      (had) => {
        const notice = removedNotice(had, listedMachines ?? []);
        if (notice) {
          setSaid(notice);
        }
        return load();
      },
      (e) => {
        setError(e.message);
        return load();
      }
    );
  }, [removing, run, load, listedMachines]);
  return (
    <>
      {said ? (
        <p className="text-sm text-pretty" role="status">
          {said}
        </p>
      ) : null}
      <Alert said={error} />
      {/* What this browser has and lacks, in words (lib/account standing): nobody has to guess the next step. */}
      {listed && paired !== null && (
        <WhereYouAre
          email={email}
          keeps={here ? here.secretKey : null}
          linked={ready}
          machines={listed.machines.length}
          mine={!!thisMac}
          paired={paired}
        />
      )}
      <AccountSection
        ask={setAsk}
        email={email}
        keyButton={held("key")}
        keys={keysCount}
        leave={leave}
        network={network}
        pending={allow.pending}
        strongIn={strongIn}
      />
      {/* Until both lists land, Skullet draws one row of each. */}
      <Skeleton
        data={listed ?? (error ? { machines: [], keys: [] } : null)}
        label="Loading machines and passkeys"
        sample={sampleLists}
      >
        {(loaded) => (
          <div className="flex flex-col gap-8">
            <Section title="Machines">
              {loaded.machines.map((m) => (
                <Row
                  // Listed only: this browser reaches a machine once it joins it (its Secret Key or a member's approval).
                  detail={reach(m)}
                  key={m.signing}
                  // By its name where its zerod says it; its id on hover.
                  title={
                    <span title={m.mac}>
                      {m.name ??
                        (m === thisMac
                          ? (here?.name ?? "This machine")
                          : "A machine")}
                    </span>
                  }
                >
                  {m === thisMac &&
                    keyless &&
                    (held("set") ?? (
                      <button
                        className={control}
                        disabled={allow.pending}
                        onClick={askSet}
                        type="button"
                      >
                        Set Secret Key
                      </button>
                    ))}
                  {m !== thisMac && pairedWith?.has(m.mac) ? (
                    <UseButton machine={m} />
                  ) : null}
                  {joinable(m) ? <JoinButton join={join} machine={m} /> : null}
                </Row>
              ))}
              {canAttach ? (
                <Row
                  detail={`Paired with this browser, not in your account yet.${loaded.machines.length ? " Adding it makes no new Secret Key: you set yours on it after, or make a new one." : " Adding it makes your Secret Key, shown once then."}`}
                  title="This machine"
                >
                  {held("attach") ?? (
                    <button
                      className={primary}
                      disabled={allow.pending}
                      onClick={attach}
                      type="button"
                    >
                      Add to account
                    </button>
                  )}
                </Row>
              ) : null}
              {!(loaded.machines.length || canAttach) && (
                <Row
                  detail={noMachine({ paired, linked: ready })}
                  title="No machine is in your account yet"
                >
                  {paired === false && (
                    <Link
                      className={`${primary} flex shrink-0 items-center`}
                      to="/"
                    >
                      Pair this browser
                    </Link>
                  )}
                </Row>
              )}
            </Section>
            <Section
              accessory={
                <button
                  className={ghost}
                  disabled={!!adding}
                  onClick={add}
                  type="button"
                >
                  <Icon className="size-4" name="plus" />
                  Add
                </button>
              }
              title="Passkeys and security keys"
            >
              {loaded.keys.map((k) => (
                <Row
                  detail={`Added ${stamp(Date.parse(k.createdAt))}`}
                  key={k.id}
                  title={
                    k.deviceType === "multiDevice" ? "Passkey" : "Security key"
                  }
                >
                  <RemoveKey ask={setAsk} passkey={k} />
                </Row>
              ))}
              {!loaded.keys.length && (
                <Row
                  detail="Your password is the only way in."
                  title="None yet"
                />
              )}
            </Section>
            <Section title="Delete account">
              <Row
                detail="Your machines keep their data and their Secret Key."
                title="Delete your Zero account"
              >
                <button
                  className={dangerSoft}
                  onClick={askDelete}
                  type="button"
                >
                  Delete
                </button>
              </Row>
            </Section>
          </div>
        )}
      </Skeleton>
      {adding && !sensitive.asking && <Adding cancel={cancelAdding} />}
      {sensitive.asking ? (
        <Again
          email={email}
          {...sensitive.asking}
          cancelled={load}
          onClose={closeAgain}
          passkey={keysCount > 0}
        />
      ) : null}
      {ask === "password" && (
        <PasswordDialog
          changed={passwordChanged}
          onClose={closeAsk}
          sensitive={sensitive}
          strongIn={strongIn}
        />
      )}
      {ask === "email" && (
        <FormDialog
          action="Send link"
          detail="We send a link to your current e-mail first, then one to the new address."
          fields={[["newEmail", "New e-mail", "email"]]}
          onClose={closeAsk}
          run={changeTo}
          title="Change e-mail"
        />
      )}
      {ask === "code" && (
        <Confirm
          action="Make new code"
          detail="The one you kept stops working."
          onClose={closeAsk}
          run={makeCode}
          title="Make a new backup code?"
        />
      )}
      {ask === "delete" && (
        <Confirm
          action="Delete"
          detail="Your passkeys and the list of your machines go. Your machines keep their data and their Secret Key."
          onClose={closeAsk}
          run={deleteIt}
          title="Delete your Zero account?"
        />
      )}
      {ask === "set" && (
        <FormDialog
          action="Set"
          detail="Type the Secret Key you kept when your first machine was added (Z1-). Browsers then join this machine with it. Lost it? Cancel, then choose New Secret Key."
          fields={[["secretKey", "Secret Key", "off"]]}
          onClose={closeAsk}
          run={setTyped}
          title="Set your Secret Key on this machine"
        />
      )}
      {ask === "key" && (
        <Confirm
          action="Make new key"
          detail={
            keyless
              ? "For when the Secret Key you kept is lost. Browsers join this machine with the new key. Your other machines keep the old one."
              : "Browsers join this machine with the new key only. Your other machines keep the old one, and those already in stay in."
          }
          onClose={closeAsk}
          run={renewIt}
          title="Make a new Secret Key for this machine?"
        />
      )}
      {ask && typeof ask === "object" && (
        <Confirm
          action="Remove"
          detail="It can't sign in to your Zero account any more."
          onClose={closeAsk}
          run={removeKey}
          title="Remove this key?"
        />
      )}
    </>
  );
}

// The passkey a Remove asks about.
const removingOf = (ask: Ask | null) =>
  ask && typeof ask === "object" ? ask.remove : null;

// Use: another machine this browser keeps a pairing with, in use from now on; the page opens its tasks.
function UseButton({ machine }: { machine: Machine }) {
  const [switching, setSwitching] = useState(false);
  const use = useCallback(() => {
    setSwitching(true);
    pairing.use(machine.mac).then(
      () => {
        localStorage.setItem(LAST_JOINED, machine.signing);
        return into();
      },
      () => setSwitching(false)
    );
  }, [machine]);
  return (
    <button
      className={control}
      disabled={switching}
      onClick={use}
      type="button"
    >
      Use
    </button>
  );
}

// Join: with the Secret Key the signed-in passkey keeps for the machine, one click and in (never by itself, so a
// sign-in alone never pairs a borrowed browser); failed, or with none kept, the Join screen asks for the key.
function JoinButton({
  machine,
  join,
}: {
  machine: Machine;
  join: (machine: Machine, said?: string) => void;
}) {
  const [joining, setJoining] = useState(false);
  const joinIt = useCallback(() => {
    if (!passkeyKeeps(machine.signing)) {
      return join(machine);
    }
    setJoining(true);
    joinKept(machine).then(into, (e: Error) => join(machine, e.message));
  }, [join, machine]);
  return (
    <button
      className={primary}
      disabled={joining}
      onClick={joinIt}
      type="button"
    >
      {joining ? "Joining…" : "Join"}
    </button>
  );
}

function RemoveKey({
  passkey,
  ask,
}: {
  passkey: Passkey;
  ask: (ask: Ask) => void;
}) {
  const remove = useCallback(() => ask({ remove: passkey }), [ask, passkey]);
  return (
    <button
      aria-label="Remove"
      className={ghost}
      onClick={remove}
      type="button"
    >
      <Icon className="size-4" name="trash" />
    </button>
  );
}

// Where this browser and the Mac it talks to stand among the account's machines. `made`: the network of a Mac just
// attached, before the list has its row.
function whereThisIs({
  kept,
  ready,
  status,
  id,
  listed,
  made,
  keeps,
  pairedWith,
}: {
  kept: boolean | null;
  pairedWith: Set<string> | null;
  ready: boolean;
  status: string;
  id?: string | null;
  listed?: Machine[];
  made?: string;
  keeps?: boolean;
}) {
  // The Mac this browser is paired with: by its Mac id (the relay pairing's, else its own word); paired by code with no
  // id, the account's only machine. A wrong guess is safe: the server keeps one account per Mac, and zerod checks E
  // under its own key.
  const paired = kept === null ? null : kept || ready;
  const thisMac = paired ? thisMachine(listed, id) : undefined;
  // This Mac's network: its signing key, from its row. A wrong one is safe: zerod checks E under its own key.
  const network = thisMac?.signing ?? made;
  return {
    paired,
    thisMac,
    // Join a machine this browser keeps no pairing with. With none kept, only once the page is at the way in: a browser
    // paired by code, still connecting, would show Join for a moment on a page that is in.
    joinable: (m: Machine) =>
      !!pairedWith &&
      m !== thisMac &&
      !pairedWith.has(m.mac) &&
      (pairedWith.size > 0 || (paired === false && status === "pairing")),
    canAttach: ready && !thisMac && (!!id || listed?.length === 0),
    network,
    // A Mac other than the account's first keeps no Secret Key until the user types theirs here (accounts-plan 3c).
    keyless: !!network && keeps === false,
  };
}

// What this browser has and lacks, in words (lib/account standing): nobody has to guess the next step.
function WhereYouAre(facts: Parameters<typeof standing>[0]) {
  return (
    <Section title="Where you are">
      {standing(facts).map((r) => (
        <Row detail={r.detail} key={r.name} title={r.name}>
          <span
            className={`mr-2 shrink-0 rounded-full px-2 py-0.5 text-xs font-medium ${r.ok ? "bg-well text-muted" : "bg-hover text-ink"}`}
          >
            {r.ok ? "Done" : "Not yet"}
          </span>
        </Row>
      ))}
    </Section>
  );
}

// The account's e-mail and sign-out, its password, its backup code (with passkeys) and the Secret Key.
// `keyButton`: what stands for New Secret Key while the Mac is asked to allow it.
function AccountSection({
  email,
  strongIn,
  keys,
  network,
  pending,
  keyButton,
  ask,
  leave,
}: {
  email: string;
  strongIn: boolean;
  keys: number;
  network?: string;
  pending: boolean;
  keyButton: ReactNode;
  ask: (ask: Ask) => void;
  leave: () => void;
}) {
  const askEmail = useCallback(() => ask("email"), [ask]);
  const askPassword = useCallback(() => ask("password"), [ask]);
  const askCode = useCallback(() => ask("code"), [ask]);
  const askKey = useCallback(() => ask("key"), [ask]);
  return (
    <Section title="Account">
      <Row detail="Signed in" title={email}>
        {/* Under the e-mail on a phone: beside it, the e-mail is cut to a few letters. */}
        <span className="flex shrink-0 gap-2 max-md:basis-full max-md:pt-1.5">
          <button className={control} onClick={askEmail} type="button">
            Change e-mail
          </button>
          <button className={control} onClick={leave} type="button">
            Sign out
          </button>
        </span>
      </Row>
      <Row
        detail={
          strongIn
            ? "Set a new one: you signed in with a passkey or backup code."
            : "Change it with your current one."
        }
        title="Password"
      >
        <button className={control} onClick={askPassword} type="button">
          Change password
        </button>
      </Row>
      {keys > 0 && (
        <Row
          detail="Signs you in once if you lose your passkeys."
          title="Backup code"
        >
          <button className={control} onClick={askCode} type="button">
            New backup code
          </button>
        </Row>
      )}
      <Row
        detail="A new machine joins your machines with it."
        title="Secret Key"
      >
        {keyButton ?? (
          <button
            className={control}
            // On a machine that keeps none yet, too: the way on when the first key is lost (zerod sets a first one at once).
            disabled={!network || pending}
            onClick={askKey}
            title={
              network
                ? undefined
                : "Open this page in a browser that is in a machine of this account"
            }
            type="button"
          >
            New Secret Key
          </button>
        )}
      </Row>
    </Section>
  );
}

// A new password: the current one asked too, unless the user signed in with a passkey or a backup code.
function PasswordDialog({
  strongIn,
  sensitive,
  changed,
  onClose,
}: {
  strongIn: boolean;
  sensitive: ReturnType<typeof useSensitive>;
  changed: () => void;
  onClose: () => void;
}) {
  const { run } = sensitive;
  const change = useCallback(
    (f: Record<string, string>) =>
      run(
        () =>
          changePassword(
            f.newPassword,
            strongIn ? undefined : f.currentPassword
          ),
        changed
      ),
    [run, strongIn, changed]
  );
  return (
    <FormDialog
      action="Change password"
      detail="Every other session is signed out then."
      fields={
        strongIn
          ? [
              [
                "newPassword",
                "New password, 12 characters or more",
                "new-password",
              ],
            ]
          : [
              ["currentPassword", "Current password", "current-password"],
              [
                "newPassword",
                "New password, 12 characters or more",
                "new-password",
              ],
            ]
      }
      onClose={onClose}
      run={change}
      title={strongIn ? "Set a new password" : "Change password"}
    />
  );
}

// A change with fields: closes on submit, and the page says how it went (or asks who it is, then runs it again).
function FormDialog({
  title,
  detail,
  action,
  fields,
  run,
  onClose,
}: {
  title: string;
  detail: string;
  action: string;
  fields: [name: string, label: string, complete: string][];
  run: (values: Record<string, string>) => void;
  onClose: () => void;
}) {
  // What had focus as this opened (the row's button): read before the first field takes it (autoFocus), which the
  // dialog would otherwise take for the opener, and lose focus to the page on closing.
  const opener = useRef(
    typeof document === "undefined"
      ? null
      : (document.activeElement as HTMLElement | null)
  );
  const openChange = useCallback(
    (open: boolean) => !open && onClose(),
    [onClose]
  );
  const submit = useCallback(
    (e: FormEvent<HTMLFormElement>) => {
      e.preventDefault();
      const form = new FormData(e.currentTarget);
      run(
        Object.fromEntries(
          fields.map(([name]) => [name, String(form.get(name))])
        )
      );
      onClose();
    },
    [run, fields, onClose]
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent
        className="w-[min(400px,calc(100vw-2rem))]"
        finalFocus={opener}
      >
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <div className="flex flex-col gap-1.5">
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription>{detail}</DialogDescription>
          </div>
          {fields.map(([name, label, complete], i) => (
            <input
              aria-label={label}
              autoComplete={complete}
              autoFocus={i === 0}
              className={field}
              key={name}
              minLength={complete === "new-password" ? 12 : undefined}
              name={name}
              placeholder={label}
              required
              type={complete === "email" ? "email" : "password"}
            />
          ))}
          <div className="flex justify-end gap-2">
            <DialogClose className={button} type="button">
              Cancel
            </DialogClose>
            <button className={primary} type="submit">
              {action}
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// While a passkey is made: the browser or the password manager asks in a window of its own, which Zero can't draw
// in. This says what goes on under it, and Cancel stops the browser's ask.
function Adding({ cancel }: { cancel: () => void }) {
  const openChange = useCallback(
    (open: boolean) => !open && cancel(),
    [cancel]
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent className="w-[min(360px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="flex items-center gap-2">
            <Icon
              className="text-muted size-4 shrink-0 animate-spin"
              name="loader"
            />
            Adding a passkey
          </DialogTitle>
          <DialogDescription>
            Finish in your browser or your password manager.
          </DialogDescription>
        </div>
        <div className="flex justify-end">
          <DialogClose className={button}>Cancel</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// Who it is, again: the server takes a sensitive change only from a sign-in under 10 minutes old, and once the account
// has a passkey, only from a passkey or backup-code sign-in for the strong ones.
// `cancelled`: given up, not answered (a change shown at once is read again).
function Again({
  email,
  mode,
  passkey,
  retry,
  onClose,
  cancelled,
}: {
  email: string;
  mode: "any" | "strong";
  passkey: boolean;
  retry: () => void;
  onClose: () => void;
  cancelled?: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = useCallback(
    (work: Promise<unknown>) => {
      setBusy(true);
      setError(null);
      return work.then(
        () => {
          onClose();
          return retry();
        },
        (e: Error) => {
          setError(e.message);
          return setBusy(false);
        }
      );
    },
    [onClose, retry]
  );
  const strong = mode === "strong";
  const openChange = useCallback(
    (open: boolean) => {
      if (!(open || busy)) {
        onClose();
        cancelled?.();
      }
    },
    [busy, onClose, cancelled]
  );
  const submit = useCallback(
    (e: FormEvent<HTMLFormElement>) => {
      e.preventDefault();
      run(signIn(email, String(new FormData(e.currentTarget).get("password"))));
    },
    [email, run]
  );
  const withPasskey = useCallback(() => run(signInWithPasskey()), [run]);
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent className="w-[min(400px,calc(100vw-2rem))]">
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <div className="flex flex-col gap-1.5">
            <DialogTitle>Confirm it's you</DialogTitle>
            <DialogDescription>
              {strong
                ? "Your account has a passkey: confirm with it. Lost it? Sign out, then sign in with your backup code."
                : "You signed in more than 10 minutes ago. Sign in again to do this."}
            </DialogDescription>
          </div>
          {!strong && (
            <>
              <input
                autoComplete="username"
                hidden
                name="email"
                readOnly
                type="email"
                value={email}
              />
              <input
                aria-label="Password"
                autoComplete="current-password"
                autoFocus
                className={field}
                name="password"
                placeholder="Password"
                required
                type="password"
              />
            </>
          )}
          <Alert said={error} />
          <div className="flex justify-end gap-2">
            <DialogClose className={button} disabled={busy} type="button">
              Cancel
            </DialogClose>
            {strong || passkey ? (
              <button
                className={strong ? primary : button}
                disabled={busy}
                onClick={withPasskey}
                type="button"
              >
                Use a passkey
              </button>
            ) : null}
            {!strong && (
              <button className={primary} disabled={busy} type="submit">
                Continue
              </button>
            )}
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// In a file of its own for New task, which the first load carries; kept here for the pages that import them from here.
