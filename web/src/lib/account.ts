// The Zero account, where the page is served with an account server (apps/account at /api/auth: console.withzero.dev).
// zerod's own loopback page and a console without one have none: `accountServed` says which. A website account
// (accounts-plan.md, section 0): e-mail and password, passkeys, a backup code; the server asks for a fresh sign-in for
// sensitive changes. The Mac is asked only to attach itself (accountStatement) and to keep the Secret Key
// (accountSecretKey). The password goes to the account server only; the Secret Key only to the machines it opens.

import {
  assertionBody,
  prfExtensions,
  prfOutput,
  registrationBody,
  unwrap,
  wrap,
  wrapKey,
} from "./passkey-wrap";
import { endorsement, symbolsOf } from "./secret-key";
import type { Device } from "./settings";
import { forgetShown } from "./shown";
import { zero } from "./zero";

const TS_NET = /\.ts\.net$/u;
const ZERO_LOCALHOST_LOCALHOST =
  /^(?<host>zero\.localhost|127\.0\.0\.1|localhost|\[::1\])$/u;
const CONSOLE_WITHZERO_DEV = /^console\.withzero\.dev$/u;
const TRAILING_PERIOD = /\.?$/u;
const THIS_MAC_MACHINE_IS =
  /^This (?<machine>Mac|machine) is in another Zero account/u;

const API = "/api/auth";

export interface Machine {
  mac: string;
  /** Its name as its zerod said at attach (a label, not signed); left out by one that didn't. */
  name?: string;
  noise: string;
  relay: string;
  signing: string;
}
export interface Session {
  session: { createdAt?: string; expiresAt: string; method?: string | null };
  user: { id: string; email: string };
}
export interface Passkey {
  backedUp: boolean;
  createdAt: string;
  credentialID?: string;
  deviceType: string;
  id: string;
}

let served: Promise<boolean> | null = null;

/** Whether this page has an account server beside it: /api/auth/ok answers JSON there, the page's HTML elsewhere. */
export function accountServed(): Promise<boolean> {
  served ??= fetch(`${API}/ok`, { credentials: "same-origin" })
    .then(
      async (r) =>
        r.ok &&
        (r.headers.get("content-type") ?? "").includes("json") &&
        (await r.json()).ok === true
    )
    .catch(() => false)
    // A no is asked again next time: a weak connection's failure isn't the answer for good.
    .then((ok) => {
      served = ok ? served : null;
      return ok;
    });
  return served;
}

/** The Pair screen for a page with no pairing: zerod's own page takes its code; a console leads to the account,
 *  Join when signed in, Sign in when not (a phone there has no terminal for zerod's command), even while its account
 *  server doesn't answer; elsewhere with no account server, the pair link alone. */
export const pairScreen = (
  hostname: string,
  account: { served: boolean; email?: string }
) => {
  // zerod's own page, on this Mac or served on the tailnet (Settings › Devices › Tailscale): a code pairs it.
  if (ZERO_LOCALHOST_LOCALHOST.test(hostname) || TS_NET.test(hostname)) {
    return "code";
  }
  if (account.email) {
    return "join";
  }
  return account.served || CONSOLE_WITHZERO_DEV.test(hostname)
    ? "signIn"
    : "link";
};

/** The server's no, in the page's words, with its code: SESSION_NOT_FRESH and PASSKEY_NEEDED ask who it is again. */
export class AccountError extends Error {
  readonly code?: string;
  constructor(message: string, code?: string) {
    super(message);
    this.code = code;
  }
}

/** Codes that a sign-in again fixes: any for the first, only a passkey or backup code for the second. */
export const again = (e: unknown): "any" | "strong" | null => {
  if (!(e instanceof AccountError)) {
    return null;
  }
  if (e.code === "SESSION_NOT_FRESH") {
    return "any";
  }
  return e.code === "PASSKEY_NEEDED" ? "strong" : null;
};

