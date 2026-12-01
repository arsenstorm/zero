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

// The server's refusals, in the page's words.
function words(status: number, said?: string) {
  if (status === 429) return "Too many tries. Wait a minute, then try again.";
  if (status === 503) return "The account server isn't set up yet.";
  if (said === "Invalid email or password") return "That e-mail and password don't match an account.";
  if (said?.startsWith("User already exists")) return "There's an account with that e-mail already. Sign in instead.";
  if (said?.toLowerCase().includes("password too short")) return "Use 12 characters or more for the password.";
  return said ? `${said.replace(/\.?$/, ".")}` : `The account server said no (${status}).`;
}

const challenge = (path: string, email?: string) =>
  api<{ challenge: string }>(`/zero/challenge?${new URLSearchParams({ path, ...(email ? { email } : {}) })}`).then((r) => r.challenge);

/** This Mac's signature on a change (signAccountChange), as the X-Zero-Signature header. */
async function signedBy(path: string, values: string[], email?: string): Promise<Record<string, string>> {
  const fresh = await challenge(path, email);
  const signature = await zero.call("signAccountChange", { origin: location.origin, path, challenge: fresh, digest: await digest(fresh, values) });
  return { "x-zero-signature": JSON.stringify(signature) };
}

export const session = () => api<Session | null>("/get-session");

/** Sign-up with this Mac as the account's first machine. Its signing key comes back: the network the Secret Key endorses. */
export async function signUp(email: string, password: string): Promise<{ network: string }> {
  const address = email.trim().toLowerCase();
  const fresh = await challenge("/sign-up/email", address);
  const statement = (await zero.call("accountStatement", { origin: location.origin, email: address, challenge: fresh })) as Machine & { signature: string };
  await api("/sign-up/email", { body: { email: address, password, name: "" }, headers: { "x-zero-machine": JSON.stringify(statement) } });
  return { network: statement.signing };
}

export const signIn = (email: string, password: string) => api("/sign-in/email", { body: { email: email.trim().toLowerCase(), password } });
export const signOut = () => api("/sign-out", { body: {} });
export const machines = () => api<Machine[]>("/zero/devices");
export const passkeys = () => api<Passkey[]>("/passkey/list-user-passkeys");

/** The Secret Key's public half and its endorsement, kept by this Mac (accountSecretKey). The key itself stays here. */
export async function keepSecretKey(symbols: string, network: string) {
  await zero.call("accountSecretKey", await endorsement(symbols, network));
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
export async function addPasskey() {
  const options = await api("/passkey/generate-register-options");
  const credential = (await navigator.credentials.create({ publicKey: Credential().parseCreationOptionsFromJSON(options) })) as JsonCredential | null;
  if (!credential) throw new Error("No passkey was made.");
  const response = credential.toJSON() as { id: string; response: { attestationObject: string } };
  const headers = await signedBy("/passkey/verify-registration", [response.id, response.response.attestationObject]);
  await api("/passkey/verify-registration", { body: { response }, headers });
}

export async function removePasskey(id: string) {
  await api("/passkey/delete-passkey", { body: { id }, headers: await signedBy("/passkey/delete-passkey", [id]) });
}

export async function signInWithPasskey() {
  const options = await api("/passkey/generate-authenticate-options");
  const credential = (await navigator.credentials.get({ publicKey: Credential().parseRequestOptionsFromJSON(options) })) as JsonCredential | null;
  if (!credential) throw new Error("No passkey was used.");
  await api("/passkey/verify-authentication", { body: { response: credential.toJSON() } });
}

/** This build's id, for the line that says whose code the page is (set by apps/console/build.sh). */
export const BUILD: string = import.meta.env.VITE_ZERO_BUILD ?? "a development build";
