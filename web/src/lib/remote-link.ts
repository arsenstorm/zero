// The browser's one link to zero-beta through a relay (web/PROTOCOL.md, "Through a relay"): a WebSocket to the relay's
// /phone side, Noise_XX in web/noise's wasm, then the same JSON lines as /ws. It runs in a SharedWorker, so a browser
// holds one link (the relay counts each against its cap of phones), or in the tab where there is none. Tabs reach it
// through MessagePorts: their request ids are mapped to the link's own, answers go back to the tab that asked, and
// events go to every tab.

import { browserName } from "./browser-name";

// A relay pairing, as kept in IndexedDB (zero / keys / "relay"): zero-beta's relay, id and key (pinned), this
// browser's X25519 key (its private half wrapped, `wrap`; one kept before the wrap is a plain non-extractable
// `privateKey`, still read as it is: the wasm is given only its public half and one DH), and the pairing code until
// zero-beta has taken it. While a new link pairs, the pairing that worked before it is kept as
// `previous`: a code refused gives it back, never drops it.
export type Pairing = {
  relay: string;
  mac: string;
  macKey: string;
  wrap?: Wrapped;
  privateKey?: CryptoKey;
  publicKey: string;
  code?: string;
  // The code it was paired by, once taken: that link opened again is this pairing, not a new one.
  pairedBy?: string;
  previous?: Pairing;
};

// Tab to link, and back.
export type ToLink = { type: "open" } | { type: "line"; text: string } | { type: "close" };
export type FromLink = { type: "up" } | { type: "line"; text: string } | { type: "down"; refused?: string };

const STORE = "relay";

function db(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("zero", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("keys");
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

/** The request's result once its transaction is committed: a page that navigates on the request's success alone can
 * leave with the write undone (WebKit aborts it). */
export function committed<T>(tx: IDBTransaction, request: IDBRequest): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    tx.oncomplete = () => resolve(request.result as T);
    tx.onabort = tx.onerror = () => reject(request.error ?? tx.error ?? new Error("The browser's storage didn't keep it"));
  });
}

async function run<T>(mode: IDBTransactionMode, act: (store: IDBObjectStore) => IDBRequest): Promise<T> {
  const open = await db();
  const tx = open.transaction("keys", mode);
  return committed<T>(tx, act(tx.objectStore("keys"))).finally(() => open.close());
}

export const pairing = {
  // `read` says why a read failed; `get` takes that as none.
  read: () => run<Pairing | undefined>("readonly", (store) => store.get(STORE)),
  get: () => pairing.read().catch(() => undefined),
  put: (value: Pairing) => run<void>("readwrite", (store) => store.put(value, STORE)),
  remove: () => run<void>("readwrite", (store) => store.delete(STORE)).catch(() => {}),
};

/**
 * The X25519 private key as kept: WebKit gives an X25519 CryptoKey back from IndexedDB as null (bug 328001, fixed in
 * WebKit 2026-11-09, in no iPhone yet), so it is kept wrapped (pkcs8, AES-GCM) under a non-extractable AES-GCM key,
 * which every browser keeps. At rest as safe as a stored non-extractable key: no key in the clear.
 */
export type Wrapped = { aes: CryptoKey; iv: Uint8Array<ArrayBuffer>; wrapped: ArrayBuffer };

const base64 = (buffer: ArrayBuffer) => btoa(String.fromCharCode(...new Uint8Array(buffer)));

/**
 * A new X25519 key: its public half, its private half wrapped, and a non-extractable handle on it to use now. The
 * extractable handle only ever goes to wrapKey, then is dropped: its bytes never reach this page.
 */
export async function newKey(): Promise<{ publicKey: string; wrap: Wrapped; privateKey: CryptoKey }> {
  let made: CryptoKeyPair;
  try {
    made = (await crypto.subtle.generateKey({ name: "X25519" }, true, ["deriveBits"])) as CryptoKeyPair;
  } catch {
    throw new Error("This browser can't make a key Zero needs (X25519): open the page in a current Chrome, Firefox or Safari.");
  }
  const aes = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, ["wrapKey", "unwrapKey"]);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const wrap = { aes, iv, wrapped: await crypto.subtle.wrapKey("pkcs8", made.privateKey, aes, { name: "AES-GCM", iv }) };
  return { publicKey: base64(await crypto.subtle.exportKey("raw", made.publicKey)), wrap, privateKey: await unwrapped(wrap) };
}