async function api<T>(
  path: string,
  init: { body?: unknown; headers?: Record<string, string> } = {}
): Promise<T> {
  const response = await fetch(`${API}${path}`, {
    method: init.body === undefined ? "GET" : "POST",
    credentials: "same-origin",
    headers: {
      ...(init.body === undefined
        ? {}
        : { "content-type": "application/json" }),
      ...init.headers,
    },
    body: init.body === undefined ? undefined : JSON.stringify(init.body),
  }).catch(() => {
    // Offline, or the server down: the browser's own words ("Failed to fetch", "Load failed") say nothing to do.
    throw new AccountError(
      "Zero couldn't reach the account server: check this device's connection, then try again."
    );
  });
  const body = await response.json().catch(() => null);
  if (!response.ok) {
    throw new AccountError(
      words(response.status, body?.message, body?.code),
      body?.code
    );
  }
  return body as T;
}

// The server's refusals, in the page's words.
function words(status: number, said?: string, code?: string) {
  if (code === "SESSION_NOT_FRESH") {
    return "Sign in again first: you signed in more than 10 minutes ago.";
  }
  if (code === "PASSKEY_NEEDED") {
    return "Sign in with your passkey or backup code first.";
  }
  if (code === "EMAIL_NOT_VERIFIED") {
    return "Confirm your e-mail first: open the link we sent you.";
  }
  if (status === 429) {
    return "Too many tries. Wait a minute, then try again.";
  }
  if (status === 503) {
    return "The account server isn't set up yet.";
  }
  if (
    code === "INVALID_EMAIL_OR_PASSWORD" ||
    said === "Invalid email or password"
  ) {
    return "That e-mail and password don't match an account.";
  }
  if (code === "INVALID_PASSWORD") {
    return "That isn't your current password.";
  }
  if (code === "PASSWORD_NEEDED") {
    return "That isn't the password you signed up with.";
  }
  if (code === "INVALID_TOKEN" || code === "TOKEN_EXPIRED") {
    return "That link has expired or was used. Ask for a new one.";
  }
  // One account per Mac on each account server (its device table): zerod's Allow doesn't change that.
  if (said === "that machine is on an account already") {
    return "This machine is in another Zero account already.";
  }
  if (said?.toLowerCase().includes("password too short")) {
    return "Use 12 characters or more for the password.";
  }
  return said
    ? `${said.replace(TRAILING_PERIOD, ".")}`
    : `The account server said no (${status}).`;
}

// A call to the Mac this page talks to: any paired browser makes it as the Mac's own page does, at once (zerod's one
// level).
const mac = <T>(op: string, fields: Record<string, unknown>) =>
  zero.call(op, fields) as Promise<T>;

/** An attach refused because this machine is in another account: by zerod (its words, "This Mac is…"), or by the
 * server (the page's, "This machine is…"). */
export const otherAccount = (said: string) => THIS_MAC_MACHINE_IS.test(said);

const address = (email: string) => email.trim().toLowerCase();

export const session = () => api<Session | null>("/get-session");

/** Sign-up: the same answer for a new and a taken e-mail, and no session until the link in the mail is opened. */
export const signUp = (email: string, password: string) =>
  api("/sign-up/email", {
    body: {
      email: address(email),
      password,
      name: "",
      callbackURL: "/account",
    },
  });
/** The confirm link again: the same answer whether or not the e-mail has an account. */
export const sendAgain = (email: string) =>
  api("/send-verification-email", {
    body: { email: address(email), callbackURL: "/account" },
  });
/** A confirm link's token (from /account#verify=…): with the sign-up's password, verifies the e-mail and signs in; with
 *  none, confirms an e-mail change. */
export const confirmEmail = (token: string, password?: string) =>
  api(`/verify-email?${new URLSearchParams({ token })}`, {
    headers: password ? { "x-zero-password": password } : {},
  });
