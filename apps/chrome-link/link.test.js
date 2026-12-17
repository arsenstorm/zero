// The link's port through zerod's restarts (build-dev/web/brief-extension-reconnect.md): whatever happens, the port
// ends (so the worker tries again), and the pairing goes only on zerod's word. Noise is stood in for by a pass-through:
// this is the link's states, not its cryptography. Run: bun test apps/chrome-link

import { afterEach, expect, jest, mock, test } from "bun:test";
// The real exports kept beside the stand-ins: Bun's mock can reach the other test files of the run (pairing.test.js).
import * as real from "./pairing.js";

let kept;
mock.module("./pairing.js", () => ({
  ...real,
  pairing: {
    get: async () => kept,
    put: async (value) => {
      kept = value;
    },
    remove: async () => {
      kept = undefined;
    },
  },
  addresses: (k) =>
    [
      k.local ? `ws://127.0.0.1:${k.local}/link` : null,
      k.tailnet ? `wss://${k.tailnet}/link` : null,
      k.relay ? `${k.relay}/phone/${k.mac}` : null,
    ].filter(Boolean),
  tailnetHost: (v) => (/\.ts\.net$/.test(v || "") ? v : null),
}));
const { linkPort, newKey } = await import("./link.js");

const encode = (value) => new TextEncoder().encode(JSON.stringify(value));
const decode = (data) => JSON.parse(new TextDecoder().decode(data));

function passThrough() {
  const memory = { buffer: new ArrayBuffer(1 << 20) };
  let next = 1 << 16;
  const write = (data) => {
    new Uint8Array(memory.buffer).set(data, 0);
    return data.length;
  };
  const read = (at, len) => new Uint8Array(memory.buffer).slice(at, at + len);
  return {
    memory,
    alloc: (n) => {
      next += n;
      return next - n;
    },
    noise_out: () => 0,
    noise_start: () => write([1]),
    noise_second: () => write(peer),
    noise_third: (_se, at, len) => write(read(at, len)),
    noise_seal: (at, len) => {
      const frame = new Uint8Array(4 + len);
      new DataView(frame.buffer).setUint32(0, len);
      frame.set(read(at, len), 4);
      return write(frame);
    },
    noise_open: (at, len) => write(read(at, len)),
  };
}
const peer = new Uint8Array(
  await crypto.subtle.exportKey(
    "raw",
    (await crypto.subtle.generateKey({ name: "X25519" }, true, ["deriveBits"]))
      .publicKey
  )
);

let wasmFails = 0;
globalThis.chrome = { runtime: { getURL: (path) => path } };
globalThis.fetch = async () => {
  if (wasmFails-- > 0) throw new TypeError("Failed to fetch");
  return { arrayBuffer: async () => new ArrayBuffer(0) };
};
WebAssembly.compile = async () => ({});
WebAssembly.instantiate = async () => ({ exports: passThrough() });

// zerod as the sockets meet it: down (refused, and the relay's 503), or up, answering as told.
let zerod = { up: false };
class FakeSocket {
  constructor(url) {
    this.url = url;
    this.frames = 0;
    this.closed = false;
    this.zerod = zerod;
    zerod.tried?.push(url);
    const up = zerod.up && !zerod.refuse?.(url);
    setTimeout(() => (up ? this.onopen?.() : this.shut()), 0);
  }
  send(data) {
    if (this.closed) return;
    this.frames += 1;
    if (this.frames === 1) return this.say(peer);
    if (this.frames === 2) return this.zerod.handshaken?.(this);
    const line = decode(data);
    if (line.op === "hello" && !this.zerod.silent)
      this.say(encode({ id: line.id, ok: true }));
    if (line.op === "browserAttach")
      this.say(encode({ id: line.id, ok: true, result: this.zerod.attach }));
  }
  say(bytes) {
    setTimeout(
      () => !this.closed && this.onmessage?.({ data: bytes.buffer }),
      0
    );
  }
  close() {
    this.shut();
  }
  shut() {
    if (this.closed) return;
    this.closed = true;
    setTimeout(() => this.onclose?.(), 0);
  }
}
globalThis.WebSocket = FakeSocket;

const pair = async (code) => {
  const key = await newKey();
  kept = {
    ...key,
    name: "Chrome",
    macKey: btoa(String.fromCharCode(...new Uint8Array(32).fill(7))),
    local: 47300,
    relay: "wss://relay.example",
    mac: "0123456789abcdef",
    ...(code ? { code } : {}),
  };
};