const unwrapped = ({ aes, iv, wrapped }: Wrapped) =>
  crypto.subtle.unwrapKey("pkcs8", wrapped, aes, { name: "AES-GCM", iv }, { name: "X25519" }, false, ["deriveBits"]);

/** The pairing's private key, not extractable: unwrapped, or as kept before the wrap. */
export async function privateKeyOf(kept: Pairing): Promise<CryptoKey> {
  if (kept.wrap) return unwrapped(kept.wrap);
  if (kept.privateKey instanceof CryptoKey) return kept.privateKey;
  throw new Error("This browser's pairing has no key");
}

const KEEP = "This browser couldn't keep the key it joined with, so it can't stay in";

/** Said first wherever a browser would pair or join, when canKeep says no. */
export const CANT_KEEP = "This browser can't keep Zero's key, so it can't stay paired with your machines.";

// canKeep's throwaway entry, beside the pairing.
const SCRATCH = "keep-test";
const scratch = {
  put: (value: Pairing) => run<void>("readwrite", (store) => store.put(value, SCRATCH)),
  read: () => run<Pairing | undefined>("readonly", (store) => store.get(SCRATCH)),
  remove: () => run<void>("readwrite", (store) => store.delete(SCRATCH)).catch(() => {}),
};

/**
 * Whether this browser keeps a key at all, before anyone signs in or pairs: a throwaway one kept, read back, used and
 * dropped, the way a pairing is kept (wrapped). The test decides, never the browser's name. One that
 * hangs past 3 s keeps none.
 */
export async function canKeep(store: Pick<typeof pairing, "put" | "read" | "remove"> = scratch): Promise<boolean> {
  try {
    const { publicKey, wrap } = await newKey();
    const late = new Promise<string>((done) => setTimeout(() => done("late"), 3000));
    return (await Promise.race([keep({ relay: "", mac: "", macKey: "", publicKey, wrap }, store), late])) === null;
  } catch {
    return false;
  } finally {
    // Not waited for: storage that hung above would hang here too.
    void store.remove();
  }
}

let keeps: Promise<boolean> | null = null;
/** canKeep, once a page. */
export const keepsKeys = () => (keeps ??= canKeep());

// The key kept works: unwrapped (or as kept before the wrap), one X25519 with its own public half.
async function usable(kept: Pairing) {
  const own = await crypto.subtle.importKey("raw", bytes(kept.publicKey), { name: "X25519" }, false, []);
  return (await crypto.subtle.deriveBits({ name: "X25519", public: own }, await privateKeyOf(kept), 256)).byteLength === 32;
}

/**
 * A join's pairing kept, then read back with its key used, before anything relies on it: null once it is, else why
 * not. WebKit, as Chrome on iPhone has it, can take the write and give nothing back, without an error.
 */
export async function keep(value: Pairing, store: Pick<typeof pairing, "put" | "read"> = pairing): Promise<string | null> {
  try {
    await store.put(value);
    const back = await store.read();
    if (back?.publicKey === value.publicKey && (await usable(back).catch(() => false))) return null;
    return `${KEEP}: its storage gave it back ${back ? "changed" : "empty"}`;
  } catch (error) {
    return `${KEEP}: ${error instanceof Error ? error.message : String(error)}`;
  }
}

const bytes = (text: string) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));

// The wasm, fetched once; an instance of it per link (it keeps one session).
// ponytail: new URL so a build without web/noise/out still builds; pairing through a relay then says it can't.
const wasm = new URL("../../noise/out/zero_noise.wasm", import.meta.url);
let module: Promise<WebAssembly.Module> | null = null;

