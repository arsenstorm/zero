// The Mac's side of the Zero account (build-dev/web/accounts-1b.md), as zero-beta will answer it: a real Ed25519
// key, so the real account server (apps/account under wrangler dev) takes what the mock signs. Kept only in memory.

import { fields, fromBase64, message, toBase64 } from "../src/lib/signing";

type Json = Record<string, unknown>;

const keys = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
const signing = toBase64(new Uint8Array(await crypto.subtle.exportKey("raw", keys.publicKey)));
const noise = toBase64(crypto.getRandomValues(new Uint8Array(32)));
const mac = [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, "0")).join("");
const relay = "wss://beta-relay.withzero.dev";

const PATHS = [
  "/change-password",
  "/change-email",
  "/delete-user",
  "/passkey/verify-registration",
  "/passkey/delete-passkey",
  "/zero/devices/add",
  "/zero/devices/remove",
  "/zero/replace-password",
];

/** What the Mac keeps of the Secret Key: its admit key's public half and E. */
const kept: { admit?: string; endorsement?: string } = {};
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

export const accountOps: Record<string, (ws: unknown, r: Json) => Promise<unknown>> = {
  accountStatement: async (_ws, r) => {
    const o = origin(r);
    const email = String(r.email ?? "").toLowerCase();
    if (!/^[^\s@]+@[^\s@]+$/.test(email) || email.length > 254) throw new Error("that isn't an e-mail");
    const challenge = hex64(r.challenge, "the challenge");
    const signature = await sign("zero account device", await scopeOf(o), [email, challenge, signing, noise, relay, mac]);
    return { signing, noise, relay, mac, challenge, signature };
  },
  signAccountChange: async (_ws, r) => {
    const o = origin(r);
    const path = String(r.path ?? "");
    if (!PATHS.includes(path)) throw new Error("signAccountChange isn't open for that path");
    const challenge = hex64(r.challenge, "the challenge");
    const digest = hex64(r.digest, "the digest");
    notices.push(`Your Zero account: ${path} was signed by this Mac.`);
    return { signer: signing, challenge, signature: await sign("zero account change", await scopeOf(o), [path, challenge, digest]) };
  },
  accountSecretKey: async (_ws, r) => {
    const admit = String(r.admit ?? "");
    const endorsement = String(r.endorsement ?? "");
    const key = await crypto.subtle.importKey("raw", fromBase64(admit), { name: "Ed25519" }, false, ["verify"]).catch(() => null);
    const signed = message("zero secret key", fromBase64(signing), fields([admit]));
    if (!key || !(await crypto.subtle.verify({ name: "Ed25519" }, key, fromBase64(endorsement), signed).catch(() => false))) {
      throw new Error("that endorsement doesn't check");
    }
    Object.assign(kept, { admit, endorsement });
    notices.push("A new Secret Key was set for this Mac. The one before it no longer admits anyone.");
    return null;
  },
};