/** The port's end, or "up", whichever comes first. */
const settled = (port) =>
  new Promise((done) => {
    port.onDisconnect.addListener(() => done(port.error ?? "ended"));
    const check = setInterval(() => {
      if (port.up) {
        clearInterval(check);
        done("up");
      }
    }, 1);
  });

afterEach(() => {
  jest.useRealTimers();
  zerod = { up: false };
});

test("a wasm that failed to load once is fetched again, not failed for good", async () => {
  await pair();
  zerod = { up: true };
  wasmFails = 1;
  expect(await settled(linkPort())).not.toBe("up");
  expect(await settled(linkPort())).toBe("up");
});

test("zerod restarting: the up port ends, ports end while it's away, and one is up once it's back", async () => {
  await pair();
  zerod = { up: true };
  let up = null;
  zerod.handshaken = (socket) => (up = socket);
  const port = linkPort();
  expect(await settled(port)).toBe("up");
  const ended = new Promise((done) => port.onDisconnect.addListener(done));
  up.shut();
  await ended;
  zerod = { up: false };
  expect(await settled(linkPort())).toContain("isn't reachable");
  zerod = { up: true };
  expect(await settled(linkPort())).toBe("up");
  expect(kept).toBeTruthy();
});

test("zerod closing mid-handshake, a code offered, keeps the pairing and its code", async () => {
  await pair("c0de");
  zerod = { up: true, handshaken: (socket) => socket.shut() };
  expect(await settled(linkPort())).not.toBe("up");
  expect(kept?.code).toBe("c0de");
});

test("zerod's forgotten drops the pairing", async () => {
  await pair();
  zerod = {
    up: true,
    handshaken: (socket) => {
      socket.say(encode({ forgotten: true }));
      setTimeout(() => socket.shut(), 5);
    },
  };
  expect(await settled(linkPort())).not.toBe("up");
  await new Promise((done) => setTimeout(done, 20));
  expect(kept).toBeUndefined();
});

/** Real time for the socket's and WebCrypto's own steps, fake for the link's timers. */
async function waitOut(ms) {
  for (let at = 0; at < ms; at += 100) {
    jest.advanceTimersByTime(Math.min(100, ms));
    for (let i = 0; i < 5; i++) await new Promise(setImmediate);
  }
}

test("a handshake zerod never answers ends", async () => {
  await pair();
  zerod = { up: true, silent: true };
  jest.useFakeTimers();
  const port = linkPort();
  let end = null;
  port.onDisconnect.addListener(() => (end = port.error));
  await waitOut(20_000);
  expect(port.up).toBe(false);
  expect(end).toBeTruthy();
  expect(kept).toBeTruthy();
});

test("an up link that hears nothing back ends", async () => {
  await pair();
  zerod = { up: true };
  jest.useFakeTimers();
  const port = linkPort();
  let end = null;
  port.onDisconnect.addListener(() => (end = port.error ?? "ended"));
  for (let i = 0; i < 5000 && !port.up; i++) await waitOut(1);
  expect(port.up).toBe(true);
  zerod.silent = true;
  await waitOut(90_000);
  expect(end).toBeTruthy();
  expect(kept).toBeTruthy();
});

test("zerod's Look only switch reaches the worker as it does through the native host", async () => {
  await pair();
  let up = null;
  zerod = { up: true, handshaken: (socket) => (up = socket) };
  const port = linkPort();
  const heard = [];
  port.onMessage.addListener((message) => heard.push(message));
  expect(await settled(port)).toBe("up");
  up.say(encode({ event: "browserLookOnly", on: true }));
  for (let i = 0; i < 100 && !heard.length; i++)
    await new Promise((done) => setTimeout(done, 1));
  expect(heard).toContainEqual({ type: "lookOnly", on: true });
});

test("a call zerod refused reaches the worker as it does through the native host", async () => {
  await pair();
  let up = null;
  zerod = { up: true, handshaken: (socket) => (up = socket) };
  const port = linkPort();
  const heard = [];
  port.onMessage.addListener((message) => heard.push(message));
  expect(await settled(port)).toBe("up");
  up.say(
    encode({
      event: "browserRefused",
      session: "s1",
      tool: "browser_navigate",
      why: "blocked",
      site: "bank.com",
    })
  );
  for (let i = 0; i < 100 && !heard.length; i++)
    await new Promise((done) => setTimeout(done, 1));
  expect(heard).toContainEqual({
    type: "refused",
    session: "s1",
    tool: "browser_navigate",
    why: "blocked",
    site: "bank.com",
  });
});

