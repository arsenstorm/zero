// The Mac's side of the Zero account (build-dev/web/accounts-1b.md), as zero-beta answers it through the relay: a real
// Ed25519 key, so the real account server (apps/account under wrangler dev) takes what the mock signs. Kept only in
// memory. As zero-beta's account.rs, a step that gives a network or takes a way in away waits for the user's Allow on
// the Mac: here the checks answer it with the mock-only op accountAllow (zero-beta asks in its own inbox).

import { fields, fromBase64, message, toBase64 } from "../src/lib/signing";

type Json = Record<string, unknown>;

const keys = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
const signing = toBase64(new Uint8Array(await crypto.subtle.exportKey("raw", keys.publicKey)));
const noise = toBase64(crypto.getRandomValues(new Uint8Array(32)));
const mac = [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, "0")).join("");
const relay = "wss://beta-relay.withzero.dev";

// Each path and how zero-beta names it in the Allow and the notice.
const PATHS: Record<string, string> = {
  "/change-password": "a new password",
  "/change-email": "a new e-mail",
  "/delete-user": "deleting the account",
  "/passkey/verify-registration": "a new passkey",
  "/passkey/delete-passkey": "removing a passkey",
  "/zero/devices/add": "adding a machine",
  "/zero/devices/remove": "removing a machine",
  "/zero/replace-password": "replacing a lost password",
};
// Signed through the relay at once: neither gives a network nor takes a way in away.
const AT_ONCE = ["/passkey/verify-registration"];

// The Allows open on the Mac, oldest first, each answered by accountAllow in zero-beta's words.
const open: { what: string; answer: (choice: string) => void }[] = [];
const What = (what: string) => what[0].toUpperCase() + what.slice(1);
let allows = 0;
// As account.rs `allowed`: the Allow is an inbox ask (approve, on this machine) sent before the op waits, to the asking
// connection too (zero-beta sends it to every subscribed one), and sent again as it ends. Refused or run out, in
// PROTOCOL.md's words: "<What>: not allowed on this Mac", "<What>: no one allowed it on this Mac within 5 minutes".
const allowed = (ws: Socket, what: string) =>
  new Promise<void>((yes, no) => {
    const ask = {
      id: `account-allow-${++allows}`,
      kind: "approve",
      title: `Allow ${what}?`,
      body: "A browser, through the relay, asks this Mac to sign for the Zero account. Answer it in zero-beta's page on its own machine.",
      options: ["Allow", "Don't allow"],
      state: "waiting",
      output: "",
      onThisMachine: true,
      agent: { name: "Zero" },
      createdAt: new Date().toISOString(),
      expiresAt: new Date(Date.now() + 300_000).toISOString(),
    };
    const tell = (state: string) => ws.send(JSON.stringify({ event: "ask", ask: { ...ask, state } }));
    tell("waiting");
    open.push({
      what,
      answer: (choice) => {
        tell(choice === "allow" ? "answered" : choice === "expire" ? "expired" : "declined");
        if (choice === "allow") return yes();
        no(new Error(`${What(what)}: ${choice === "expire" ? "no one allowed it on this Mac within 5 minutes" : "not allowed on this Mac"}`));
      },
    });
  });

/** What the Mac keeps of the Secret Key: its admit key's public half and E. */
const kept: { admit?: string; endorsement?: string; email?: string } = {};
/** The notices the ops posted (zero-beta shows them in its inbox). */
const notices: string[] = [];

function origin(r: Json) {
  const o = String(r.origin ?? "");
  if (/^https:\/\/(local\.)?console\.withzero\.dev$/.test(o) || /^http:\/\/(localhost|127\.0\.0\.1):\d{1,5}$/.test(o)) return o;
  throw new Error("accountStatement isn't open for that origin");
}

const hex64 = (v: unknown, what: string) => {
  if (typeof v !== "string" || !/^[0-9a-f]{64}$/.test(v)) throw new Error(`${what} isn't 64 hex`);
  return v;
};

async function sign(context: string, scope: Uint8Array, values: string[]) {
  return toBase64(new Uint8Array(await crypto.subtle.sign({ name: "Ed25519" }, keys.privateKey, message(context, scope, fields(values)))));
}

const scopeOf = async (o: string) => new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(o)));

type Socket = { send(text: string): void };
export const accountOps: Record<string, (ws: Socket, r: Json) => Promise<unknown>> = {
  accountStatement: async (ws, r) => {
    const o = origin(r);
    const email = String(r.email ?? "").toLowerCase();
    if (!/^[^\s@]+@[^\s@]+$/.test(email) || email.length > 254) throw new Error("that isn't an e-mail");
    const challenge = hex64(r.challenge, "the challenge");
    // One account per Mac: another one's sign-up only with the user's Allow.
    if (kept.email && kept.email !== email) {
      await allowed(ws, "this Mac is in another Zero account");
    }
    const signature = await sign("zero account device", await scopeOf(o), [email, challenge, signing, noise, relay, mac]);
    return { signing, noise, relay, mac, challenge, signature };
  },
  signAccountChange: async (ws, r) => {
    const o = origin(r);
    const path = String(r.path ?? "");
    const what = PATHS[path];
    if (!what) throw new Error("Not a change zero-beta signs");
    const challenge = hex64(r.challenge, "the challenge");
    const digest = hex64(r.digest, "the digest");
    if (!AT_ONCE.includes(path)) await allowed(ws, what);
    notices.push(`Your Zero account: ${what} was signed by this Mac.`);
    return { signer: signing, challenge, signature: await sign("zero account change", await scopeOf(o), [path, challenge, digest]) };
  },
  accountSecretKey: async (ws, r) => {
    const email = String(r.email ?? "");
    if (!email) throw new Error("accountSecretKey needs the account's e-mail");
    const admit = String(r.admit ?? "");
    const endorsement = String(r.endorsement ?? "");
    const key = await crypto.subtle.importKey("raw", fromBase64(admit), { name: "Ed25519" }, false, ["verify"]).catch(() => null);
    const signed = message("zero secret key", fromBase64(signing), fields([admit]));
    if (!key || !(await crypto.subtle.verify({ name: "Ed25519" }, key, fromBase64(endorsement), signed).catch(() => false))) {
      throw new Error("That Secret Key isn't endorsed for this Mac");
    }
    // Set once at once; a new one replaces a way in, so only with the user's Allow.
    if (kept.admit) await allowed(ws, "a new Secret Key");
    Object.assign(kept, { admit, endorsement, email });
    notices.push("A new Secret Key was set for this Mac. The one before it no longer admits anyone.");
    return null;
  },
  // Mock only, for the checks: the user's answer on the Mac to the oldest open Allow ("allow", "refuse" or "expire").
  accountAllow: async (_ws, r) => {
    const ask = open.shift();
    if (!ask) throw new Error("No Allow is open");
    ask.answer(String(r.answer));
    return ask.what;
  },
};
