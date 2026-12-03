// The join by the Secret Key, then the later re-link, with the browser's key kept wrapped, against a real zero-beta
// and relay (run by wrapped-join.sh; no browser). This bun's IndexedDB gives a plain X25519 key back as null, as WebKit
// does today (bug 328001), so the page's own probe picks the wrapped key: nothing forces it.
import { expect, test } from "bun:test";

// --- The page's storage, as WebKit has it ---

const isX25519 = (value: unknown): boolean =>
  value instanceof CryptoKey ? value.algorithm.name === "X25519" : !!value && typeof value === "object" && Object.values(value).some(isX25519);

// A minimal IndexedDB: one store per database, events after the call as a browser fires them. A record holding an
// X25519 CryptoKey anywhere reads back as null (WebKit's readOKPKey refuses it, and the whole read fails quietly).
function webkitIndexedDB() {
  const stores = new Map<string, Map<IDBValidKey, unknown>>();
  const later = (run: () => void) => setTimeout(run, 0);
  const request = <T>(result: () => T) => {
    const r: { result?: T; error: null; onsuccess?: () => void; onerror?: () => void; onupgradeneeded?: () => void } = { error: null };
    return r;
  };
  return {
    open(name: string) {
      const r = request(() => null) as ReturnType<typeof request> & { result?: unknown };
      later(() => {
        const fresh = !stores.has(name);
        const db = {
          createObjectStore: () => stores.set(name, new Map()),
          close: () => {},
          transaction() {
            const tx: { oncomplete?: () => void; onabort?: () => void; onerror?: () => void; objectStore: () => unknown } = {
              objectStore: () => {
                const store = stores.get(name)!;
                const act = (run: () => unknown) => {
                  const q = request(() => null) as { result?: unknown; onsuccess?: () => void };
                  later(() => {
                    q.result = run();
                    q.onsuccess?.();
                    later(() => tx.oncomplete?.());
                  });
                  return q;
                };
                return {
                  get: (key: IDBValidKey) => act(() => (isX25519(store.get(key)) ? null : store.get(key))),
                  put: (value: unknown, key: IDBValidKey) => act(() => void store.set(key, value)),
                  delete: (key: IDBValidKey) => act(() => void store.delete(key)),
                };
              },
            };
            return tx;
          },
        };
        r.result = db;
        if (fresh) r.onupgradeneeded?.();
        r.onsuccess?.();
      });
      return r;
    },
    raw: (name: string) => stores.get(name),
  };
}

const idb = webkitIndexedDB();
const kept = new Map<string, string>();
Object.assign(globalThis, {
  indexedDB: idb,
  localStorage: { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v), removeItem: (k: string) => void kept.delete(k) },
});

// --- zero-beta's own page: this test pairs on it first, as the Mac's page does, to set the Secret Key ---

const page = process.env.ZERO_PAGE!;
// The page's own name: zero-beta pairs only a page served under it (web.rs NAME).
const origin = page.replace("127.0.0.1", "zero.localhost");
const b64 = (bytes: ArrayBuffer) => btoa(String.fromCharCode(...new Uint8Array(bytes)));

async function onPage(): Promise<(op: string, fields?: Record<string, unknown>) => Promise<any>> {
  const pair = (await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, false, ["sign"])) as CryptoKeyPair;
  const key = b64(await crypto.subtle.exportKey("raw", pair.publicKey));
  const paired = await fetch(`${page}/pair`, { method: "POST", headers: { "content-type": "application/json", origin }, body: JSON.stringify({ code: process.env.ZERO_CODE, key, name: "wrapped-join check" }) });
  expect(paired.status).toBe(200);
  const socket = new WebSocket(`${page.replace("http", "ws")}/ws`, { headers: { origin } } as never);
  const waiting = new Map<number, (m: any) => void>();
  let next = 0;
  await new Promise<void>((authed, failed) => {
    socket.onmessage = async (event) => {
      const message = JSON.parse(String(event.data));
      if (message.event === "challenge") {
        const signed = await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, pair.privateKey, new TextEncoder().encode(`zero web auth v1\n${origin}\n${message.challenge}`));
        socket.send(JSON.stringify({ op: "auth", key, signature: b64(signed) }));
      } else if (message.event === "authed") authed();
      else if (message.event === "refused") failed(new Error(message.error));
      else waiting.get(message.id)?.(message);
    };
  });
  return (op, fields = {}) =>
    new Promise((answered, failed) => {
      const id = ++next;
      waiting.set(id, (m) => (m.ok ? answered(m.result) : failed(new Error(m.error))));
      socket.send(JSON.stringify({ ...fields, op, id }));
    });
}

