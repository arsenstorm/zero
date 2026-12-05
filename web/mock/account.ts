// The Mac's side of the Zero account (build-dev/web/accounts-1b.md), as zerod answers it through the relay: a real
// Ed25519 key, so the real account server (apps/account under wrangler dev) takes what the mock signs. Kept only in
// memory. As zerod's account.rs (one level): every paired browser's step is done at once, as the Mac's page's.

import { fields, fromBase64, message, toBase64 } from "../src/lib/signing";

const HTTPS_CONSOLE_WITHZERO_DEV = /^https:\/\/console\.withzero\.dev$/u;
const HTTP_LOCALHOST_ZERO_LOCALHOST =
  /^http:\/\/(?<host>localhost|127\.0\.0\.1|zero\.localhost):\d{1,5}$/u;
const HEX_64 = /^[0-9a-f]{64}$/u;
const EMAIL = /^[^\s@]+@[^\s@]+$/u;

type Json = Record<string, unknown>;

const keys = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, [
  "sign",
  "verify",
])) as CryptoKeyPair;
const signing = toBase64(
  new Uint8Array(await crypto.subtle.exportKey("raw", keys.publicKey))
);
const noise = toBase64(crypto.getRandomValues(new Uint8Array(32)));
const mac = [...crypto.getRandomValues(new Uint8Array(16))]
  .map((b) => b.toString(16).padStart(2, "0"))
  .join("");
const relay = "wss://relay.withzero.dev";

/** What the Mac keeps of the Secret Key: its admit key's public half and E. */
const kept: {
  admit?: string;
  endorsement?: string;
  email?: string;
  secretKey?: string;
} = {};
/** The notices the ops posted (zerod shows them in its inbox). */
const notices: string[] = [];

function origin(r: Json) {
  const o = String(r.origin ?? "");
  if (
    HTTPS_CONSOLE_WITHZERO_DEV.test(o) ||
    HTTP_LOCALHOST_ZERO_LOCALHOST.test(o)
  ) {
    return o;
  }
  throw new Error("accountStatement isn't open for that origin");
}

const hex64 = (v: unknown, what: string) => {
  if (typeof v !== "string" || !HEX_64.test(v)) {
    throw new Error(`${what} isn't 64 hex`);
  }
  return v;
};

async function sign(context: string, scope: Uint8Array, values: string[]) {
  return toBase64(
    new Uint8Array(
      await crypto.subtle.sign(
        { name: "Ed25519" },
        keys.privateKey,
        message(context, scope, fields(values))
      )
    )
  );
}

const scopeOf = async (o: string) =>
  new Uint8Array(
    await crypto.subtle.digest("SHA-256", new TextEncoder().encode(o))
  );

/** Mock only (server.ts mockAccount): this machine's row in an account, and what it keeps, set outright. */
export const thisMachine = { signing, noise, relay, mac, name: "MacBook Pro" };
export function keep(email: string | null, secretKey: boolean) {
  kept.email = email ?? undefined;
  kept.admit = secretKey ? "set-by-mockAccount" : undefined;
  kept.endorsement = undefined;
}

interface Socket {
  send: (text: string) => void;
}
export const accountOps: Record<
  string,
  (ws: Socket, r: Json) => Promise<unknown>
> = {
  accountStatement: async (_ws, r) => {
    const o = origin(r);
    const email = String(r.email ?? "").toLowerCase();
    if (!EMAIL.test(email) || email.length > 254) {
      throw new Error("that isn't an e-mail");
    }
    const challenge = hex64(r.challenge, "the challenge");
    const signature = await sign("zero account device", await scopeOf(o), [
      email,
      challenge,
      signing,
      noise,
      relay,
      mac,
    ]);
    // As account.rs: the Mac's name beside the statement, a label it doesn't sign.
    return { ...thisMachine, challenge, signature };
  },
  accountSecretKey: async (_ws, r) => {
    const email = String(r.email ?? "");
    if (!email) {
      throw new Error("accountSecretKey needs the account's e-mail");
    }
    const admit = String(r.admit ?? "");
    const endorsement = String(r.endorsement ?? "");
    const key = await crypto.subtle
      .importKey("raw", fromBase64(admit), { name: "Ed25519" }, false, [
        "verify",
      ])
      .catch(() => null);
    const signed = message(
      "zero secret key",
      fromBase64(signing),
      fields([admit])
    );
    if (
      !(
        key &&
        (await crypto.subtle
          .verify({ name: "Ed25519" }, key, fromBase64(endorsement), signed)
          .catch(() => false))
      )
    ) {
      throw new Error("That Secret Key isn't endorsed for this Mac");
    }
    // The key itself too, when the page hands it (zerod checks it opens the admit key; the mock trusts the page).
    const secretKey = r.secretKey ? String(r.secretKey) : undefined;
    // The very pair kept already (after a join by the key): its key kept, nothing to allow, no notice.
    if (
      kept.admit === admit &&
      kept.endorsement === endorsement &&
      kept.email === email
    ) {
      kept.secretKey = secretKey ?? kept.secretKey;
      return null;
    }
    Object.assign(kept, { admit, endorsement, email, secretKey });
    notices.push(
      "A new Secret Key was set for this Mac. The one before it no longer admits anyone."
    );
    return null;
  },
  // As account.rs: this Mac's id, the e-mail kept, and whether it keeps a Secret Key (none until a page sets one).
  accountKept: async () => ({
    mac,
    name: thisMachine.name,
    email: kept.email ?? null,
    secretKey: !!kept.admit,
  }),
  // As account.rs: the key kept, to a browser in at Work (a passkey signed in there seals it).
  accountKey: async () => ({ secretKey: kept.secretKey ?? null }),
  // Mock only, for the checks: the user's answer on the Mac to the oldest open Allow ("allow", "refuse" or "expire").
};