export type Exports = {
  memory: WebAssembly.Memory;
  alloc(len: number): number;
  noise_out(): number;
  noise_start(publicKey: number, ephemeral: number, pinned: number): number;
  noise_second(at: number, len: number): number;
  noise_third(se: number, at: number, len: number): number;
  noise_seal(at: number, len: number): number;
  noise_open(at: number, len: number): number;
  // A join (join.ts): the admit key, P and the code stay inside the wasm.
  noise_join_start(publicKey: number, ephemeral: number, pinned: number, network: number, way: number): number;
  noise_join_second(at: number, len: number): number;
  noise_join_third(se: number, name: number, nameLen: number, symbols: number, symbolsLen: number): number;
  noise_join_code(): number;
  noise_join_endorsed(at: number, len: number): number;
};

export async function session(): Promise<Exports> {
  module ??= fetch(wasm)
    .then((response) => (response.ok ? response.arrayBuffer() : Promise.reject(new Error("No Noise wasm here"))))
    .then((buffer) => WebAssembly.compile(buffer));
  return (await WebAssembly.instantiate(await module, {})).exports as unknown as Exports;
}

class Link {
  up = false;
  private socket: WebSocket | null = null;
  private x: Exports | null = null;
  private next = 0;
  // The link's request id to the tab's port and its own id.
  private asked = new Map<number, { port: MessagePort; id: unknown }>();

  constructor(private readonly tell: (message: FromLink, to?: MessagePort) => void) {}

  private put(data: Uint8Array) {
    const x = this.x!;
    const at = x.alloc(Math.max(data.length, 1));
    new Uint8Array(x.memory.buffer, at, data.length).set(data);
    return [at, data.length] as const;
  }

  private out(len: number) {
    if (len < 0) return null;
    return new Uint8Array(this.x!.memory.buffer, this.x!.noise_out(), len).slice();
  }

  // `bare`: the hello without the code, by the key alone (a second try, below).
  async open(bare = false) {
    const kept = await pairing.read().catch((error: Error) => error);
    if (kept instanceof Error) return this.down(`This browser couldn't read its pairing: ${kept.message}`);
    if (!kept) return this.down("This browser has no relay pairing");
    // Final, said on the Pair screen: a key that won't unwrap won't later either.
    const key = await privateKeyOf(kept).catch((error: Error) => error);
    if (key instanceof Error) return this.down(`This browser couldn't use the key it paired with: ${key.message}`);
    try {
      this.x = await session();
    } catch (error) {
      return this.down(String(error));
    }
    const socket = new WebSocket(`${kept.relay}/phone/${kept.mac}`);
    socket.binaryType = "arraybuffer";
    this.socket = socket;
    let step = 0;
    const hello = new TextEncoder().encode(JSON.stringify({ name: browserName(navigator.userAgent), kind: "browser", ...(kept.code && !bare ? { code: kept.code } : {}) }));
    socket.onopen = () => {
      const [publicKey] = this.put(bytes(kept.publicKey));
      const [ephemeral] = this.put(crypto.getRandomValues(new Uint8Array(32)));
      const [pinned] = this.put(bytes(kept.macKey));
      socket.send(this.out(this.x!.noise_start(publicKey, ephemeral, pinned))!);
    };
    socket.onmessage = async (event) => {
      const frame = new Uint8Array(event.data as ArrayBuffer);
      if (step === 0) {
        step = 1;
        const re = this.out(this.x!.noise_second(...this.put(frame)));
        if (!re) return this.down("That isn't the Zero this browser paired with", kept);
        const theirs = await crypto.subtle.importKey("raw", re, { name: "X25519" }, false, []);
        const se = new Uint8Array(await crypto.subtle.deriveBits({ name: "X25519", public: theirs }, key, 256));
        socket.send(this.out(this.x!.noise_third(this.put(se)[0], ...this.put(hello)))!);
        // Paired once zero-beta answers: it closes a link it won't serve without a word.
        step = 2;
        return this.say({ id: 0, op: "hello" });
      }
      if (!frame.length) return;
      const n = this.x!.noise_open(...this.put(frame));
      if (n === -2) return;
      const line = this.out(n);
      if (!line) return socket.close();
      this.heard(new TextDecoder().decode(line), kept);
    };
    // Closed once up: the link just ended (the relay's idle close, sleep, zero-beta stopping), and comes back by the
    // key. Closed before zero-beta answered, a code offered: either the code wasn't taken, or the link ended after
    // zero-beta took it. One more try by the key alone tells which; only then is the code refused.
    socket.onclose = () => {
      if (this.ended || this.socket !== socket) return;
      const pairing = !this.up && step === 2 && !!kept.code;
      if (pairing && !bare) return void this.open(true);
      this.down(pairing ? "Zero didn't take that pair link: it was used, or has expired" : undefined, kept);
    };
  }

