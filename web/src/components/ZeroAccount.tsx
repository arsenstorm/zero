import { Link } from "@tanstack/react-router";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  accountServed,
  addPasskey,
  BUILD,
  keepSecretKey,
  type Machine,
  machines,
  notAllowed,
  otherAccount,
  type Passkey,
  passkeys,
  removePasskey,
  type Session,
  session,
  signIn,
  signInWithPasskey,
  signOut,
  signUp,
  STALE,
  type Hold,
} from "../lib/account";
import { pairing } from "../lib/remote-link";
import { makeSecretKey, symbolsOf } from "../lib/secret-key";
import { useZero } from "../lib/zero";
import "./emergency-kit.css";
import { primary } from "./Later";
import { button, Confirm, Frame, field, ghost, Row, Section } from "./Settings";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";
import { Icon } from "./ui/icon";
import { Skeleton } from "./ui/skeleton";

// Settings › Zero account (build-dev/web/accounts-plan.md): only where the page has an account server beside it.
// Sign-up names this Mac as the account's first machine; the Secret Key is made here, shown once, and never sent.

export const accountPage = { to: "/settings/account", title: "Zero account", icon: "key" } as const;

/** Whether this page has an account server: undefined until known. */
export function useAccountServed() {
  const [served, setServed] = useState<boolean>();
  useEffect(() => void accountServed().then(setServed), []);
  return served;
}

// What the user accepted (DIRECTION.md, decision 1): said plainly wherever the key is shown or typed.
function Statement() {
  return (
    <p className="text-[13px] text-pretty text-muted md:text-xs">
      This page's code can read your Secret Key while it shows it or you type it. This page is build{" "}
      <span className="font-mono text-ink">{BUILD}</span>.
    </p>
  );
}

// A step the Mac may hold for the user's Allow there (through the relay, 5 minutes). Waiting, a line takes the step's
// buttons' place at their height; a refusal or the time running out is said there too, calmly, with Try again.
type Held = { waiting: true; cancel?: () => void } | { said: string; again: () => void; dismiss: () => void };

function useAllow() {
  const [held, setHeld] = useState<Held | null>(null);
  // From the click to the answer: no other step the Mac signs starts meanwhile, so none supersedes a keep.
  const [pending, setPending] = useState(false);
  const turn = useRef(0);
  /** `then` runs only while the page still waits on this step; errors other than the Mac's no go to `fail`; Cancel
   *  calls `cancelled`. */
  function run<T>(work: (hold: Hold) => Promise<T>, then: (result: T) => void, fail: (said: string) => void, cancelled?: () => void) {
    const mine = ++turn.current;
    const current = () => turn.current === mine;
    const stop = new AbortController();
    const cancel = () => (stop.abort(), (turn.current += 1), setHeld(null), setPending(false), cancelled?.());
    setHeld(null);
    setPending(true);
    const waiting = (cancellable: boolean) => current() && setHeld({ waiting: true, cancel: cancellable ? cancel : undefined });
    const answered = () => current() && setHeld(null);
    work({ waiting, answered, signal: stop.signal }).then(
      (result) => current() && (setHeld(null), setPending(false), then(result)),
      (e: Error) => {
        if (!current()) return;
        setPending(false);
        const said = notAllowed(e.message);
        if (said) return setHeld({ said, again: () => run(work, then, fail, cancelled), dismiss: () => setHeld(null) });
        setHeld(null);
        fail(e.message);
      },
    );
  }
  return { held, pending, run };
}

function AllowLine({ held }: { held: Held }) {
  return (
    <div role="status" className="flex h-9 min-w-0 items-center gap-2 text-sm text-muted max-md:w-full max-md:justify-between md:h-8">
      <span className="min-w-0 truncate">{"waiting" in held ? "Allow this in Zero on the Mac itself." : held.said}</span>
      {"waiting" in held
        ? held.cancel && (
            <button type="button" onClick={held.cancel} className={ghost}>
              Cancel
            </button>
          )
        : (
            <span className="flex shrink-0">
              <button type="button" onClick={held.again} className={ghost}>
                Try again
              </button>
              <button type="button" onClick={held.dismiss} aria-label="Dismiss" className={ghost}>
                <Icon name="xmark" className="size-4" />
              </button>
            </span>
          )}
    </div>
  );
}

const out = { kind: "out" } as const;
type Step =
  | { kind: "out" }
  | { kind: "key"; key: string; email: string; after: "passkey" | "in" }
  | { kind: "passkey"; email: string }
  | { kind: "in"; who: Session };

