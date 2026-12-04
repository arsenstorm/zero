import { expect, test } from "bun:test";
import {
  assertionBody,
  BLOB_LENGTH,
  prfExtensions,
  prfOutput,
  prfSalt,
  registrationBody,
  unwrap,
  type WrapPlace,
  wrap,
  wrapKey,
} from "./passkey-wrap";
import { makeSecretKey, symbolsOf } from "./secret-key";
import { fromBase64 } from "./signing";

const at: WrapPlace = {
  credentialId: "cred-a",
  signing: "c2lnbmluZy1rZXktb2YtYS1tYWNoaW5lLTMyYnl0ZXM=",
  userId: "user-1",
};
const prf = () => crypto.getRandomValues(new Uint8Array(32)).buffer;
const symbols = () => symbolsOf(makeSecretKey()) as string;

test("a blob opens with the same PRF output, in the same place only", async () => {
  const output = prf();
  const again = output.slice(0);
  const key = await wrapKey(output);
  const s = symbols();
  const blob = await wrap(key, s, at);
  expect(await unwrap(await wrapKey(again), blob, at)).toBe(s);
  const moved = await Promise.all(
    [
      { ...at, signing: "b3RoZXI=" },
      { ...at, credentialId: "cred-b" },
      { ...at, userId: "user-2" },
    ].map((place) => unwrap(key, blob, place))
  );
  expect(moved).toEqual([null, null, null]);
  expect(await unwrap(await wrapKey(prf()), blob, at)).toBeNull();
});

test("a blob is the server's shape: 55 bytes, version 1; a changed or cut one doesn't open", async () => {
  const key = await wrapKey(prf());
  const blob = await wrap(key, symbols(), at);
  const bytes = fromBase64(blob);
  expect(bytes.length).toBe(BLOB_LENGTH);
  expect(BLOB_LENGTH).toBe(55);
  expect(bytes[0]).toBe(1);
  // Two seals of one key differ (a fresh IV each).
  expect(await wrap(key, "A".repeat(26), at)).not.toBe(
    await wrap(key, "A".repeat(26), at)
  );
  bytes[20] = bytes[20] === 0 ? 1 : 0;
  expect(await unwrap(key, btoa(String.fromCharCode(...bytes)), at)).toBeNull();
  expect(await unwrap(key, blob.slice(0, -4), at)).toBeNull();
  expect(await unwrap(key, "not base64!", at)).toBeNull();
  await expect(wrap(key, "TOOSHORT", at)).rejects.toThrow();
});

test("the PRF output is zeroed once the wrap key is made", async () => {
  const output = prf();
  await wrapKey(output);
  expect(new Uint8Array(output).every((b) => b === 0)).toBe(true);
});

test("the salt is one fixed value, and the extensions carry it", async () => {
  const salt = await prfSalt();
  expect(salt.length).toBe(32);
  expect(await prfSalt()).toEqual(salt);
  expect((await prfExtensions()).prf.eval.first).toEqual(salt);
});

const buffer = (...bytes: number[]) => new Uint8Array(bytes).buffer;
const results = { prf: { enabled: true, results: { first: buffer(9, 9, 9) } } };

test("the posted bodies hold no extension results and no field outside the list", () => {
  const assertion = {
    authenticatorAttachment: "platform",
    getClientExtensionResults: () => results,
    id: "AQI",
    rawId: buffer(1, 2),
    response: {
      authenticatorData: buffer(3),
      clientDataJSON: buffer(4),
      signature: buffer(5),
      userHandle: buffer(6),
    },
    toJSON: () => ({ clientExtensionResults: results }),
    type: "public-key",
  } as unknown as PublicKeyCredential;
  expect(assertionBody(assertion)).toEqual({
    authenticatorAttachment: "platform",
    clientExtensionResults: {},
    id: "AQI",
    rawId: "AQI",
    response: {
      authenticatorData: "Aw",
      clientDataJSON: "BA",
      signature: "BQ",
      userHandle: "Bg",
    },
    type: "public-key",
  });
  const made = {
    ...assertion,
    response: {
      attestationObject: buffer(7),
      clientDataJSON: buffer(4),
      getTransports: () => ["internal", "hybrid"],
    },
  } as unknown as PublicKeyCredential;
  expect(registrationBody(made)).toEqual({
    authenticatorAttachment: "platform",
    clientExtensionResults: {},
    id: "AQI",
    rawId: "AQI",
    response: {
      attestationObject: "Bw",
      clientDataJSON: "BA",
      transports: ["internal", "hybrid"],
    },
    type: "public-key",
  });
  expect(JSON.stringify(assertionBody(assertion))).not.toContain("prf");
});

test("the PRF output is read when there is one, as an ArrayBuffer or a view", () => {
  const credential = (extensions: unknown) =>
    ({ getClientExtensionResults: () => extensions }) as PublicKeyCredential;
  expect(prfOutput(credential({}))).toBeNull();
  expect(prfOutput(credential({ prf: { enabled: true } }))).toBeNull();
  expect(new Uint8Array(prfOutput(credential(results)) as ArrayBuffer)).toEqual(
    new Uint8Array([9, 9, 9])
  );
  const view = new Uint8Array([0, 7, 8, 0]).subarray(1, 3);
  expect(
    new Uint8Array(
      prfOutput(
        credential({ prf: { results: { first: view } } })
      ) as ArrayBuffer
    )
  ).toEqual(new Uint8Array([7, 8]));
});