  private async heard(text: string, kept: Pairing) {
    let message: Record<string, unknown>;
    try {
      message = JSON.parse(text);
    } catch {
      return;
    }
    if (message.id === 0 && !this.up) {
      this.up = true;
      if (kept.code) await settled(kept);
      return this.tell({ type: "up" });
    }
    const asked = typeof message.id === "number" ? this.asked.get(message.id) : undefined;
    if (asked) {
      this.asked.delete(message.id as number);
      return this.tell({ type: "line", text: JSON.stringify({ ...message, id: asked.id }) }, asked.port);
    }
    if (typeof message.event === "string") this.tell({ type: "line", text });
  }

  private say(request: Record<string, unknown>) {
    const all = this.out(this.x!.noise_seal(...this.put(new TextEncoder().encode(JSON.stringify(request)))));
    if (!all) return this.socket?.close();
    const view = new DataView(all.buffer);
    for (let at = 0; at < all.length; ) {
      const n = view.getUint32(at);
      this.socket?.send(all.slice(at + 4, at + 4 + n));
      at += 4 + n;
    }
  }

  // A tab's request, its id swapped for the link's.
  ask(port: MessagePort, text: string) {
    let request: Record<string, unknown>;
    try {
      request = JSON.parse(text);
    } catch {
      return;
    }
    if (!this.up) return;
    const id = ++this.next;
    this.asked.set(id, { port, id: request.id });
    this.say({ ...request, id });
  }

  private ended = false;

  // Gone: every tab told. A refused code, or no pairing, is final: the tabs are told why. A link that was up just
  // comes back later. A refused code takes back only that code's pairing, giving back the one before it (refused).
  private down(refused?: string, kept?: Pairing) {
    if (this.ended) return;
    this.ended = true;
    const final = !!refused && !this.up && (!kept || !!kept.code);
    this.socket?.close();
    const told = () => this.tell({ type: "down", refused: final ? refused : undefined });
    if (final && kept) void refusedCode(kept).finally(told);
    else told();
  }
}

// The code taken: the pairing kept without it (and without the one before), if it is still this one.
async function settled(kept: Pairing) {
  const now = await pairing.get();
  if (now?.publicKey === kept.publicKey && now.code) await pairing.put({ ...now, code: undefined, pairedBy: now.code, previous: undefined });
}

// The code refused: its pairing goes, and the one that worked before it comes back. A pairing already settled (by
// another tab's link, say) stays.
async function refusedCode(kept: Pairing) {
  const now = await pairing.get();
  if (now?.publicKey !== kept.publicKey || !now.code) return;
  await (now.previous ? pairing.put(now.previous) : pairing.remove());
}

const ports = new Set<MessagePort>();
let link: Link | null = null;

const tell = (message: FromLink, to?: MessagePort) => {
  if (message.type === "down") link = null;
  for (const port of to ? [to] : ports) port.postMessage(message);
};

// A tab's port: it asks to open (the link, if it isn't up already), sends lines, and closes.
// ponytail: a tab closed without saying so keeps its port in `ports`; a few dead ports cost nothing.
export function serve(port: MessagePort) {
  ports.add(port);
  port.onmessage = (event: MessageEvent<ToLink>) => {
    const message = event.data;
    if (message.type === "close") return void ports.delete(port);
    if (message.type === "line") return link?.ask(port, message.text);
    if (link?.up) return port.postMessage({ type: "up" } satisfies FromLink);
    if (!link) {
      link = new Link(tell);
      void link.open();
    }
  };
  port.start();
}