export function ZeroAccount() {
  const served = useAccountServed();
  const [step, setStep] = useState<Step | null>(null);
  const [error, setError] = useState<string | null>(null);
  const refresh = () =>
    session().then(
      (who) => setStep(who ? { kind: "in", who } : { kind: "out" }),
      (e: Error) => setError(e.message),
    );
  useEffect(() => {
    if (served) refresh();
  }, [served]);
  if (served === false)
    return (
      <Frame title={accountPage.title}>
        <p className="text-sm text-muted">This page has no account server: open Zero's console to sign up.</p>
      </Frame>
    );
  return (
    <Frame title={accountPage.title} error={error}>
      {/* Until the session is known, Skullet draws the sign-up form's shape, so the page doesn't jump when it lands. */}
      <Skeleton data={step ?? (error ? out : null)} sample={out} label="Loading your account">
        {(step) => (
          <div className="flex flex-col gap-8">
            {step.kind === "out" && <SignedOut done={(key, email) => (setError(null), setStep({ kind: "key", key, email, after: "passkey" }))} signedIn={refresh} />}
            {step.kind === "key" && (
              <ShowKey secretKey={step.key} email={step.email} done={() => (step.after === "in" ? refresh() : setStep({ kind: "passkey", email: step.email }))} />
            )}
            {step.kind === "passkey" && <OfferPasskey email={step.email} done={refresh} />}
            {step.kind === "in" && (
              <SignedIn who={step.who} out={() => setStep({ kind: "out" })} newKey={(key) => setStep({ kind: "key", key, email: step.who.user.email, after: "in" })} />
            )}
          </div>
        )}
      </Skeleton>
    </Frame>
  );
}

// Sign up (this Mac signs the account's first machine) or sign in, with a password or a passkey.
function SignedOut({ done, signedIn }: { done: (key: string, email: string) => void; signedIn: () => void }) {
  const ready = useZero((s) => s.status) === "ready";
  const [mode, setMode] = useState<"up" | "in">("up");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Signed up, its key not yet kept by the Mac: a retry keeps that key, never signs up again.
  const [made, setMade] = useState<{ email: string; network: string; key: string } | null>(null);
  const allow = useAllow();
  const run = (work: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    work().catch((e: Error) => (setError(e.message), setBusy(false)));
  };
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = new FormData(e.currentTarget);
    const [email, password] = [String(form.get("email")), String(form.get("password"))];
    if (mode === "in") return run(async () => (await signIn(email, password), signedIn()));
    setBusy(true);
    setError(null);
    // Across Try again too: the account is made once.
    let account = made;
    allow.run(
      async (hold) => {
        // Kept only after the account exists: keeping replaces the Mac's pair, so a refused sign-up mustn't touch it.
        account ??= { email: email.trim().toLowerCase(), network: (await signUp(email, password, hold)).network, key: makeSecretKey() };
        setMade(account);
        // The Mac keeps the key's public half now, so the key the user saves already admits them (accounts-1b.md, op 3).
        await keepSecretKey(symbolsOf(account.key)!, account.network, account.email, hold);
        return account;
      },
      (account) => done(account.key, account.email),
      (said) => {
        setBusy(false);
        if (!otherAccount(said)) return setError(said);
        setError("This Mac is in another Zero account. Sign in to that account instead.");
        setMode("in");
      },
      () => setBusy(false),
    );
  }
  return (
    <form onSubmit={submit} className="flex max-w-sm flex-col gap-3">
      <p className="text-sm text-pretty text-muted">
        {mode === "up"
          ? "One account for your machines: this Mac signs it up, and every change to how you sign in."
          : "Sign in to see your machines and passkeys."}
      </p>
      <input name="email" type="email" required readOnly={!!made} autoComplete="username" placeholder="E-mail" aria-label="E-mail" className={field} />
      <input
        name="password"
        type="password"
        required
        minLength={mode === "up" ? 12 : undefined}
        autoComplete={mode === "up" ? "new-password" : "current-password"}
        placeholder={mode === "up" ? "Password, 12 characters or more" : "Password"}
        aria-label="Password"
        className={field}
      />
      {error && (
        <p role="alert" className="text-sm text-red">
          {error}
        </p>
      )}
      {allow.held ? (
        <AllowLine held={allow.held} />
      ) : (
      <div className="flex flex-wrap items-center gap-2">
        {mode === "in" && (
          <button type="button" disabled={busy} onClick={() => run(async () => (await signInWithPasskey(), signedIn()))} className={`${primary} flex items-center gap-1.5`}>
            <Icon name="key" className="size-4" />
            Use a passkey
          </button>
        )}
        <button type="submit" disabled={busy || !ready} title={ready ? undefined : "Waiting for zero-beta"} className={mode === "in" ? button : primary}>
          {mode === "up" ? "Sign up" : "Sign in"}
        </button>
        <button type="button" disabled={busy || !!made} onClick={() => (setMode(mode === "up" ? "in" : "up"), setError(null))} className={`${ghost} ml-auto`}>
          {mode === "up" ? "I have an account" : "Make an account"}
        </button>
      </div>
      )}
    </form>
  );
}

