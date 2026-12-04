// The Secret Key (build-dev/web/accounts-plan.md, section 2; accounts-1b.md, op 3): made here at sign-up, shown once,
// never sent or kept. `Z1-` then 26 symbols of 31 (128.8 bits). Only its admit key's public half leaves the page,
// with the endorsement E that names the network (this Mac's signing key, until the mesh), for the Mac to keep.

import { fields, fromBase64, message, toBase64 } from "./signing";

export const ALPHABET = "23456789ABCDEFGHJKLMNPQRSTVWXYZ";
const SYMBOLS = 26;
const GROUPS = [6, 5, 5, 5, 5];
const encoder = new TextEncoder();

/** A new key, uniform over the alphabet: bytes at or above 248 (8 × 31) are drawn again, so none is likelier. */
export function makeSecretKey(
  random: (bytes: Uint8Array) => Uint8Array = (b) => crypto.getRandomValues(b)
): string {
  let symbols = "";
  while (symbols.length < SYMBOLS) {
    for (const byte of random(new Uint8Array(32))) {
      if (byte < 248 && symbols.length < SYMBOLS) {
        symbols += ALPHABET[byte % 31];
      }
    }
  }
  return show(symbols);
}

/** `Z1-XXXXXX-XXXXX-XXXXX-XXXXX-XXXXX`: groups for reading aloud and typing back. */
export function show(symbols: string): string {
  let at = 0;
  const groups = GROUPS.map((size) => {
    const group = symbols.slice(at, at + size);
    at += size;
    return group;
  });
  return ["Z1", ...groups].join("-");
}

/** The 26 symbols of a key as typed (any case, with or without dashes and spaces), or null if it isn't one. */
export function symbolsOf(typed: string): string | null {
  const plain = typed.toUpperCase().replace(/[\s-]/gu, "");
  if (!plain.startsWith("Z1")) {
    return null;
  }
  const symbols = plain.slice(2);
  return symbols.length === SYMBOLS &&
    [...symbols].every((s) => ALPHABET.includes(s))
    ? symbols
    : null;
}

const PKCS8_ED25519 = [
  0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04,
  0x22, 0x04, 0x20,
];

/** The admit key: Ed25519 from HKDF-SHA256(symbols, "zero secret key v1", "admit"). */
export async function admitKey(
  symbols: string
): Promise<{ privateKey: CryptoKey; publicKey: string }> {
  const ikm = await crypto.subtle.importKey(
    "raw",
    encoder.encode(symbols),
    "HKDF",
    false,
    ["deriveBits"]
  );
  const seed = new Uint8Array(
    await crypto.subtle.deriveBits(
      {
        name: "HKDF",
        hash: "SHA-256",
        salt: encoder.encode("zero secret key v1"),
        info: encoder.encode("admit"),
      },
      ikm,
      256
    )
  );
  // Extractable only to read the public half from its JWK; the key itself goes with this call.
  const privateKey = await crypto.subtle.importKey(
    "pkcs8",
    new Uint8Array([...PKCS8_ED25519, ...seed]),
    { name: "Ed25519" },
    true,
    ["sign"]
  );
  seed.fill(0);
  const { x } = (await crypto.subtle.exportKey(
    "jwk",
    privateKey
  )) as JsonWebKey;
  const publicKey = toBase64(
    fromBase64((x ?? "").replace(/-/gu, "+").replace(/_/gu, "/"))
  );
  return { privateKey, publicKey };
}

/** What the Mac keeps (accountSecretKey): the admit key's public half, and E over it under the network's key. */
export async function endorsement(
  symbols: string,
  network: string
): Promise<{ admit: string; endorsement: string }> {
  const { privateKey, publicKey } = await admitKey(symbols);
  const signed = message(
    "zero secret key",
    fromBase64(network),
    fields([publicKey])
  );
  const signature = new Uint8Array(
    await crypto.subtle.sign({ name: "Ed25519" }, privateKey, signed)
  );
  return { admit: publicKey, endorsement: toBase64(signature) };
}
