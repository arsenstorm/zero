// The bytes Zero's account signatures cover, as apps/account/src/sig.ts checks them (the console's build can't import
// that package, so its few helpers are here too; secret-key.test.ts holds both to one vector). The Mac signs; the page
// only builds what it signs over, and the Secret Key's endorsement (secret-key.ts).

const encoder = new TextEncoder();
// Bytes on an ArrayBuffer of their own, as WebCrypto takes them.
type Bytes = Uint8Array<ArrayBuffer>;

export function fromBase64(text: string): Bytes {
  return Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
}

export function toBase64(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes));
}

export function toHex(bytes: Uint8Array): string {
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function fromHex(text: string): Bytes {
  return Uint8Array.from(text.match(/../g) ?? [], (pair) => Number.parseInt(pair, 16));
}

/** Each field as its 4-byte big-endian length, then its UTF-8. */
export function fields(values: string[]): Bytes {
  const parts = values.map((value) => encoder.encode(value));
  const out = new Uint8Array(parts.reduce((sum, part) => sum + 4 + part.length, 0));
  const view = new DataView(out.buffer);
  let at = 0;
  for (const part of parts) {
    view.setUint32(at, part.length);
    out.set(part, at + 4);
    at += 4 + part.length;
  }
  return out;
}

/** zerod's mesh message: the context's length and name, a 32-byte scope, the body. */
export function message(context: string, scope: Uint8Array, body: Uint8Array): Bytes {
  const name = encoder.encode(context);
  return new Uint8Array([name.length, ...name, ...scope, ...body]);
}

/** What a change's signature covers of what it sets: HMAC-SHA256 keyed by the server's challenge. */
export async function digest(challenge: string, values: string[]): Promise<string> {
  const key = await crypto.subtle.importKey("raw", fromHex(challenge), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return toHex(new Uint8Array(await crypto.subtle.sign("HMAC", key, fields(values))));
}