/** Whether a confirm link is an e-mail change's (it needs no password). The token is read, not trusted: the server checks it. */
export function changingEmail(token: string) {
  try {
    return Boolean(
      JSON.parse(
        atob(
          (token.split(".")[1] ?? "").replace(/-/gu, "+").replace(/_/gu, "/")
        )
      ).updateTo
    );
  } catch {
    return false;
  }
}

export const signIn = (email: string, password: string) =>
  forget(api("/sign-in/email", { body: { email: address(email), password } }));
// What the page showed goes with the account (lib/shown.ts).
export const signOut = () => {
  forgetShown();
  return forget(api("/sign-out", { body: {} }));
};
export const machines = () => api<Machine[]>("/zero/devices");
export const passkeys = () => api<Passkey[]>("/passkey/list-user-passkeys");

/** A reset link by e-mail: the same answer whether or not the e-mail has an account, or a passkey. */
export const askReset = (email: string) =>
  api("/zero/reset/request", { body: { email: address(email) } });
/** A reset link's token (from /account#reset=…) and the new password: every session is signed out. */
export const resetPassword = (token: string, newPassword: string) =>
  api("/reset-password", { body: { token, newPassword } });

/** One sign-in with the e-mail and the backup code: answers the next code, to show once. */
export const backupSignIn = (email: string, code: string) =>
  forget(
    api<{ code: string }>("/zero/backup/sign-in", {
      body: { email: address(email), code: code.trim() },
    })
  );
export const newBackupCode = () =>
  api<{ code: string }>("/zero/backup/new", { body: {} });

/** A new password: with the current one, or with none after a passkey or backup-code sign-in. */
export const changePassword = (
  newPassword: string,
  currentPassword?: string
) =>
  currentPassword === undefined
    ? api("/zero/password", { body: { newPassword } })
    : api("/change-password", { body: { currentPassword, newPassword } });
/** A link to the current address first, then one to the new. */
export const changeEmail = (newEmail: string) =>
  api("/change-email", {
    body: { newEmail: address(newEmail), callbackURL: "/account" },
  });
export const deleteAccount = () => api("/delete-user", { body: {} });
/** Removed: the machines whose Secret Key it kept (their signing keys), each to get a New Secret Key, as the keys it
 *  opened before stay opened. Removing the passkey this page signed in with drops its wrap key too. */
export async function removePasskey(passkey: Passkey) {
  const { hadKeysFor } = await api<{ hadKeysFor?: string[] }>(
    "/passkey/delete-passkey",
    { body: { id: passkey.id } }
  );
  if (unlock && unlock.credentialId === passkey.credentialID) {
    unlock = null;
  }
  return hadKeysFor ?? [];
}

/** This Mac, attached to the signed-in account: its statement over the e-mail and the server's challenge.
 *  `first` when the account had no machine: the Secret Key is made then, for this Mac's network (its signing key). */
export async function attachThisMac(
  email: string,
  // Another linked Mac's devices-row key: zerod forwards the statement to it (peerAccount).
  device?: string
): Promise<{ first: boolean; network: string }> {
  const { challenge } = await api<{ challenge: string }>(
    `/zero/challenge?${new URLSearchParams({ path: "/zero/devices/attach" })}`
  );
  const statement = await mac<Machine & { signature: string }>(
    "accountStatement",
    {
      origin: location.origin,
      email: address(email),
      challenge,
      ...(device && { device }),
    }
  );
  const { first } = await api<{ first: boolean }>("/zero/devices/attach", {
    body: { ...statement, challenge },
  });
  return { first, network: statement.signing };
}

/** The linked Macs zerod lists that the account hasn't got as they are now: their devices-row keys (their Noise keys).
 *  By key, not Mac id: one listed under a key it no longer has (its zerod made again) signs with a new key too, which
 *  the account doesn't know (lease.rs NOT_IN_ACCOUNT). One with no Mac id has no relay to attach by. */
