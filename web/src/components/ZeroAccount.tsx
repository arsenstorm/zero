import { Link } from "@tanstack/react-router";
import { type FormEvent, useEffect, useState } from "react";
import { createPortal } from "react-dom";
import {
  accountServed,
  addPasskey,
  BUILD,
  keepSecretKey,
  type Machine,
  machines,
  type Passkey,
  passkeys,
  removePasskey,
  type Session,
  session,
  signIn,
  signInWithPasskey,
  signOut,
  signUp,
} from "../lib/account";
import { pairing } from "../lib/remote-link";
import { lastGroup, makeSecretKey, symbolsOf } from "../lib/secret-key";
import { useZero } from "../lib/zero";
import "./emergency-kit.css";
import { primary } from "./Later";
import { button, Confirm, Frame, field, ghost, Row, Section } from "./Settings";
import { Icon } from "./ui/icon";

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

type Step = { kind: "out" } | { kind: "key"; key: string; email: string } | { kind: "passkey" } | { kind: "in"; who: Session };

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
      {step?.kind === "out" && <SignedOut done={(key, email) => (setError(null), setStep({ kind: "key", key, email }))} signedIn={refresh} />}
      {step?.kind === "key" && <ShowKey secretKey={step.key} email={step.email} done={() => setStep({ kind: "passkey" })} />}
      {step?.kind === "passkey" && <OfferPasskey done={refresh} />}
      {step?.kind === "in" && <SignedIn who={step.who} out={() => setStep({ kind: "out" })} />}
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
  const run = (work: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    work().catch((e: Error) => (setError(e.message), setBusy(false)));
  };
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = new FormData(e.currentTarget);
    const [email, password] = [String(form.get("email")), String(form.get("password"))];
    run(async () => {
      if (mode === "in") return void (await signIn(email, password), signedIn());
      // Kept only after the account exists: keeping replaces the Mac's pair, so a refused sign-up mustn't touch it.
      const account = made ?? { email: email.trim().toLowerCase(), network: (await signUp(email, password)).network, key: makeSecretKey() };
      setMade(account);
      // The Mac keeps the key's public half now, so the key the user saves already admits them (accounts-1b.md, op 3).
      await keepSecretKey(symbolsOf(account.key)!, account.network);
      done(account.key, account.email);
    });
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
      <div className="flex flex-wrap items-center gap-2">
        <button type="submit" disabled={busy || !ready} title={ready ? undefined : "Waiting for zero-beta"} className={primary}>
          {mode === "up" ? "Sign up" : "Sign in"}
        </button>
        {mode === "in" && (
          <button type="button" disabled={busy} onClick={() => run(async () => (await signInWithPasskey(), signedIn()))} className={ghost}>
            <Icon name="key" className="size-4" />
            Use a passkey
          </button>
        )}
        <button type="button" disabled={busy || !!made} onClick={() => (setMode(mode === "up" ? "in" : "up"), setError(null))} className={`${ghost} ml-auto`}>
          {mode === "up" ? "I have an account" : "Make an account"}
        </button>
      </div>
    </form>
  );
}

// The Secret Key, once: save or print the Emergency Kit (made here, never sent), then type its last group back.
function ShowKey({ secretKey, email, done }: { secretKey: string; email: string; done: () => void }) {
  const [typed, setTyped] = useState("");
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
      <output aria-label="Secret Key" className="rounded-xl border border-stroke px-4 py-3 font-mono text-[17px] tracking-wide break-all select-all">
        {secretKey}
      </output>
      <div className="flex gap-2">
        <button type="button" onClick={save} className={ghost}>
          Save Emergency Kit
        </button>
        <button type="button" onClick={() => window.print()} className={ghost}>
          Print
        </button>
      </div>
      <label className="flex flex-col gap-1.5 text-sm">
        To show you kept it, type its last group.
        <input value={typed} onChange={(e) => setTyped(e.target.value)} autoComplete="off" spellCheck={false} aria-label="Last group" className={`${field} max-w-40 font-mono uppercase`} />
      </label>
      <div>
        <button type="button" disabled={typed.trim().toUpperCase() !== lastGroup(secretKey)} onClick={done} className={primary}>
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
function OfferPasskey({ done }: { done: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="flex max-w-lg flex-col gap-4">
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
          onClick={() => (setBusy(true), addPasskey().then(done, (e: Error) => (setError(e.message), setBusy(false))))}
          className={primary}
        >
          Add passkey or security key
        </button>
        <button type="button" disabled={busy} onClick={done} className={button}>
          Not now
        </button>
      </div>
    </div>
  );
}

function SignedIn({ who, out }: { who: Session; out: () => void }) {
  const [listed, setListed] = useState<{ machines: Machine[]; keys: Passkey[] } | null>(null);
  const [mac, setMac] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [removing, setRemoving] = useState<Passkey | null>(null);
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
  const add = () => addPasskey().then(load, (e: Error) => setError(e.message));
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
      </Section>
      <Section title="Machines">
        {listed?.machines.map((m) => (
          <Row key={m.signing} title={m.mac === mac ? "This Mac" : "A Mac"} detail={`${m.mac.slice(0, 8)} · ${new URL(m.relay).host}`} />
        ))}
      </Section>
      <Section
        title="Passkeys and security keys"
        accessory={
          <button type="button" onClick={add} className={ghost}>
            <Icon name="plus" className="size-4" />
            Add…
          </button>
        }
      >
        {listed?.keys.map((k) => (
          <Row key={k.id} title={k.deviceType === "multiDevice" ? "Passkey" : "Security key"} detail={`Added ${new Date(k.createdAt).toLocaleDateString()}`}>
            <button type="button" onClick={() => setRemoving(k)} aria-label="Remove" className={ghost}>
              <Icon name="trash" className="size-4" />
            </button>
          </Row>
        ))}
        {listed && !listed.keys.length && <Row title="None yet" detail="Your password and this Mac are the only way in." />}
      </Section>
      <Statement />
      {removing && (
        <Confirm
          title="Remove this key?"
          detail="It can't sign in to your Zero account any more. This Mac signs the change."
          action="Remove"
          onClose={() => setRemoving(null)}
          run={() => removePasskey(removing.id).then(load)}
        />
      )}
    </>
  );
}

// New task's pointer while this page has an account server and no one is signed in.
export function AccountCard() {
  const served = useAccountServed();
  const [out, setOut] = useState(false);
  useEffect(() => {
    if (served) session().then((who) => setOut(!who), () => {});
  }, [served]);
  if (!out) return null;
  return (
    <div className="flex items-center gap-3 rounded-[14px] border border-menu-stroke bg-menu py-2.5 pr-2.5 pl-4 text-menu-text shadow-float">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-[15px] font-medium text-menu-hot md:text-[13px]">A Zero account</span>
        <span className="text-[13px] text-muted text-pretty md:text-xs">Your machines in one account, signed in from any browser.</span>
      </div>
      <Link to={accountPage.to} className={`${primary} flex shrink-0 items-center`}>
        Sign up
      </Link>
    </div>
  );
}
