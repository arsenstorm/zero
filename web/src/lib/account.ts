// The Zero account, where the page is served with an account server (apps/account at /api/auth: local.console now).
// zero-beta's own loopback page and a console without one have none: `accountServed` says which. Every change of a
// sign-in method is signed by this Mac first (accounts-1b.md): the page asks zero-beta, then sends the signature
// along. The password goes to the account server only; the Secret Key goes nowhere (secret-key.ts).

import { endorsement } from "./secret-key";
import { digest } from "./signing";
import { zero } from "./zero";

const API = "/api/auth";

export type Machine = { signing: string; noise: string; relay: string; mac: string };
export type Session = { user: { id: string; email: string }; session: { expiresAt: string } };
export type Passkey = { id: string; createdAt: string; deviceType: string; backedUp: boolean };

let served: Promise<boolean> | null = null;

/** Whether this page has an account server beside it: /api/auth/ok answers JSON there, the page's HTML elsewhere. */
export function accountServed(): Promise<boolean> {
  served ??= fetch(`${API}/ok`, { credentials: "same-origin" })
    .then(async (r) => r.ok && (r.headers.get("content-type") ?? "").includes("json") && (await r.json()).ok === true)
    .catch(() => false);
  return served;
}

async function api<T>(path: string, init: { body?: unknown; headers?: Record<string, string> } = {}): Promise<T> {
  const response = await fetch(`${API}${path}`, {
    method: init.body === undefined ? "GET" : "POST",
    credentials: "same-origin",
    headers: { ...(init.body === undefined ? {} : { "content-type": "application/json" }), ...init.headers },
    body: init.body === undefined ? undefined : JSON.stringify(init.body),
  });
  const body = await response.json().catch(() => null);
  if (!response.ok) throw new Error(words(response.status, body?.message));
  return body as T;
}

/** The server's no to a new passkey from a sign-in older than 10 minutes (its freshAge): the page asks who it is again. */
export const STALE = "Sign in again first: you signed in more than 10 minutes ago.";

// The server's refusals, in the page's words.
function words(status: number, said?: string) {
  if (said === "Session is not fresh") return STALE;
  if (status === 429) return "Too many tries. Wait a minute, then try again.";
  if (status === 503) return "The account server isn't set up yet.";
  if (said === "Invalid email or password") return "That e-mail and password don't match an account.";
  if (said?.startsWith("User already exists")) return "There's an account with that e-mail already. Sign in instead.";
  // One account per Mac on each account server (its device table): zero-beta's Allow doesn't change that.
  if (said === "that machine is on an account already") return "This Mac is in another Zero account already.";
  if (said?.toLowerCase().includes("password too short")) return "Use 12 characters or more for the password.";
  return said ? `${said.replace(/\.?$/, ".")}` : `The account server said no (${status}).`;
}

/** A step the Mac may hold for the user's Allow: `waiting` is called once it does (`cancellable` when dropping it here
 *  leaves nothing behind), `answered` once the Mac answers, and once `signal` aborts, a cancellable step stops before
 *  anything reaches the account server. */
export type Hold = { waiting: (cancellable: boolean) => void; answered: () => void; signal: AbortSignal };

// A call that zero-beta may hold for the user's Allow on its own machine (5 minutes), through the relay. The Allow is
// an inbox ask (approve, on this machine) zero-beta sends before it waits, to this connection too: one new after the
// call went out is the sign it waits.
// ponytail: an Allow another browser opened at the same moment would show the line here too; a call id on the ask if
// that ever matters.
async function mac<T>(op: string, fields: Record<string, unknown>, hold?: Hold, cancellable = true): Promise<T> {
  const before = new Set(zero.state.asks.map((a) => a.id));
  const opened = () => zero.state.asks.some((a) => !before.has(a.id) && a.kind === "approve" && a.onThisMachine && a.state === "waiting");
  const unwatch = hold && zero.subscribe(() => opened() && (unwatch?.(), hold.waiting(cancellable)));
  try {
    const answer = (await zero.call(op, fields)) as T;
    hold?.answered();
    // A keep isn't dropped: the Mac kept it, so the page goes on to show the key.
    if (cancellable) hold?.signal.throwIfAborted();
    return answer;
  } finally {
    unwatch?.();
  }
}

/** zero-beta's words when the user didn't allow a step on the Mac, or no one did in time, in the page's: or null. */
export function notAllowed(said: string): string | null {
  if (otherAccount(said)) return null;
  if (said.endsWith(": no one allowed it on this Mac within 5 minutes")) return "No one allowed it on the Mac within 5 minutes.";
  if (said.endsWith(": not allowed on this Mac")) return "It wasn't allowed on the Mac.";
  return null;
}