// The Secret Key, once: save or print the Emergency Kit (made here, never sent), or copy the key (to a password
// manager). "I kept it" waits for one of the three: each is a way to keep it, and none asks the user to type.
function ShowKey({ secretKey, email, done }: { secretKey: string; email: string; done: () => void }) {
  const [kept, setKept] = useState(false);
  const [copied, setCopied] = useState(false);
  const kit = [
    "Zero Emergency Kit",
    "",
    `Account: ${email}`,
    `Console: ${location.origin}`,
    `Secret Key: ${secretKey}`,
    "Password: ____________________ (write it here, or keep it in your password manager)",
    "",
    "A new machine joins your Zero account with your password and this Secret Key.",
    "Zero keeps no copy of the Secret Key and can't show it again. Keep this page where only you can reach it.",
  ].join("\n");
  function save() {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([kit], { type: "text/plain" }));
    link.download = "Zero Emergency Kit.txt";
    link.click();
    setKept(true);
    // Later, not at once: Safari can drop a download whose address is revoked straight after the click.
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
  }
  return (
    <div className="flex max-w-lg flex-col gap-4">
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[15px] font-semibold">Your Secret Key</h2>
        <p className="text-sm text-pretty text-muted">
          Keep it with your password: a new machine joins your account with both. Zero shows it only now and keeps no copy.
        </p>
      </div>
      <output aria-label="Secret Key" onCopy={() => setKept(true)} className="rounded-xl border border-stroke px-4 py-3 font-mono text-[17px] tracking-wide break-words select-all">
        {secretKey}
      </output>
      <div className="flex flex-wrap gap-2">
        {/* First: most keep it in a password manager. The icon turns to a check, so the row doesn't shift. */}
        <button type="button" onClick={() => navigator.clipboard.writeText(secretKey).then(() => (setKept(true), setCopied(true)))} className={ghost}>
          <Icon name={copied ? "check" : "copy"} className="size-4" />
          Copy
        </button>
        <button type="button" onClick={save} className={ghost}>
          Save Emergency Kit
        </button>
        <button type="button" onClick={() => (window.print(), setKept(true))} className={ghost}>
          Print
        </button>
      </div>
      <div>
        <button type="button" disabled={!kept} title={kept ? undefined : "Save, print or copy it first"} onClick={done} className={primary}>
          I kept it
        </button>
      </div>
      <Statement />
      {createPortal(
        <pre id="emergency-kit" className="hidden">
          {kit}
        </pre>,
        document.body,
      )}
    </div>
  );
}

// After the key: a passkey or a security key, so a password isn't the only way in.
function OfferPasskey({ email, done }: { email: string; done: () => void }) {
  const [adding, setAdding] = useState<AbortController | null>(null);
  const busy = !!adding;
  const [error, setError] = useState<string | null>(null);
  // A sign-up left open over 10 minutes: as on the signed-in page, it asks who it is, then adds it.
  const [stale, setStale] = useState(false);
  function add() {
    const stop = new AbortController();
    setAdding(stop);
    setError(null);
    addPasskey(stop.signal).then(done, (e: Error) => stop.signal.aborted || (setAdding(null), e.message === STALE ? setStale(true) : setError(e.message)));
  }
  return (
    <div className="flex max-w-lg flex-col gap-4">
      {adding && <Adding cancel={() => (adding.abort(), setAdding(null))} />}
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[15px] font-semibold">Add a passkey or a security key</h2>
        <p className="text-sm text-pretty text-muted">Sign in with your fingerprint, your face or a key on your keyring. This Mac signs it in.</p>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <button
          type="button"
          disabled={busy}
          onClick={add}
          className={primary}
        >
          Add passkey or security key
        </button>
        <button type="button" disabled={busy} onClick={done} className={button}>
          Not now
        </button>
      </div>
      {stale && <Again email={email} passkey={false} onClose={() => setStale(false)} done={() => (setStale(false), add())} />}
    </div>
  );
}

