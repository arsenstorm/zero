// The join by the Secret Key, then the later re-link, with the browser's key kept wrapped, against a real zerod
// and relay (run by wrapped-join.sh; no browser). This bun's IndexedDB gives a plain X25519 key back as null, as WebKit
// does today (bug 328001), so the page's own probe picks the wrapped key: nothing forces it.
import { expect, test } from "bun:test";
import * as Bun from "bun";
import { must } from "../src/lib/must";
import { fakeSharedWorker, webkitIndexedDB } from "./fake-browser";

const idb = webkitIndexedDB();
const kept = new Map<string, string>();
Object.assign(globalThis, {
  indexedDB: idb,
  localStorage: {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => {
      kept.set(k, v);
    },
    removeItem: (k: string) => {
      kept.delete(k);
    },
  },
});

// --- zerod's own page: this test pairs on it first, as the Mac's page does, to set the Secret Key ---

const page = must(process.env.ZERO_PAGE, "ZERO_PAGE");
// The page's own name: zerod pairs only a page served under it (web.rs NAME).
const origin = page.replace("127.0.0.1", "zero.localhost");
const b64 = (bytes: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(bytes)));

async function onPage(): Promise<
  (op: string, fields?: Record<string, unknown>) => Promise<any>
> {
  const pair = (await crypto.subtle.generateKey(
    { name: "ECDSA", namedCurve: "P-256" },
    false,
    ["sign"]
  )) as CryptoKeyPair;
  const key = b64(await crypto.subtle.exportKey("raw", pair.publicKey));
  const paired = await fetch(`${page}/pair`, {
    method: "POST",
    headers: { "content-type": "application/json", origin },
    body: JSON.stringify({
      code: process.env.ZERO_CODE,
      key,
      name: "wrapped-join check",
    }),
  });
  expect(paired.status).toBe(200);
  const socket = new WebSocket(`${page.replace("http", "ws")}/ws`, {
    headers: { origin },
  } as never);
  const waiting = new Map<number, (m: any) => void>();
  let next = 0;
  await new Promise<void>((authed, failed) => {
    socket.onmessage = async (event) => {
      const message = JSON.parse(String(event.data));
      if (message.event === "challenge") {
        const signed = await crypto.subtle.sign(
          { name: "ECDSA", hash: "SHA-256" },
          pair.privateKey,
          new TextEncoder().encode(
            `zero web auth v1\n${origin}\n${message.challenge}`
          )
        );
        socket.send(
          JSON.stringify({ op: "auth", key, signature: b64(signed) })
        );
      } else if (message.event === "authed") {
        authed();
      } else if (message.event === "refused") {
        failed(new Error(message.error));
      } else {
        waiting.get(message.id)?.(message);
      }
    };
  });
  return (op, fields = {}) =>
    new Promise((answered, failed) => {
      next += 1;
      const id = next;
      waiting.set(id, (m) =>
        m.ok ? answered(m.result) : failed(new Error(m.error))
      );
      socket.send(JSON.stringify({ ...fields, op, id }));
    });
}

// What the first test leaves for the second: the page's socket to the Mac, and the joined browser's key.
let call: Awaited<ReturnType<typeof onPage>>;
let joinedKey = "";

