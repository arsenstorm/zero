import { expect, test } from "bun:test";
import { canKeep, committed, keep, type Pairing } from "./remote-link";

async function made(): Promise<Pairing> {
  const pair = (await crypto.subtle.generateKey({ name: "X25519" }, false, ["deriveBits"])) as CryptoKeyPair;
  const raw = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  return { relay: "wss://relay", mac: "m", macKey: "k", privateKey: pair.privateKey, publicKey: btoa(String.fromCharCode(...raw)) };
}

// A store as IndexedDB would be after the write: `back` is what a read then gives.
const store = (back: (kept: Pairing) => Pairing | undefined | Promise<never>) => {
  let kept: Pairing | undefined;
  return {
    put: async (value: Pairing) => void (kept = value),
    read: async () => back(kept!),
  };
};

test("a pairing kept and read back with a working key is kept", async () => {
  expect(await keep(await made(), store((kept) => kept))).toBeNull();
});

test("a pairing the browser's storage gives back empty, with no error, isn't kept", async () => {
  // WebKit in a WKWebView host: the write succeeds, and the read gives nothing (the iPhone fault).
  expect(await keep(await made(), store(() => undefined))).toMatch(/couldn't keep the key it joined with/);
});

test("a pairing read back as another, or with a key that no longer works, isn't kept", async () => {
  const other = await made();
  expect(await keep(await made(), store(() => other))).toMatch(/couldn't keep/);
  expect(await keep(await made(), store((kept) => ({ ...kept, privateKey: {} as CryptoKey })))).toMatch(/couldn't keep/);
});

test("a read that fails says why", async () => {
  expect(await keep(await made(), store(() => Promise.reject(new Error("DataCloneError: the key can't be read"))))).toMatch(/DataCloneError: the key can't be read/);
});

test("a write is done only once its transaction is: its request's success alone isn't enough", async () => {
  const tx = {} as IDBTransaction;
  const request = { result: "r", onsuccess: null as null | (() => void) };
  let done: unknown = null;
  void committed(tx, request as unknown as IDBRequest).then((r) => (done = r));
  request.onsuccess?.();
  await Promise.resolve();
  expect(done).toBeNull();
  tx.oncomplete?.(new Event("complete"));
  await Promise.resolve();
  expect(done).toBe("r");
  // Aborted (the page left first): an error, never a quiet success.
  const aborted = {} as IDBTransaction;
  const failing = committed(aborted, { error: null } as unknown as IDBRequest);
  aborted.onabort?.(new Event("abort"));
  await expect(failing).rejects.toThrow();
});

// A scratch store: `back` as the read gives it; `removed` once the entry is dropped.
const scratch = (back: (kept: Pairing) => Pairing | undefined) => {
  let kept: Pairing | undefined;
  const s = { removed: false, put: async (value: Pairing) => void (kept = value), read: async () => back(kept!), remove: async () => void (s.removed = true) };
  return s;
};

test("a browser that keeps a throwaway key and uses it again can keep Zero's; the entry is dropped", async () => {
  const store = scratch((kept) => kept);
  expect(await canKeep(store)).toBe(true);
  expect(store.removed).toBe(true);
});

test("a browser that gives the throwaway key back empty can't; the entry is dropped all the same", async () => {
  const store = scratch(() => undefined);
  expect(await canKeep(store)).toBe(false);
  expect(store.removed).toBe(true);
});

test("a browser whose storage fails can't", async () => {
  expect(await canKeep({ put: () => Promise.reject(new Error("QuotaExceededError")), read: async () => undefined, remove: async () => {} })).toBe(false);
});
