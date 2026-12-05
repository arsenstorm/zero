// The Mac's side of the Zero account (build-dev/web/accounts-1b.md), as zerod answers it through the relay: a real
// Ed25519 key, so the real account server (apps/account under wrangler dev) takes what the mock signs. Kept only in
// memory. As zerod's account.rs, attaching a Mac kept in another account and replacing the Secret Key wait for the
// user's Allow on the Mac: here the checks answer it with the mock-only op accountAllow (zerod asks in its own inbox).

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

// The Allows open on the Mac, oldest first, each answered by accountAllow in zerod's words.
const open: { what: string; answer: (choice: string) => void }[] = [];
const What = (what: string) => what[0].toUpperCase() + what.slice(1);
let allows = 0;
// As account.rs `allowed`: the Allow is an inbox ask (approve, on this machine) sent before the op waits, to the asking
// connection too (zerod sends it to every subscribed one), and sent again as it ends. Refused or run out, in
// PROTOCOL.md's words: "<What>: not allowed on this Mac", "<What>: no one allowed it on this Mac within 5 minutes".
const allowed = (ws: Socket, what: string) =>
  new Promise<void>((yes, no) => {
    allows += 1;
    const ask = {
      id: `account-allow-${allows}`,
      kind: "approve",
      title: `Allow ${what}?`,
      body: "A browser, through the relay, asks this Mac to sign for the Zero account. Answer it in Zero's page on its own machine.",
      options: ["Allow", "Don't allow"],
      state: "waiting",
      output: "",
      onThisMachine: true,
      agent: { name: "Zero" },
      createdAt: new Date().toISOString(),
      expiresAt: new Date(Date.now() + 300_000).toISOString(),
    };
    const tell = (state: string) =>
      ws.send(JSON.stringify({ event: "ask", ask: { ...ask, state } }));
    tell("waiting");
    open.push({
      what,
      answer: (choice) => {
        let state = "declined";
        if (choice === "allow") {
          state = "answered";
        } else if (choice === "expire") {
          state = "expired";
        }
        tell(state);
        if (choice === "allow") {
          return yes();
        }
        no(
          new Error(
            `${What(what)}: ${choice === "expire" ? "no one allowed it on this Mac within 5 minutes" : "not allowed on this Mac"}`
          )
        );
      },
    });
  });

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
// The oldest Allow open, answered (accountAllow; the inbox's choose on it).
export function allow(answer: string) {
  const ask = open.shift();
  if (!ask) {
    return Promise.reject(new Error("No Allow is open"));
  }
  ask.answer(answer);
  return Promise.resolve(ask.what);
}
export const accountOps: Record<
  string,
  (ws: Socket, r: Json) => Promise<unknown>
> = {
  accountStatement: async (ws, r) => {
    const o = origin(r);
    const email = String(r.email ?? "").toLowerCase();
    if (!EMAIL.test(email) || email.length > 254) {
      throw new Error("that isn't an e-mail");
    }
    const challenge = hex64(r.challenge, "the challenge");
    // One account per Mac: attaching it to another only with the user's Allow.
    if (kept.email && kept.email !== email) {
      await allowed(ws, "this Mac is in another Zero account");
    }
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
  accountSecretKey: async (ws, r) => {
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
    // Set once at once; a new one replaces a way in, so only with the user's Allow.
    if (kept.admit) {
      await allowed(ws, "a new Secret Key");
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
  accountAllow: (_ws, r) => allow(String(r.answer)),
};