test("a browser that loses a plain X25519 key joins with it wrapped, and links again with it after the navigation", async () => {
  const { keepsPlain, pairing, privateKeyOf, serve } = await import(
    "../src/lib/remote-link"
  );
  const { joinByKey } = await import("../src/lib/join");
  const { endorsement, makeSecretKey, symbolsOf } = await import(
    "../src/lib/secret-key"
  );

  // The probe, on this storage: a plain key is lost, so the page wraps.
  expect(await keepsPlain()).toBe(false);

  // The Mac's side: its machine record, and a Secret Key kept there (as the account page sets it).
  call = await onPage();
  const challenge = b64(crypto.getRandomValues(new Uint8Array(32)).buffer)
    .replace(/[^0-9a-f]/giu, "")
    .padEnd(64, "0")
    .slice(0, 64)
    .toLowerCase();
  const machine = await call("accountStatement", {
    origin: page,
    email: "check@example.com",
    challenge,
  });
  const shown = makeSecretKey();
  await call("accountSecretKey", {
    ...(await endorsement(
      must(symbolsOf(shown), "The Secret Key's symbols"),
      machine.signing
    )),
    email: "check@example.com",
  });

  // The join, through the relay, as join.ts makes it on the Join screen.
  await joinByKey(
    {
      signing: machine.signing,
      noise: machine.noise,
      relay: machine.relay,
      mac: machine.mac,
    },
    shown
  );
  const joined = must(await pairing.read(), "The joined pairing");
  expect(joined.wrap?.aes).toBeInstanceOf(CryptoKey);
  expect(joined.wrap?.aes.extractable).toBe(false);
  expect(joined.privateKey).toBeUndefined();
  expect((await privateKeyOf(joined)).extractable).toBe(false);
  const devices = (await call("devices")) as {
    key: string;
    kind: string;
    level: string;
  }[];
  expect(devices.find((d) => d.key === joined.publicKey)).toMatchObject({
    kind: "browser",
    level: "work",
  });

  // After the navigation: the page's link, from what was kept (the key unwrapped), up and answering.
  const { port1, port2 } = new MessageChannel();
  serve(port2);
  const heard: any[] = [];
  port1.onmessage = (event) => heard.push(event.data);
  port1.start();
  port1.postMessage({ type: "open" });
  for (
    let i = 0;
    i < 100 && !heard.some((m) => m.type === "up" || m.type === "down");
    i += 1
  ) {
    await Bun.sleep(100);
  }
  expect(heard.find((m) => m.type === "up" || m.type === "down")).toEqual({
    type: "up",
  });
  port1.postMessage({
    type: "line",
    text: JSON.stringify({ op: "devices", id: "mine" }),
  });
  for (let i = 0; i < 50 && !heard.some((m) => m.type === "line"); i += 1) {
    await Bun.sleep(100);
  }
  const answer = JSON.parse(heard.find((m) => m.type === "line").text);
  expect(answer).toMatchObject({ id: "mine", ok: true });
  expect(answer.result.find((d: { you: boolean }) => d.you).key).toBe(
    joined.publicKey
  );

  // A second tab on the same link: zerod sends a link's board once, to its first subscriber; the worker gives the
  // second one the last board as it subscribes (load() waits for it).
  const board = (lines: any[]) =>
    lines.some(
      (m) => m.type === "line" && JSON.parse(m.text).event === "board"
    );
  port1.postMessage({
    type: "line",
    text: JSON.stringify({ op: "subscribe", lazy: true, id: "first" }),
  });
  for (let i = 0; i < 50 && !board(heard); i += 1) {
    await Bun.sleep(100);
  }
  expect(board(heard)).toBe(true);
  const second = new MessageChannel();
  serve(second.port2);
  const heard2: any[] = [];
  second.port1.onmessage = (event) => heard2.push(event.data);
  second.port1.start();
  second.port1.postMessage({ type: "open" });
  for (let i = 0; i < 20 && !heard2.some((m) => m.type === "up"); i += 1) {
    await Bun.sleep(50);
  }
  second.port1.postMessage({
    type: "line",
    text: JSON.stringify({ op: "subscribe", lazy: true, id: "second" }),
  });
  for (let i = 0; i < 50 && !board(heard2); i += 1) {
    await Bun.sleep(100);
  }
  expect(board(heard2)).toBe(true);
  second.port1.postMessage({ type: "close" });
  port1.postMessage({ type: "close" });
  joinedKey = joined.publicKey;
}, 60_000);

