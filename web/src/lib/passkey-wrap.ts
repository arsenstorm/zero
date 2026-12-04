// The Secret Key kept with a passkey (build-dev/web/design-passkey-join.md): a passkey's PRF output makes a wrap key
// in this page, which seals each machine's Secret Key for the account server to keep. The server holds only the
// sealed blobs; the PRF output never leaves this page, so what is posted after a ceremony is built from a list of
// the fields the server needs, never from toJSON(), which carries the extension results.

import { fields, fromBase64, toBase64 } from "./signing";

const encoder = new TextEncoder();
const LABEL = "zero secret key wrap v1";
const VERSION = 1;
const IV_LENGTH = 12;
const SYMBOLS = 26;
/** 0x01, the IV, the 26 symbols and GCM's 16-byte tag: what the server checks a blob against. */
export const BLOB_LENGTH = 1 + IV_LENGTH + SYMBOLS + 16;

/** `prf.eval.first`: one salt for every account, as a usernameless sign-in knows no account before get(). */
export const prfSalt = async () =>
  new Uint8Array(
    await crypto.subtle.digest("SHA-256", encoder.encode("zero passkey prf v1"))
  );

/** The extensions for create() and get(), set here and never taken from the server's options. */
export const prfExtensions = async () => ({
  prf: { eval: { first: await prfSalt() } },
});

/** Where a blob belongs: the account, the passkey that sealed it, and the machine (its signing key) whose key it is. */
export interface WrapPlace {
  credentialId: string;
  signing: string;
  userId: string;
}

const aad = (at: WrapPlace) =>
  fields([LABEL, String(VERSION), at.userId, at.credentialId, at.signing]);

/** The PRF output a ceremony gave, or null when the passkey or browser gives none (then the page goes on as before). */
export function prfOutput(credential: PublicKeyCredential): ArrayBuffer | null {
  const results = credential.getClientExtensionResults() as {
    prf?: { results?: { first?: BufferSource } };
  };
  const first = results.prf?.results?.first;
  if (!first) {
    return null;
  }
  return first instanceof ArrayBuffer
    ? first
    : (first.buffer.slice(
        first.byteOffset,
        first.byteOffset + first.byteLength
      ) as ArrayBuffer);
}

/** The wrap key, not extractable, from a PRF output, which is zeroed then: from here on only the key holds it. */
export async function wrapKey(prf: ArrayBuffer): Promise<CryptoKey> {
  const bytes = new Uint8Array(prf);
  try {
    const ikm = await crypto.subtle.importKey("raw", bytes, "HKDF", false, [
      "deriveKey",
    ]);
    return await crypto.subtle.deriveKey(
      {
        hash: "SHA-256",
        info: encoder.encode("aes-256-gcm"),
        name: "HKDF",
        salt: encoder.encode(LABEL),
      },
      ikm,
      { length: 256, name: "AES-GCM" },
      false,
      ["encrypt", "decrypt"]
    );
  } finally {
    bytes.fill(0);
  }
}

/** A machine's Secret Key (its 26 symbols, as `symbolsOf` gives them) sealed for `at`, base64, for /zero/wrap. */
export async function wrap(
  key: CryptoKey,
  symbols: string,
  at: WrapPlace
): Promise<string> {
  if (symbols.length !== SYMBOLS) {
    throw new Error("A Secret Key's 26 symbols");
  }
  const iv = crypto.getRandomValues(new Uint8Array(IV_LENGTH));
  const sealed = new Uint8Array(
    await crypto.subtle.encrypt(
      { additionalData: aad(at), iv, name: "AES-GCM" },
      key,
      encoder.encode(symbols)
    )
  );
  return toBase64(new Uint8Array([VERSION, ...iv, ...sealed]));
}

/** The 26 symbols a blob holds, or null when it doesn't open for `at` with this key (moved, changed, another
 *  passkey's): the page then sends no proof and asks for the key as before. */
export async function unwrap(
  key: CryptoKey,
  blob: string,
  at: WrapPlace
): Promise<string | null> {
  let bytes: Uint8Array<ArrayBuffer>;
  try {
    bytes = fromBase64(blob);
  } catch {
    return null;
  }
  if (bytes.length !== BLOB_LENGTH || bytes[0] !== VERSION) {
    return null;
  }
  try {
    const open = await crypto.subtle.decrypt(
      {
        additionalData: aad(at),
        iv: bytes.slice(1, 1 + IV_LENGTH),
        name: "AES-GCM",
      },
      key,
      bytes.slice(1 + IV_LENGTH)
    );
    return new TextDecoder().decode(open);
  } catch {
    return null;
  }
}

const PLUS = /\+/gu;
const SLASH = /\//gu;
const PADDING = /[=]+$/u;
const base64url = (data: ArrayBuffer) =>
  toBase64(new Uint8Array(data))
    .replace(PLUS, "-")
    .replace(SLASH, "_")
    .replace(PADDING, "");

const shared = (credential: PublicKeyCredential) => ({
  authenticatorAttachment: credential.authenticatorAttachment ?? undefined,
  clientExtensionResults: {},
  id: credential.id,
  rawId: base64url(credential.rawId),
  type: credential.type,
});

/** What /passkey/verify-authentication takes, and nothing more: no extension results. */
export function assertionBody(credential: PublicKeyCredential) {
  const response = credential.response as AuthenticatorAssertionResponse;
  return {
    ...shared(credential),
    response: {
      authenticatorData: base64url(response.authenticatorData),
      clientDataJSON: base64url(response.clientDataJSON),
      signature: base64url(response.signature),
      userHandle: response.userHandle
        ? base64url(response.userHandle)
        : undefined,
    },
  };
}

/** What /passkey/verify-registration takes, and nothing more: no extension results. */
export function registrationBody(credential: PublicKeyCredential) {
  const response = credential.response as AuthenticatorAttestationResponse;
  return {
    ...shared(credential),
    response: {
      attestationObject: base64url(response.attestationObject),
      clientDataJSON: base64url(response.clientDataJSON),
      transports: response.getTransports?.() ?? [],
    },
  };
}
