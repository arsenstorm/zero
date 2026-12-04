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
    WAIT.answer = 20_000;
  }
});

// The relay refuses the socket (an HTTP answer the page can't read) both when the machine isn't connected and when it
// can't be reached: its status page, reached or not, tells which.
test("a machine that isn't connected is told apart from a relay out of reach", async () => {
  class Refused {
    binaryType = "";
    onopen: unknown = null;
    onmessage: unknown = null;
    onerror: (() => void) | null = null;
    onclose: (() => void) | null = null;
    constructor() {
      setTimeout(() => (this.onerror?.(), this.onclose?.()), 0);
    }
    send() {}
    close() {}
  }
  const real = { socket: globalThis.WebSocket, fetch: globalThis.fetch };
  globalThis.WebSocket = Refused as unknown as typeof WebSocket;
  const raw = async (key: CryptoKey) => btoa(String.fromCharCode(...new Uint8Array(await crypto.subtle.exportKey("raw", key))));
  const noise = (await crypto.subtle.generateKey({ name: "X25519" }, true, ["deriveBits"])) as CryptoKeyPair;
  const signing = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign"])) as CryptoKeyPair;
  const machine = { relay: "wss://relay.example", mac: "m", noise: await raw(noise.publicKey), signing: await raw(signing.publicKey) };
  const asked: string[] = [];
  try {
    // The wasm's own fetch passes; the relay's status is the stub's.
    const stub = (status: (url: string) => Promise<Response>) =>
      (globalThis.fetch = ((url: string | URL, init?: RequestInit) => (String(url).endsWith("/status") ? status(String(url)) : real.fetch(url, init))) as typeof fetch);
    stub(async (url) => (asked.push(url), new Response(null)));
    await expect(joinByKey(machine, makeSecretKey())).rejects.toThrow(/wouldn't link to that machine/);
    expect(asked).toEqual(["https://relay.example/status"]);
    stub(() => Promise.reject(new TypeError("Failed to fetch")));
    await expect(joinByKey(machine, makeSecretKey())).rejects.toThrow(/check this device's connection/);
  } finally {
    Object.assign(globalThis, { WebSocket: real.socket, fetch: real.fetch });
  }
});

test("a backup code typed as the Secret Key, and the reverse: each says which secret it is and what to do", async () => {
  const { codeProblem, keyProblem } = await import("./join");
  const key = "Z1-23456A-BCDEF-GHJKL-MNPQR-STVWX";
  const code = "ZB-23456A-BCDEF-GHJKL-MNPQR-STVWX";
  expect(keyProblem(key)).toBeNull();
  expect(keyProblem("hello")).toStartWith("That isn't a Secret Key");
  for (const typed of [code, " zb 23456a", "ZB-"]) {
    expect(keyProblem(typed)).toStartWith("That is your backup code");
    expect(keyProblem(typed)).toContain("Z1-");
    expect(keyProblem(typed)).toContain("New Secret Key");
  }
  expect(codeProblem(code)).toBeNull();
  expect(codeProblem("anything else")).toBeNull();
  for (const typed of [key, "z1 23456a"]) expect(codeProblem(typed)).toStartWith("That is your Secret Key");
});