// /diag's Link checks, on the joined browser: the link opened as the app opens it (here, this tab's own: bun has no
// SharedWorker), and each first-screen op answered through it.
test("/diag's Link checks pass on a joined browser", async () => {
  const { link } = await import("../src/lib/diag");
  const lines = await link();
  expect(lines.filter((l) => l.ok === false)).toEqual([]);
  expect(lines.map((l) => l.name)).toEqual([
    "Link: the pairing",
    "Link: runs in",
    "Link: opened",
    "Link: hello",
    "Link: list",
    "Link: workspaces",
    "Link: subscribe",
    "Link: the board (subscribe's first event)",
    "Link: devices",
  ]);
}, 60_000);

// A SharedWorker that works, as desktop browsers have it: its far side the real link code (remote-link.ts serve), which
// sees the pairing; and one that won't start, which leaves the link to the tab.
test("a worker that sees the pairing runs the link; one that won't start leaves it to the tab", async () => {
  const { link } = await import("../src/lib/diag");
  const { PROBE } = await import("../src/lib/remote");
  const { serve } = await import("../src/lib/remote-link");
  class Worker {
    port: MessagePort;
    constructor() {
      const { port1, port2 } = new MessageChannel();
      serve(port2);
      this.port = port1;
    }
  }
  Object.assign(globalThis, { SharedWorker: Worker });
  Object.assign(PROBE, { ms: 2000, inTab: null });
  let lines = await link();
  expect(lines.filter((l) => l.ok === false)).toEqual([]);
  expect(lines.find((l) => l.name === "Link: runs in")?.said).toBe(
    "the SharedWorker (shared by this browser's tabs)"
  );
  Object.assign(globalThis, {
    SharedWorker: class {
      constructor() {
        throw new Error("SecurityError");
      }
    },
  });
  Object.assign(PROBE, { inTab: null });
  lines = await link();
  expect(lines.filter((l) => l.ok === false)).toEqual([]);
  expect(lines.find((l) => l.name === "Link: runs in")?.said).toBe(
    "this tab (the worker didn't start: SecurityError)"
  );
}, 60_000);

// Chrome on iOS (WKWebView): a SharedWorker that doesn't see the tab's storage, or one that never answers. The link
// runs in the tab instead, and says why.
test("a worker without the pairing, then one that never answers: the link runs in the tab", async () => {
  const { link } = await import("../src/lib/diag");
  const { PROBE } = await import("../src/lib/remote");
  for (const [pong, why] of [
    [false, "the worker has no pairing"],
    [null, "the worker didn't answer in 0.2 s"],
  ] as const) {
    Object.assign(globalThis, { SharedWorker: fakeSharedWorker(pong) });
    Object.assign(PROBE, { ms: 200, inTab: null });
    const lines = await link();
    expect(lines.filter((l) => l.ok === false)).toEqual([]);
    expect(lines.find((l) => l.name === "Link: runs in")?.said).toBe(
      `this tab (${why})`
    );
    expect(lines.some((l) => l.name === "Link: devices" && l.ok)).toBe(true);
  }
}, 60_000);

// A link refused each time it opens (a worker that says it sees the pairing, then has none): the app counts each try
// and says the link is lost, never Connecting for good. The fake worker stays: no real link is made from here on.
test("a refusal that comes back each time ends as the lost line", async () => {
  const { PROBE } = await import("../src/lib/remote");
  Object.assign(globalThis, {
    SharedWorker: fakeSharedWorker(true),
    location: {
      origin: "https://console.example",
      protocol: "https:",
      host: "console.example",
      hostname: "console.example",
      pathname: "/",
      search: "",
      hash: "",
    },
    document: { visibilityState: "visible", addEventListener: () => undefined },
    window: { addEventListener: () => undefined },
  });
  Object.assign(PROBE, { ms: 200, inTab: null });
  const { linkLost, zero } = await import("../src/lib/zero");
  zero.connect();
  for (let i = 0; i < 150 && !linkLost(zero.state); i += 1) {
    await Bun.sleep(100);
  }
  expect(linkLost(zero.state)).toBe(true);
  expect(zero.state.refused).toBe("This browser has no relay pairing");
  // On the console, the lost line offers Join again (the pairing refused); on any other host, Retry alone.
  const { joinAgain } = await import("../src/lib/zero");
  expect(joinAgain(zero.state)).toBe(false);
  Object.assign(location, { hostname: "console.withzero.dev" });
  expect(joinAgain({ ...zero.state, relayed: false })).toBe(true);
  Object.assign(location, { hostname: "console.example" });
}, 30_000);