const sampleLists: { machines: Machine[]; keys: Passkey[] } = {
  machines: [{ signing: "sample", noise: "", mac: "00000000", relay: "https://relay.example" }],
  keys: [{ id: "sample", deviceType: "multiDevice", createdAt: "2026-01-01", backedUp: true }],
};

function SignedIn({ who, out, newKey }: { who: Session; out: () => void; newKey: (key: string) => void }) {
  const [listed, setListed] = useState<{ machines: Machine[]; keys: Passkey[] } | null>(null);
  const [mac, setMac] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [removing, setRemoving] = useState<Passkey | null>(null);
  const [renewing, setRenewing] = useState(false);
  // What waits on the Mac: a passkey's id, or "key" for a new Secret Key.
  const [acting, setActing] = useState<string | null>(null);
  const allow = useAllow();
  const held = (what: string) => (acting === what && allow.held ? <AllowLine held={allow.held} /> : null);
  const load = () =>
    Promise.all([machines(), passkeys()]).then(
      ([m, keys]) => setListed({ machines: m, keys }),
      (e: Error) => setError(e.message),
    );
  useEffect(() => {
    load();
    // This Mac is the one this browser is paired with through the relay; over the loopback page every row is a Mac.
    pairing.get().then((p) => setMac(p?.mac ?? null));
  }, []);
  // A sign-in older than 10 minutes can't add a passkey: the page asks who it is, then adds it.
  const [stale, setStale] = useState(false);
  // From the click to the server's answer: Zero's own dialog says what goes on, under the browser's or the manager's.
  const [adding, setAdding] = useState<AbortController | null>(null);
  function add() {
    const stop = new AbortController();
    setAdding(stop);
    setError(null);
    addPasskey(stop.signal)
      .then(load, (e: Error) => stop.signal.aborted || (e.message === STALE ? setStale(true) : setError(e.message)))
      .finally(() => setAdding((now) => (now === stop ? null : now)));
  }
  // The network E names: this Mac's signing key, from its row (the relay pairing's mac), or the account's only machine.
  // A wrong guess is safe: zero-beta checks E under its own key and refuses.
  const network = listed && (listed.machines.find((m) => m.mac === mac) ?? (listed.machines.length === 1 ? listed.machines[0] : null))?.signing;
  function renew() {
    const key = makeSecretKey();
    setActing("key");
    setError(null);
    allow.run((hold) => keepSecretKey(symbolsOf(key)!, network!, who.user.email, hold), () => newKey(key), setError);
  }
  function remove(id: string) {
    setActing(id);
    setError(null);
    allow.run((hold) => removePasskey(id, who.user.email, hold), load, setError);
  }
  return (
    <>
      {error && (
        <p role="alert" className="text-sm text-red">
          {error}
        </p>
      )}
      <Section title="Account">
        <Row title={who.user.email} detail="Signed in">
          <button type="button" onClick={() => signOut().then(out, (e: Error) => setError(e.message))} className={button}>
            Sign out
          </button>
        </Row>
        <Row title="Secret Key" detail="A new machine joins with it and your password.">
          {held("key") ?? (
            <button
              type="button"
              disabled={!network || allow.pending}
              title={network ? undefined : "Open this page through the relay pairing of a Mac in this account"}
              onClick={() => setRenewing(true)}
              className={button}
            >
              New Secret Key…
            </button>
          )}
        </Row>
      </Section>
      {/* Until both lists land, Skullet draws one row of each. */}
      <Skeleton data={listed ?? (error ? { machines: [], keys: [] } : null)} sample={sampleLists} label="Loading machines and passkeys">
        {(listed) => (
          <div className="flex flex-col gap-8">
            <Section title="Machines">
              {listed.machines.map((m) => (
                <Row key={m.signing} title={m.mac === mac ? "This Mac" : "A Mac"} detail={`${m.mac.slice(0, 8)} · ${new URL(m.relay).host}`} />
              ))}
            </Section>
            <Section
              title="Passkeys and security keys"
              accessory={
                <button type="button" disabled={allow.pending} onClick={add} className={ghost}>
                  <Icon name="plus" className="size-4" />
                  Add…
                </button>
              }
            >
              {listed.keys.map((k) => (
                <Row key={k.id} title={k.deviceType === "multiDevice" ? "Passkey" : "Security key"} detail={`Added ${new Date(k.createdAt).toLocaleDateString()}`}>
                  {held(k.id) ?? (
                    <button type="button" disabled={allow.pending} onClick={() => setRemoving(k)} aria-label="Remove" className={ghost}>
                      <Icon name="trash" className="size-4" />
                    </button>
                  )}
                </Row>
              ))}
              {!listed.keys.length && <Row title="None yet" detail="Your password and this Mac are the only way in." />}
            </Section>
          </div>
        )}
      </Skeleton>
      <Statement />
      {adding && <Adding cancel={() => (adding.abort(), setAdding(null))} />}
      {stale && <Again email={who.user.email} passkey={!!listed?.keys.length} onClose={() => setStale(false)} done={() => (setStale(false), add())} />}
      {removing && (
        <Confirm
          title="Remove this key?"
          detail="It can't sign in to your Zero account any more. This Mac signs the change."
          action="Remove"
          onClose={() => setRemoving(null)}
          run={async () => remove(removing.id)}
        />
      )}
      {renewing && (
        <Confirm
          title="Make a new Secret Key?"
          detail="Machines already in your account stay in. The old key stops working for new ones."
          action="Make new key"
          onClose={() => setRenewing(false)}
          run={async () => renew()}
        />
      )}
    </>
  );
}

