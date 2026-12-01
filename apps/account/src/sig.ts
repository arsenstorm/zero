// The signatures a member Mac makes for the account server (build-dev/web/accounts-1b.md has zerod's side). Each is
// Ed25519 over zerod's mesh message shape: the context's length and name, a 32-byte scope, then the body. The scope is
// SHA-256 of the server's origin, so a statement made for local.console never counts on console.withzero.dev.

const encoder = new TextEncoder();

/** A Mac's statement for its own row, signed by that Mac's key. */
export const DEVICE = "zero account device";
/** A change of a sign-in method (or of the machine list), signed by a Mac the account lists. */
export const CHANGE = "zero account change";

/** The one e-mail form both sides sign and compare: Unicode's default lowercase (zero-beta's to_lowercase is the same),
 *  nothing else: no trim, no NFC. vector.test.ts pins it with zero-beta's vector. */
export const normalEmail = (email: string) => email.toLowerCase();

export function fromBase64(text: string): Uint8Array {
  return Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
}

export function toBase64(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes));
}

export function toHex(bytes: Uint8Array): string {
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export function fromHex(text: string): Uint8Array {
  return Uint8Array.from(text.match(/../gu) ?? [], (pair) =>
    Number.parseInt(pair, 16)
  );
}

/** Each field as its 4-byte big-endian length, then its UTF-8: one way to read them back, whatever they hold. */
export function fields(values: string[]): Uint8Array {
  const parts = values.map((value) => encoder.encode(value));
  const out = new Uint8Array(
    parts.reduce((sum, part) => sum + 4 + part.length, 0)
  );
  const view = new DataView(out.buffer);
  let at = 0;
  for (const part of parts) {
    view.setUint32(at, part.length);
    out.set(part, at + 4);
    at += 4 + part.length;
  }
  return out;
}

export async function scope(origin: string): Promise<Uint8Array> {
  return new Uint8Array(
    await crypto.subtle.digest("SHA-256", encoder.encode(origin))
  );
}

export function message(
  context: string,
  scoped: Uint8Array,
  body: Uint8Array
): Uint8Array {
  const name = encoder.encode(context);
  const out = new Uint8Array(1 + name.length + scoped.length + body.length);
  out[0] = name.length;
  out.set(name, 1);
  out.set(scoped, 1 + name.length);
  out.set(body, 1 + name.length + scoped.length);
  return out;
}

export async function verify(
  key: string,
  signed: Uint8Array,
  signature: string
): Promise<boolean> {
  try {
    const raw = fromBase64(key);
    const sig = fromBase64(signature);
    if (raw.length !== 32 || sig.length !== 64) {
      return false;
    }
    const imported = await crypto.subtle.importKey(
      "raw",
      raw,
      { name: "Ed25519" },
      false,
      ["verify"]
    );
    return await crypto.subtle.verify(
      { name: "Ed25519" },
      imported,
      sig,
      signed
    );
  } catch {
    return false;
  }
}

/** What a change's signature covers of the values it sets: HMAC-SHA256 keyed by the challenge, so the Mac that signs
 * never sees a plain hash of a new password. */
export async function digest(
  challenge: string,
  values: string[]
): Promise<string> {
  const key = await crypto.subtle.importKey(
    "raw",
    fromHex(challenge),
    { hash: "SHA-256", name: "HMAC" },
    false,
    ["sign"]
  );
  return toHex(
    new Uint8Array(await crypto.subtle.sign("HMAC", key, fields(values)))
  );
}