export const unattached = (
  rows: Pick<Device, "kind" | "mac" | "key">[],
  listed: Machine[]
) =>
  rows
    .filter(
      (r) => r.kind === "mac" && r.mac && !listed.some((m) => m.noise === r.key)
    )
    .map((r) => r.key);

// Why a page load attached no linked Mac, or which one failed: in the console, so the next miss says where it stopped.
const notAttached = (why: string, ...more: unknown[]) =>
  console.info("zero: linked Macs not attached:", why, ...more);

/** Every linked Mac attached too, once this one is: one account for the whole mesh, so any machine lets a browser in.
 *  Never fails: a Mac not attached now is attached the next time. */
export async function attachLinked(email: string) {
  try {
    const [rows, listed] = await Promise.all([
      zero.call("devices") as Promise<Device[] | undefined>,
      machines(),
    ]);
    const keys = unattached(rows ?? [], listed);
    if (!keys.length) {
      const macs = (rows ?? []).filter((r) => r.kind === "mac");
      notAttached("none left to attach", {
        linked: macs.map((r) => ({ name: r.name, mac: r.mac ?? null })),
        listed: listed.map((m) => m.mac),
      });
    }
    // Each with its own challenge; one refused (another account's) leaves the others.
    await Promise.all(
      keys.map((key) =>
        attachThisMac(email, key).catch((error: Error) =>
          notAttached("one refused", key, error.message)
        )
      )
    );
  } catch (error) {
    // The list unread: attached on the next visit.
    notAttached("the lists unread", (error as Error).message);
  }
}

/** The account to attach the linked Macs to on a page load: the one signed in, when this Mac is in it already (a Mac
 *  attached before attachLinked existed, or a machine linked since); else none, never another account's Macs. */
export const meshAccount = (signedIn?: string | null, kept?: string | null) =>
  signedIn && kept && address(signedIn) === address(kept)
    ? address(signedIn)
    : null;

/** Once a page load (zero-root's useAttachLinked): the linked Macs the account hasn't got attached. Never fails. */
export async function attachOnLoad() {
  try {
    if (!(await accountServed())) {
      return notAttached("no account server beside this page");
    }
    const [who, kept] = await Promise.all([session(), keptHere()]);
    const email = meshAccount(who?.user.email, kept?.email);
    if (email) {
      return await attachLinked(email);
    }
    if (!who) {
      return notAttached("not signed in");
    }
    if (!kept) {
      return notAttached("this Mac didn't say its account (accountKept)");
    }
    notAttached(
      kept.email
        ? "this Mac is in another account than the one signed in"
        : "this Mac is in no account"
    );
  } catch (error) {
    // No session or no answer: the next load tries again.
    notAttached("no answer", (error as Error).message);
  }
}

/** The Secret Key, its public half and its endorsement, kept by this Mac for `email`'s account (accountSecretKey). */
export async function keepSecretKey(
  symbols: string,
  network: string,
  email: string
) {
  const { op, ...fields } = await secretKeyLine(symbols, network, email);
  await mac(op, fields);
}

/** accountSecretKey's line: the pair, and the key's symbols, which zerod keeps only if they open that admit key. So a
 *  passkey signed in later on a browser already in reads it back (accountKey) and seals it, with nothing typed. */
export const secretKeyLine = async (
  symbols: string,
  network: string,
  email: string
) => ({
  op: "accountSecretKey",
  ...(await endorsement(symbols, network)),
  email,
  secretKey: symbols,
});

/** What the Mac this page talks to keeps for the account (accountKept): its id, the e-mail kept, and whether it keeps a
 *  Secret Key. `mac` null before it has a relay; the whole null from a zerod without the op. `name`: the machine's
 *  name (tunnel.rs mac_name), from a zerod that says it. */
export interface Kept {
  email: string | null;
  mac: string | null;
  name?: string | null;
  secretKey: boolean;
}
export const keptHere = () =>
  zero.call("accountKept", {}).then(
    (k) => k as Kept,
    () => null
  );