// What the first test leaves for the second: the page's socket to the Mac, and the joined browser's key.
let call: Awaited<ReturnType<typeof onPage>>;
let joinedKey = "";

test("a browser that loses a plain X25519 key joins with it wrapped, and links again with it after the navigation", async () => {
  const { keepsPlain, pairing, privateKeyOf, serve } = await import("../src/lib/remote-link");
  const { joinByKey } = await import("../src/lib/join");
  const { endorsement, makeSecretKey, symbolsOf } = await import("../src/lib/secret-key");

  // The probe, on this storage: a plain key is lost, so the page wraps.
  expect(await keepsPlain()).toBe(false);

  // The Mac's side: its machine record, and a Secret Key kept there (as the account page sets it).
  call = await onPage();
  const challenge = b64(crypto.getRandomValues(new Uint8Array(32)).buffer).replace(/[^0-9a-f]/gi, "").padEnd(64, "0").slice(0, 64).toLowerCase();
  const machine = await call("accountStatement", { origin: page, email: "check@example.com", challenge });
  const shown = makeSecretKey();
  await call("accountSecretKey", { ...(await endorsement(symbolsOf(shown)!, machine.signing)), email: "check@example.com" });

  // The join, through the relay, as join.ts makes it on the Join screen.
  await joinByKey({ signing: machine.signing, noise: machine.noise, relay: machine.relay, mac: machine.mac }, shown);
  const joined = await pairing.read();
  expect(joined?.wrap?.aes).toBeInstanceOf(CryptoKey);
  expect(joined?.wrap?.aes.extractable).toBe(false);
  expect(joined?.privateKey).toBeUndefined();
  expect((await privateKeyOf(joined!)).extractable).toBe(false);
  const devices = (await call("devices")) as { key: string; kind: string; level: string }[];
  expect(devices.find((d) => d.key === joined!.publicKey)).toMatchObject({ kind: "browser", level: "work" });

  // After the navigation: the page's link, from what was kept (the key unwrapped), up and answering.
  const { port1, port2 } = new MessageChannel();
  serve(port2);
  const heard: any[] = [];
  port1.onmessage = (event) => heard.push(event.data);
  port1.start();
  port1.postMessage({ type: "open" });
  for (let i = 0; i < 100 && !heard.some((m) => m.type === "up" || m.type === "down"); i++) await Bun.sleep(100);
  expect(heard.find((m) => m.type === "up" || m.type === "down")).toEqual({ type: "up" });
  port1.postMessage({ type: "line", text: JSON.stringify({ op: "devices", id: "mine" }) });
  for (let i = 0; i < 50 && !heard.some((m) => m.type === "line"); i++) await Bun.sleep(100);
  const answer = JSON.parse(heard.find((m) => m.type === "line").text);
  expect(answer).toMatchObject({ id: "mine", ok: true });
  expect(answer.result.find((d: { you: boolean }) => d.you).key).toBe(joined!.publicKey);
  port1.postMessage({ type: "close" });
  joinedKey = joined!.publicKey;
}, 60_000);

// zerod says `forgotten` (sealed, after the handshake) for a key it doesn't know; a zero-beta from before that word closes
// bare, and then the page keeps its pairing: a bare close may be a restart or a dropped socket. ZERO_FORGOTTEN=1: the
// zero-beta run says the word.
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
  for (let i = 0; i < 100 && !heard.some((m) => m.type === "down" || m.type === "up"); i++) await Bun.sleep(100);
  const said = process.env.ZERO_FORGOTTEN === "1";
  expect(heard.find((m) => m.type === "down" || m.type === "up")).toEqual(said ? { type: "down", refused: FORGOTTEN } : { type: "down" });
  expect((await pairing.read())?.publicKey).toBe(said ? undefined : joinedKey);
}, 30_000);