test("zerod's answer to the hello reloads an older build once per version it ships", async () => {
  const { reloadFor } = await import("./link.js");
  const stored = {};
  let reloads = 0;
  globalThis.chrome = {
    runtime: {
      getURL: (path) => path,
      getManifest: () => ({ version: "0.8.0" }),
      reload: () => (reloads += 1),
    },
    storage: {
      local: {
        get: async (key) => ({ [key]: stored[key] }),
        set: async (values) => Object.assign(stored, values),
      },
    },
  };
  for (const same of ["0.8.0", "0.7.9", "0.10", undefined, ""])
    expect(await reloadFor(same)).toBe(same === "0.10");
  expect(reloads).toBe(1);
  expect(await reloadFor("0.10")).toBe(false);
  expect(await reloadFor("0.10.1")).toBe(true);
  expect(reloads).toBe(2);
});

test("the hello's answer reaches the reload check", async () => {
  await pair();
  let up = null;
  zerod = { up: true, handshaken: (socket) => (up = socket) };
  let reloads = 0;
  globalThis.chrome = {
    runtime: {
      getURL: (path) => path,
      getManifest: () => ({ version: "0.8.0" }),
      reload: () => (reloads += 1),
    },
    storage: { local: { get: async () => ({}), set: async () => {} } },
  };
  const port = linkPort();
  expect(await settled(port)).toBe("up");
  up.say(encode({ id: "attach", ok: true, result: { version: "9.0.0" } }));
  for (let i = 0; i < 100 && !reloads; i++)
    await new Promise((done) => setTimeout(done, 1));
  expect(reloads).toBe(1);
});

const TAILNET = "mac.tail1234.ts.net";
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

test("the tailnet is tried after this machine and before the relay; when it fails, the relay is used", async () => {
  await pair();
  kept.tailnet = TAILNET;
  const tried = [];
  zerod = { up: true, tried, refuse: (url) => !url.startsWith("wss://relay") };
  expect(await settled(linkPort())).toBe("up");
  expect(tried).toEqual([
    "ws://127.0.0.1:47300/link",
    `wss://${TAILNET}/link`,
    "wss://relay.example/phone/0123456789abcdef",
  ]);
});

test("zerod's tailnet name is kept from its attach answer, moves a relay link there once, and goes when zerod gives none", async () => {
  await pair();
  zerod = {
    up: true,
    refuse: (url) => url.startsWith("ws://127.0.0.1"),
    attach: { tailnet: TAILNET },
  };
  const relayed = linkPort();
  expect(await settled(relayed)).toBe("up");
  const moved = new Promise((done) =>
    relayed.onDisconnect.addListener(() => done(relayed.error))
  );
  relayed.postMessage({ type: "hello" });
  expect(await moved).toBe("Moving to Tailscale");
  expect(kept.tailnet).toBe(TAILNET);

  const tried = [];
  zerod = { ...zerod, tried };
  const direct = linkPort();
  expect(await settled(direct)).toBe("up");
  expect(tried.at(-1)).toBe(`wss://${TAILNET}/link`);
  direct.postMessage({ type: "hello" });
  await sleep(20);
  expect(direct.up).toBe(true);

  // Tailscale stopped serving on zerod's machine, or a name that isn't one: dropped, and the link stays.
  zerod.attach = { tailnet: "evil.example" };
  direct.postMessage({ type: "hello" });
  await sleep(20);
  expect(kept.tailnet).toBeUndefined();
  expect(direct.up).toBe(true);
  direct.disconnect();
});

test("a tailnet link isn't paced: only the relay's is", async () => {
  const burst = async (url) => {
    await pair();
    if (url.includes("ts.net")) kept.tailnet = TAILNET;
    let socket = null;
    zerod = {
      up: true,
      refuse: (tried) => !tried.startsWith(url),
      handshaken: (s) => (socket = s),
    };
    const port = linkPort();
    expect(await settled(port)).toBe("up");
    const before = socket.frames;
    for (let i = 0; i < 600; i++)
      port.postMessage({ type: "request", id: i, request: { op: "x" } });
    const sent = socket.frames - before;
    port.disconnect();
    return sent;
  };
  expect(await burst(`wss://${TAILNET}`)).toBe(600);
  expect(await burst("wss://relay.example")).toBeLessThan(600);
});