/** A sign-in older than the account server's 10 minutes for a fresh one (zero.ts FRESH): "Confirm it's you" first. */
export const stale = (who: Session, now = Date.now()) =>
  !!who.session.createdAt &&
  now - Date.parse(who.session.createdAt) > 10 * 60 * 1000;

/** This Mac's row: by its Mac id (the relay pairing's, else its own `accountKept`), else the account's only machine. */
export const thisMachine = (
  listed: Machine[] | undefined,
  id: string | null | undefined
) => {
  if (id) {
    return listed?.find((m) => m.mac === id);
  }
  return listed?.length === 1 ? listed[0] : undefined;
};

/** What this browser has and lacks on the way from sign-up to a first task, a line each in words: signed in, a machine
 *  in the account, the Secret Key, this browser joined. `paired`: with a machine at all (null: not known yet);
 *  `mine`: that machine is in the account; `keeps`: whether it keeps a Secret Key (null: it doesn't say). */
export interface Standing {
  detail: string;
  name: string;
  ok: boolean;
}
interface At {
  email: string;
  keeps: boolean | null;
  /** The link to the paired machine is up (Add to account needs it). */
  linked: boolean;
  machines: number;
  mine: boolean;
  paired: boolean | null;
}
/** With no machine in the account, the next step: Where you are and Machines both say it, from here alone. */
export const noMachine = (at: Pick<At, "paired" | "linked">) => {
  if (!at.paired) {
    return "Pair this browser with your machine first, then add it under Machines: your Secret Key is made and shown then.";
  }
  return at.linked
    ? "This browser is paired with a machine: add it under Machines."
    : "This browser is paired with a machine that isn't connected now: add it under Machines once it is.";
};
const machinesDetail = (at: At) => {
  if (at.machines > 0) {
    return at.machines === 1 ? "1 machine" : `${at.machines} machines`;
  }
  return `None yet. ${noMachine(at)}`;
};
const secretKeyDetail = (at: At) => {
  if (at.machines === 0) {
    return "Not made yet. It is made and shown once, when you add your first machine.";
  }
  return at.mine && at.keeps === false
    ? "This machine keeps none yet: set yours on it under Machines, or make a new one."
    : "Made when your first machine was added, and shown once. Zero keeps no copy.";
};
const browserDetail = (at: At) => {
  if (at.mine) {
    return "Joined to a machine of your account: it opens that machine's tasks.";
  }
  if (at.paired) {
    return "Paired with a machine that is not in your account yet.";
  }
  return at.machines > 0
    ? "Not joined to a machine yet: choose Join on a machine, with your Secret Key or by asking on a machine."
    : "Paired with no machine yet.";
};
export function standing(at: At): Standing[] {
  const some = at.machines > 0;
  return [
    { name: "Signed in", ok: true, detail: at.email },
    {
      name: "A machine in your account",
      ok: some,
      detail: machinesDetail(at),
    },
    {
      name: "Secret Key",
      ok: some && !(at.mine && at.keeps === false),
      detail: secretKeyDetail(at),
    },
    {
      name: "This browser",
      ok: at.mine,
      detail: browserDetail(at),
    },
  ];
}

// Read when called: the prerender has no PublicKeyCredential.
const Credential = () =>
  PublicKeyCredential as unknown as {
    parseCreationOptionsFromJSON: (
      o: unknown
    ) => PublicKeyCredentialCreationOptions;
    parseRequestOptionsFromJSON: (
      o: unknown
    ) => PublicKeyCredentialRequestOptions;
  };

/** A passkey or a security key (the browser asks which). The account's first answers its first backup code. PRF is
 *  asked for so the passkey can keep Secret Keys; the body posted carries no extension results (passkey-wrap.ts). */
