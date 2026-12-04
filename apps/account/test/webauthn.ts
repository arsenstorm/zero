// A software authenticator, for registration and sign-in: an ES256 key and a "none" attestation, as a browser sends
// them. Its AAGUID is a real model's (1Password's), so the test sees it cleared.

import { ORIGIN } from "./helpers";

export const AAGUID = "bada5566-a7aa-401f-bd96-45619a55120d";

const base64url = (bytes: Uint8Array) =>
  btoa(String.fromCharCode(...bytes))
    .replace(/\+/gu, "-")
    .replace(/\//gu, "_")
    .replace(/[=]+$/u, "");

function fromBase64url(text: string) {
  return Uint8Array.from(
    atob(text.replace(/-/gu, "+").replace(/_/gu, "/")),
    (c) => c.charCodeAt(0)
  );
}

function head(major: number, value: number): number[] {
  if (value < 24) {
    return [(major << 5) | value];
  }
  if (value < 256) {
    return [(major << 5) | 24, value];
  }
  return [(major << 5) | 25, value >> 8, value & 255];
}

type Cbor = number | string | Uint8Array | Map<Cbor, Cbor>;

function cbor(value: Cbor): number[] {
  if (typeof value === "number") {
    return value >= 0 ? head(0, value) : head(1, -1 - value);
  }
  if (typeof value === "string") {
    const bytes = new TextEncoder().encode(value);
    return [...head(3, bytes.length), ...bytes];
  }
  if (value instanceof Uint8Array) {
    return [...head(2, value.length), ...value];
  }
  return [
    ...head(5, value.size),
    ...[...value].flatMap(([k, v]) => [...cbor(k), ...cbor(v)]),
  ];
}

async function sha256(bytes: Uint8Array) {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}

/** The browser's answer to `options` (from generate-register-options). */
export async function registration(
  options: {
    challenge: string;
    rp: { id: string };
  },
  key?: CryptoKeyPair
) {
  key ??= await passkeyKey();
  const jwk = (await crypto.subtle.exportKey(
    "jwk",
    key.publicKey
  )) as JsonWebKey;
  const cose = new Map<Cbor, Cbor>([
    [1, 2],
    [3, -7],
    [-1, 1],
    [-2, fromBase64url(jwk.x as string)],
    [-3, fromBase64url(jwk.y as string)],
  ]);
  const id = crypto.getRandomValues(new Uint8Array(16));
  const aaguid = Uint8Array.from(
    AAGUID.replace(/-/gu, "").match(/../gu) as string[],
    (h) => Number.parseInt(h, 16)
  );
  const authData = new Uint8Array([
    ...(await sha256(new TextEncoder().encode(options.rp.id))),
    0x45, // user present, user verified, attested credential data
    0,
    0,
    0,
    0,
    ...aaguid,
    0,
    id.length,
    ...id,
    ...cbor(cose),
  ]);
  const attestationObject = new Uint8Array(
    cbor(
      new Map<Cbor, Cbor>([
        ["fmt", "none"],
        ["attStmt", new Map()],
        ["authData", authData],
      ])
    )
  );
  const clientDataJSON = new TextEncoder().encode(
    JSON.stringify({
      challenge: options.challenge,
      crossOrigin: false,
      origin: ORIGIN,
      type: "webauthn.create",
    })
  );
  return {
    authenticatorAttachment: "platform",
    clientExtensionResults: {},
    id: base64url(id),
    rawId: base64url(id),
    response: {
      attestationObject: base64url(attestationObject),
      clientDataJSON: base64url(clientDataJSON),
      transports: ["internal"],
    },
    type: "public-key",
  };
}

/** A key for one software passkey: give it to `registration`, then to `assertion` to sign in with it. */
export async function passkeyKey() {
  return (await crypto.subtle.generateKey(
    { name: "ECDSA", namedCurve: "P-256" },
    true,
    ["sign"]
  )) as CryptoKeyPair;
}

function der(raw: Uint8Array) {
  const int = (bytes: Uint8Array) => {
    let at = 0;
    while (at < bytes.length - 1 && bytes[at] === 0) {
      at += 1;
    }
    const trimmed = bytes.slice(at);
    return trimmed[0] & 0x80 ? [0, ...trimmed] : [...trimmed];
  };
  const r = int(raw.slice(0, 32));
  const s = int(raw.slice(32));
  const body = [0x02, r.length, ...r, 0x02, s.length, ...s];
  return new Uint8Array([0x30, body.length, ...body]);
}

// Each sign-in counts one more, as an authenticator's does: the server refuses a count that doesn't grow.
let signCount = 0;

/** The browser's answer to `options` (from generate-authenticate-options), signed by the passkey `id` with `key`. */
export async function assertion(
  options: { challenge: string; rpId?: string },
  key: CryptoKeyPair,
  id: string
) {
  signCount += 1;
  const authenticatorData = new Uint8Array([
    ...(await sha256(new TextEncoder().encode(options.rpId ?? "localhost"))),
    0x05, // user present, user verified
    ...new Uint8Array(new Uint32Array([signCount]).buffer).reverse(),
  ]);
  const clientDataJSON = new TextEncoder().encode(
    JSON.stringify({
      challenge: options.challenge,
      crossOrigin: false,
      origin: ORIGIN,
      type: "webauthn.get",
    })
  );
  const signed = new Uint8Array([
    ...authenticatorData,
    ...(await sha256(clientDataJSON)),
  ]);
  const raw = new Uint8Array(
    await crypto.subtle.sign(
      { hash: "SHA-256", name: "ECDSA" },
      key.privateKey,
      signed
    )
  );
  return {
    clientExtensionResults: {},
    id,
    rawId: id,
    response: {
      authenticatorData: base64url(authenticatorData),
      clientDataJSON: base64url(clientDataJSON),
      signature: base64url(der(raw)),
    },
    type: "public-key",
  };
}