// The app itself, in Chrome on iOS: its worker without the pairing, so its link runs in the tab, through the relay to
// the machine, and its first screen comes. Then a link given up on (load's bound) is dropped, not reused: the next
// open makes a new one, and the app is back.
test("the app through the tab's own link: ready with its data; a dropped link is made anew", async () => {
  const { PROBE } = await import("../src/lib/remote");
  const { linkLost, zero } = await import("../src/lib/zero");
  Object.assign(globalThis, { SharedWorker: fakeSharedWorker(false) });
  Object.assign(PROBE, { ms: 200, inTab: null });
  zero.retryNow();
  for (let i = 0; i < 150 && zero.state.status !== "ready"; i += 1) {
    await Bun.sleep(100);
  }
  expect(zero.state.status).toBe("ready");
  expect(zero.state.workspaces.length).toBeGreaterThan(0);
  expect(PROBE.inTab).toBe("the worker has no pairing");

  const { serve } = await import("../src/lib/remote-link");
  const { port1, port2 } = new MessageChannel();
  serve(port2);
  const heard: any[] = [];
  port1.onmessage = (event) => heard.push(event.data);
  port1.start();
  port1.postMessage({ type: "open" });
  for (let i = 0; i < 50 && !heard.some((m) => m.type === "up"); i += 1) {
    await Bun.sleep(50);
  }
  port1.postMessage({ type: "drop" });
  for (let i = 0; i < 50 && !heard.some((m) => m.type === "down"); i += 1) {
    await Bun.sleep(50);
  }
  expect(heard.find((m) => m.type === "down")).toEqual({ type: "down" });
  port1.postMessage({ type: "close" });
  // The app saw it go, and comes back on a new link.
  for (let i = 0; i < 50 && zero.state.status === "ready"; i += 1) {
    await Bun.sleep(20);
  }
  expect(zero.state.status).not.toBe("ready");
  for (
    let i = 0;
    i < 100 && !(zero.state.status === "ready" && !linkLost(zero.state));
    i += 1
  ) {
    await Bun.sleep(100);
  }
  expect(zero.state.status).toBe("ready");
  expect(zero.state.workspaces.length).toBeGreaterThan(0);
  // The app stops here: its retry would meet `forgotten` before the next test's own link does.
  (zero as unknown as { close: () => void }).close();
}, 60_000);

// zerod says `forgotten` (sealed, after the handshake) for a key it doesn't know (c9536229). A zerod from before that
// word closes bare, and then the page keeps its pairing, as a bare close may be a restart or a dropped socket:
// ZERO_FORGOTTEN=0 checks that against such a zerod.
test("a joined browser the Mac removes: its pairing goes only on zerod's word", async () => {
  const { FORGOTTEN, pairing, serve } = await import("../src/lib/remote-link");
  expect(joinedKey).not.toBe("");
  await call("removeDevice", { key: joinedKey });
  // zerod closes the removed browser's live link (the first test's, still up in this worker): its end first.
  await Bun.sleep(1000);
  const { port1, port2 } = new MessageChannel();
  serve(port2);
  const heard: any[] = [];
  port1.onmessage = (event) => heard.push(event.data);
  port1.start();
  port1.postMessage({ type: "open" });
  for (
    let i = 0;
    i < 100 && !heard.some((m) => m.type === "down" || m.type === "up");
    i += 1
  ) {
    await Bun.sleep(100);
  }
  const said = process.env.ZERO_FORGOTTEN !== "0";
  expect(heard.find((m) => m.type === "down" || m.type === "up")).toEqual(
    said ? { type: "down", refused: FORGOTTEN } : { type: "down" }
  );
  expect((await pairing.read())?.publicKey).toBe(said ? undefined : joinedKey);
}, 30_000);