export async function addPasskey(
  signal?: AbortSignal
): Promise<{ backupCode?: string }> {
  const options = Credential().parseCreationOptionsFromJSON(
    await api("/passkey/generate-register-options")
  );
  options.extensions = { ...options.extensions, ...(await prfExtensions()) };
  // Closed or refused in the browser's or the password manager's own window: said in the page's words.
  const credential = (await navigator.credentials
    .create({ publicKey: options, signal })
    .catch((e: Error) => {
      throw e.name === "NotAllowedError" || e.name === "AbortError"
        ? new Error("No passkey was made.")
        : e;
    })) as PublicKeyCredential | null;
  if (!credential) {
    throw new Error("No passkey was made.");
  }
  return api("/passkey/verify-registration", {
    body: { response: registrationBody(credential) },
  });
}

// The passkey sign-in's wrap key and this passkey's sealed Secret Keys by machine (design-passkey-join.md): in this
// page's memory only, never stored, so a reload, a sign-out or another sign-in ends it.
interface Unlock {
  credentialId: string;
  key: CryptoKey;
  userId: string;
  wraps: Record<string, string>;
}
let unlock: Unlock | null = null;
const forget = <T>(signedIn: Promise<T>) =>
  signedIn.finally(() => {
    unlock = null;
  });

/** A passkey sign-in. With PRF, its wrap key stays in this page's memory, with the Secret Keys it sealed. */
export async function signInWithPasskey() {
  unlock = null;
  const options = Credential().parseRequestOptionsFromJSON(
    await api("/passkey/generate-authenticate-options")
  );
  options.extensions = { ...options.extensions, ...(await prfExtensions()) };
  const credential = (await navigator.credentials.get({
    publicKey: options,
  })) as PublicKeyCredential | null;
  if (!credential) {
    throw new Error("No passkey was used.");
  }
  const prf = prfOutput(credential);
  const answer = await api<{
    user?: { id: string };
    wraps?: Record<string, string>;
  }>("/passkey/verify-authentication", {
    body: { response: assertionBody(credential) },
  });
  if (prf && answer.user) {
    unlock = {
      credentialId: credential.id,
      key: await wrapKey(prf),
      userId: answer.user.id,
      wraps: answer.wraps ?? {},
    };
    await sealHere();
  }
}

/** The account's machines the signed-in passkey keeps no Secret Key for. */
export const unsealed = (listed: Machine[], wraps: Record<string, string>) =>
  listed.filter((m) => !wraps[m.signing]);

/** On a browser already in: the account's one Secret Key (every linked machine keeps the same), read from the machine
 *  its link reaches (accountKey, Work and over) and sealed with this passkey for every machine it keeps none for. So the
 *  next browser this passkey signs in on joins any of them with nothing typed. The key is only passed to keepKey: never
 *  shown, kept or logged here. Never fails: sealing only spares typing the key later. */
async function sealHere() {
  if (zero.state.status !== "ready" || !unlock) {
    return;
  }
  try {
    const left = unsealed(await machines(), unlock.wraps);
    if (!left.length) {
      return;
    }
    const { secretKey } = (await zero.call("accountKey", {})) as {
      secretKey: string | null;
    };
    const symbols = secretKey && symbolsOf(`Z1${secretKey}`);
    if (symbols) {
      await Promise.all(left.map((m) => keepKey(symbols, m.signing)));
    }
  } catch {
    // Not sealed: the key is typed once on the next browser instead.
  }
}

const placeOf = (u: Unlock, signing: string) => ({
  credentialId: u.credentialId,
  signing,
  userId: u.userId,
});

/** Whether this page holds a passkey's wrap key (a passkey sign-in with PRF, this page's life). */
export const unlocked = () => !!unlock;

/** Whether the signed-in passkey keeps a Secret Key for that machine: then Join uses it, with no key typed. */
export const passkeyKeeps = (signing: string) => !!unlock?.wraps[signing];

