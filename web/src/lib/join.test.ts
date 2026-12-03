import { expect, test } from "bun:test";
import { joinByKey, WAIT } from "./join";
import { makeSecretKey } from "./secret-key";

// A relay that takes the socket and then says nothing (a machine stuck, a stalled link): the join ends saying so, never
// "Joining…" for good.
test("a join no machine answers ends with why, so it can be tried again", async () => {
  class Silent {
    binaryType = "";
    onopen: (() => void) | null = null;
    onmessage: unknown = null;
    onerror: unknown = null;
    onclose: unknown = null;
    constructor() {
      setTimeout(() => this.onopen?.(), 0);
    }
    send() {}
    close() {}
  }
  const real = globalThis.WebSocket;
  globalThis.WebSocket = Silent as unknown as typeof WebSocket;
  WAIT.answer = 50;
  const raw = async (key: CryptoKey) => btoa(String.fromCharCode(...new Uint8Array(await crypto.subtle.exportKey("raw", key))));
  const noise = (await crypto.subtle.generateKey({ name: "X25519" }, true, ["deriveBits"])) as CryptoKeyPair;
  const signing = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign"])) as CryptoKeyPair;
  const machine = { relay: "wss://relay.example", mac: "m", noise: await raw(noise.publicKey), signing: await raw(signing.publicKey) };
  try {
    await expect(joinByKey(machine, makeSecretKey())).rejects.toThrow(/didn't answer/);
  } finally {
    globalThis.WebSocket = real;
  }
});
