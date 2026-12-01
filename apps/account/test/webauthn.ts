// A software authenticator, enough for registration: an ES256 key and a "none" attestation, as a browser would send
// to /passkey/verify-registration. Its AAGUID is a real model's (1Password's), so the test sees it cleared.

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
export async function registration(options: {
  challenge: string;
  rp: { id: string };
}) {
  const key = (await crypto.subtle.generateKey(
    { name: "ECDSA", namedCurve: "P-256" },
    true,
    ["sign"]
  )) as CryptoKeyPair;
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