/** What the page says once a removed passkey had kept Secret Keys: the machines (as their rows name them) to give a
 *  New Secret Key, as removing it doesn't take back the keys it opened. Null when it kept none. */
export function removedNotice(had: string[], listed: Machine[]): string | null {
  const names = had.map((signing) => {
    const m = listed.find((l) => l.signing === signing);
    return m?.name ?? m?.mac.slice(0, 8) ?? "a machine";
  });
  if (!names.length) {
    return null;
  }
  const list = new Intl.ListFormat("en", { type: "conjunction" }).format(names);
  return `That passkey kept the Secret Key of ${list}. Removing it doesn't take those keys back: choose New Secret Key on ${names.length === 1 ? "that machine" : "each of them"}.`;
}

/** The Secret Key the signed-in passkey keeps for that machine, as `Z1` and its symbols, or null: none kept, no wrap
 *  key, or a blob that doesn't open for it (moved or changed: the page then asks for the key as before). */
export async function keptKey(signing: string): Promise<string | null> {
  const u = unlock;
  const blob = u?.wraps[signing];
  if (!(u && blob)) {
    return null;
  }
  const symbols = await unwrap(u.key, blob, placeOf(u, signing));
  return symbols && symbolsOf(`Z1${symbols}`) ? `Z1${symbols}` : null;
}

/** A machine's Secret Key, accepted by it, kept sealed with the signed-in passkey (replacing the one kept before).
 *  Nothing without a wrap key; a sign-in over 10 minutes old, or by another passkey, drops it: the next passkey
 *  sign-in keeps the key once it is typed again. Never fails: keeping it only spares typing it later. */
export async function keepKey(symbols: string, signing: string) {
  const u = unlock;
  if (!u) {
    return;
  }
  try {
    const blob = await wrap(u.key, symbols, placeOf(u, signing));
    await api("/zero/wrap", {
      body: { blob, credentialID: u.credentialId, signing },
    });
    u.wraps[signing] = blob;
  } catch (e) {
    if (again(e)) {
      unlock = null;
    }
  }
}

/** The machine's kept Secret Keys dropped: the signed-in passkey's only (`mine`, one the machine refused), or every
 *  passkey's (a new Secret Key on it). Never fails: a blob left is refused by the machine, then dropped. */
export async function dropKeys(signing: string, mine = false) {
  const u = unlock;
  if (u) {
    delete u.wraps[signing];
  }
  if (mine && !u) {
    return;
  }
  await api("/zero/wrap/drop", {
    body: mine && u ? { credentialID: u.credentialId, signing } : { signing },
  }).catch(() => null);
}

/** A new Secret Key on a machine: every passkey's old one for it dropped, then the new one kept with this passkey. */
export async function rekeep(symbols: string, signing: string) {
  await dropKeys(signing);
  await keepKey(symbols, signing);
}

/** This build's id, for the line that says whose code the page is (set by apps/console/build.sh). */
export const BUILD: string | undefined = import.meta.env.VITE_ZERO_BUILD;

// The link to the machine dropped while a step waited for its Allow: zerod withdraws the Allow then, so nothing
// changed on the machine; said in words that say so. Any other error as it is.
const DROPPED = /^(?:Zero closed the connection|Not connected to Zero)\b/u;
const DROPPED_WORDS =
  "The link to your machine dropped while it waited. Nothing changed: try again.";
export const linkWords = (message: string) =>
  DROPPED.test(message) ? DROPPED_WORDS : message;
/** Whether an error line is the link's drop (zerod's words or linkWords'): it goes once the link is back. */
export const droppedLink = (message: string) =>
  message === DROPPED_WORDS || DROPPED.test(message);

/** Whether this Mac's row in the account needs its name sent again: listed with none, and the Mac has one (Macs
 *  attached before names were kept). Done once, silently: the account server updates the row of a Mac already in it. */
export const needsName = (
  row: { name?: string } | undefined,
  name: string | null | undefined
) => !!row && !row.name && !!name;