/** A sign-up refused because this Mac is in another account: by zero-beta (not allowed there), or by the server. */
export const otherAccount = (said: string) => said.startsWith("This Mac is in another Zero account");

const challenge = (path: string, email?: string) =>
  api<{ challenge: string }>(`/zero/challenge?${new URLSearchParams({ path, ...(email ? { email } : {}) })}`).then((r) => r.challenge);

/** This Mac's signature on a change (signAccountChange), as the X-Zero-Signature header. `account` names it in the
 *  Mac's Allow (shown only, not signed). */
async function signedBy(path: string, values: string[], account?: string, hold?: Hold): Promise<Record<string, string>> {
  const fresh = await challenge(path);
  const asked = { origin: location.origin, path, challenge: fresh, digest: await digest(fresh, values), ...(account && { email: account }) };
  const signature = await mac("signAccountChange", asked, hold);
  return { "x-zero-signature": JSON.stringify(signature) };
}

export const session = () => api<Session | null>("/get-session");

/** Sign-up with this Mac as the account's first machine. Its signing key comes back: the network the Secret Key endorses. */
export async function signUp(email: string, password: string, hold?: Hold): Promise<{ network: string }> {
  const address = email.trim().toLowerCase();
  const fresh = await challenge("/sign-up/email", address);
  const statement = await mac<Machine & { signature: string }>("accountStatement", { origin: location.origin, email: address, challenge: fresh }, hold);
  await api("/sign-up/email", { body: { email: address, password, name: "" }, headers: { "x-zero-machine": JSON.stringify(statement) } });
  return { network: statement.signing };
}

export const signIn = (email: string, password: string) => api("/sign-in/email", { body: { email: email.trim().toLowerCase(), password } });
export const signOut = () => api("/sign-out", { body: {} });
export const machines = () => api<Machine[]>("/zero/devices");
export const passkeys = () => api<Passkey[]>("/passkey/list-user-passkeys");

/** The Secret Key's public half and its endorsement, kept by this Mac for `email`'s account (accountSecretKey). The
 *  key itself stays here. Replacing one waits for the Mac's Allow, and can't be dropped: the Mac may still keep it. */
export async function keepSecretKey(symbols: string, network: string, email: string, hold?: Hold) {
  await mac("accountSecretKey", { ...(await endorsement(symbols, network)), email }, hold, false);
}

// The browser's own WebAuthn JSON (Chrome 129, Firefox 119, Safari 18.4 and later): no library to keep up.
type JsonCredential = PublicKeyCredential & { toJSON(): { id: string; response: Record<string, unknown> } };
// Read when called: the prerender has no PublicKeyCredential.
const Credential = () =>
  PublicKeyCredential as unknown as {
  parseCreationOptionsFromJSON(o: unknown): PublicKeyCredentialCreationOptions;
  parseRequestOptionsFromJSON(o: unknown): PublicKeyCredentialRequestOptions;
};

/** A passkey or a security key (the browser asks which), signed in by this Mac. */
export async function addPasskey(signal?: AbortSignal) {
  const options = await api("/passkey/generate-register-options");
  // Closed or refused in the browser's or the password manager's own window: said in the page's words.
  const credential = (await navigator.credentials.create({ publicKey: Credential().parseCreationOptionsFromJSON(options), signal }).catch((e: Error) => {
    throw e.name === "NotAllowedError" || e.name === "AbortError" ? new Error("No passkey was made.") : e;
  })) as JsonCredential | null;
  if (!credential) throw new Error("No passkey was made.");
  const response = credential.toJSON() as { id: string; response: { attestationObject: string } };
  const headers = await signedBy("/passkey/verify-registration", [response.id, response.response.attestationObject]);
  await api("/passkey/verify-registration", { body: { response }, headers });
}

export async function removePasskey(id: string, account: string, hold?: Hold) {
  await api("/passkey/delete-passkey", { body: { id }, headers: await signedBy("/passkey/delete-passkey", [id], account, hold) });
}

export async function signInWithPasskey() {
  const options = await api("/passkey/generate-authenticate-options");
  const credential = (await navigator.credentials.get({ publicKey: Credential().parseRequestOptionsFromJSON(options) })) as JsonCredential | null;
  if (!credential) throw new Error("No passkey was used.");
  await api("/passkey/verify-authentication", { body: { response: credential.toJSON() } });
}

/** This build's id, for the line that says whose code the page is (set by apps/console/build.sh). */
export const BUILD: string = import.meta.env.VITE_ZERO_BUILD ?? "a development build";