// While a passkey is made: the browser or the password manager asks in a window of its own, which Zero can't draw
// in. This says what goes on under it, and Cancel stops the browser's ask.
function Adding({ cancel }: { cancel: () => void }) {
  return (
    <Dialog open onOpenChange={(open) => !open && cancel()}>
      <DialogContent className="w-[min(360px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="flex items-center gap-2">
            <Icon name="loader" className="size-4 shrink-0 animate-spin text-muted" />
            Adding a passkey
          </DialogTitle>
          <DialogDescription>Finish in your browser or your password manager. This Mac then signs it in.</DialogDescription>
        </div>
        <div className="flex justify-end">
          <DialogClose className={button}>Cancel</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// Who it is, again: the account server takes a new passkey only from a sign-in under 10 minutes old.
function Again({ email, passkey, onClose, done }: { email: string; passkey: boolean; onClose: () => void; done: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = (work: Promise<unknown>) => (setBusy(true), setError(null), work.then(done, (e: Error) => (setError(e.message), setBusy(false))));
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent className="w-[min(400px,calc(100vw-2rem))]">
        <form onSubmit={(e) => (e.preventDefault(), run(signIn(email, String(new FormData(e.currentTarget).get("password")))))} className="flex flex-col gap-4">
          <div className="flex flex-col gap-1.5">
            <DialogTitle>Confirm it's you</DialogTitle>
            <DialogDescription>You signed in more than 10 minutes ago. Sign in again to add a passkey.</DialogDescription>
          </div>
          <input type="email" name="email" value={email} readOnly hidden autoComplete="username" />
          <input name="password" type="password" required autoFocus autoComplete="current-password" placeholder="Password" aria-label="Password" className={field} />
          {error && (
            <p role="alert" className="text-sm text-red">
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <DialogClose type="button" disabled={busy} className={button}>
              Cancel
            </DialogClose>
            {passkey && (
              <button type="button" disabled={busy} onClick={() => run(signInWithPasskey())} className={button}>
                Use a passkey
              </button>
            )}
            <button type="submit" disabled={busy} className={primary}>
              Continue
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// New task's pointer while this page has an account server and no one is signed in.
const later = "zero.accountCard";

export function AccountCard() {
  const served = useAccountServed();
  // After NoAccount: an agent signed in comes first, so the two cards never stack.
  const agent = useZero((s) => s.accounts?.signins.some((x) => !x.pending));
  const [out, setOut] = useState(false);
  const [hidden, setHidden] = useState(() => localStorage.getItem(later) === "hidden");
  useEffect(() => {
    if (served && !hidden) session().then((who) => setOut(!who), () => {});
  }, [served, hidden]);
  if (!out || !agent || hidden) return null;
  return (
    <div className="flex items-center gap-3 rounded-[14px] border border-menu-stroke bg-menu py-2.5 pr-2.5 pl-4 text-menu-text shadow-float">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-[15px] font-medium text-menu-hot md:text-[13px]">A Zero account</span>
        <span className="text-[13px] text-muted text-pretty md:text-xs">Your machines in one account, signed in from any browser.</span>
      </div>
      <button type="button" onClick={() => (localStorage.setItem(later, "hidden"), setHidden(true))} className={`${ghost} shrink-0`}>
        Not now
      </button>
      <Link to={accountPage.to} className={`${primary} flex shrink-0 items-center`}>
        Sign up
      </Link>
    </div>
  );
}
