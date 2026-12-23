// The browser's one link to zerod through a relay (web/PROTOCOL.md, "Through a relay"): a WebSocket to the relay's
// /phone side, Noise_XX in web/noise's wasm, then the same JSON lines as /ws. It runs in a SharedWorker, so a browser
// holds one link (the relay counts each against its cap of phones), or in the tab where there is none. Tabs reach it
// through MessagePorts: their request ids are mapped to the link's own, answers go back to the tab that asked, and
// events go to every tab.

import { browserName } from "./browser-name";
import { must } from "./must";

const CONSOLE_WITHZERO_DEV = /^console\.withzero\.dev$/u;
const THROUGH_THE_RELAY_ARE = /through the relay are used: .* after 00:00 UTC/u;
const WSS_BETA_RELAY_WITHZERO = /^wss:\/\/beta-relay\.withzero\.dev\b/u;

// The page's own closes, each with its code and words (4000-4099, the words under the 123 bytes a close carries), so
// zerod's log says who let a link go and why: a bare close (1005) can't be told from a reload.
export const CLOSE = {
  start: 4000,
  third: 4001,
  frame: 4002,
  seal: 4003,
  forgotten: 4004,
  limit: 4005,
  down: 4010,
  lastTab: 4011,
  dropped: 4012,
} as const;
const encoder = new TextEncoder();
export function closeWords(reason: string) {
  let words = reason;
  while (encoder.encode(words).length > 123) {
    words = words.slice(0, -1);
  }
  return words;
}
const shut = (
  socket: WebSocket | null | undefined,
  code: number,
  reason: string
) => socket?.close(code, closeWords(reason));

// A relay pairing, as kept in IndexedDB (zero / keys / "relay"): zerod's relay, id and key (pinned), this
// browser's X25519 key (its private half wrapped, `wrap`; one kept before the wrap is a plain non-extractable
// `privateKey`, still read as it is: the wasm is given only its public half and one DH), and the pairing code until
// zerod has taken it. While a new link pairs, the pairing that worked before it is kept as
// `previous`: a code refused gives it back, never drops it.
export interface Pairing {
  code?: string;
  mac: string;
  macKey: string;
  // The code it was paired by, once taken: that link opened again is this pairing, not a new one.
  pairedBy?: string;
  previous?: Pairing;
  privateKey?: CryptoKey;
  publicKey: string;
  relay: string;
  wrap?: Wrapped;
}

// The step for a pairing this browser can't use: a console's browser came in by the Secret Key, any other by a link.
export const again = (hostname: string) =>
  CONSOLE_WITHZERO_DEV.test(hostname)
    ? "Join it again with your Secret Key"
    : "Pair it again";

// Tab to link, and back.
// `ping`: whether this side sees the pairing (a SharedWorker may not see the tab's storage: WKWebView), answered `pong`.
// `drop`: the link itself closed (a tab gave up on it: answers that never came), so the next open makes a new one.
export type ToLink =
  | { type: "open" }
  | { type: "line"; text: string }
  | { type: "close" }
  | { type: "ping" }
  | { type: "drop"; why?: string };
// `limited`: the relay's own words, refusing this Mac's link for the rest of the day (relayLimit). `forgot`: the Mac
// id of a machine that forgot this browser, another kept machine's pairing in use now (the link comes back on it).
export type FromLink =
  | { type: "up" }
  | { type: "line"; text: string }
  | {
      type: "down";
      refused?: string;
      limited?: string;
      forgot?: string;
      // Why it ended, when the relay or the socket said (its close code and words): for /diag and the lost line.
      why?: string;
    }
  | { type: "pong"; paired: boolean };

/** The relay's daily limit (apps/relay/relay.js `spent`, a close 1008 or a text frame): its words, and the next 00:00
 *  UTC they name, when no link is tried. Null for any other words (another 1008: "2 phones at once at most"). */
export function relayLimit(
  said: string,
  now = Date.now()
): { text: string; until: number } | null {
  if (!THROUGH_THE_RELAY_ARE.test(said)) {
    return null;
  }
  const until = new Date(now);
  until.setUTCHours(24, 0, 0, 0);
  return { text: said, until: until.getTime() };
}

/** A socket's close as words: its code, and the relay's reason when it gave one ("10 phones at once at most"). */
export const closedWords = (event: { code: number; reason: string }) =>
  `It closed (${event.code}${event.reason ? `: ${event.reason}` : ""})`;

// A text frame from the relay itself (zerod's are binary, sealed): its limit's words, bare or as `{ limit }`.
const limitIn = (data: string) => {
  try {
    const said = (JSON.parse(data) as { limit?: unknown }).limit;
    return typeof said === "string" ? said : data;
  } catch {
    return data;
  }
};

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
export function committed<T>(
  tx: IDBTransaction,
  request: IDBRequest
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    tx.oncomplete = () => resolve(request.result as T);
    const failed = () =>
      reject(
        request.error ??
          tx.error ??
          new Error("The browser's storage didn't keep it")
      );
    tx.onabort = failed;
    tx.onerror = failed;
  });
}

// One write: the entries put and the keys dropped, in one transaction.
async function write(put: Record<string, unknown>, drop: string[] = []) {
  const open = await db();
  const tx = open.transaction("keys", "readwrite");
  const keys = tx.objectStore("keys");
  let last: IDBRequest | undefined;
  for (const [key, value] of Object.entries(put)) {
    last = keys.put(value, key);
  }
  for (const key of drop) {
    last = keys.delete(key);
  }
  return committed<void>(tx, must(last, "A write")).finally(() => open.close());
}

async function get(key: string): Promise<unknown> {
  const open = await db();
  const tx = open.transaction("keys", "readonly");
  return committed<unknown>(tx, tx.objectStore("keys").get(key)).finally(() =>
    open.close()
  );
}

// The beta relay retired at the cut (2026-12-03): the same Mac, by the same id and key, answers on the production one.
// A pairing kept from before still names it, and the console's CSP refuses it, so it's read as the production relay.
export const moved = (kept: Pairing | undefined): Pairing | undefined =>
  kept && {
    ...kept,
    relay: kept.relay.replace(
      WSS_BETA_RELAY_WITHZERO,
      "wss://relay.withzero.dev"
    ),
    ...(kept.previous && { previous: moved(kept.previous) }),
  };

// Every machine's pairing, by its Mac id, beside the one in use (STORE).
const MANY = "relays";

interface Kv {
  get: (key: string) => Promise<unknown>;
  write: (put: Record<string, unknown>, drop?: string[]) => Promise<void>;
}

/** The pairings: `read` the one in use (the link's), `all` one per machine. A pairing waiting on its code is in use but
 *  not listed until zerod takes it. A browser paired before there were several has its one listed as it is, nothing
 *  rewritten. */
export function storeOf(kv: Kv) {
  // ponytail: read, then written in another transaction; two tabs joining two machines in the same instant can drop
  // one's record (it joins again). One transaction for both when that is seen.
  const many = async () =>
    ((await kv.get(MANY)) as Record<string, Pairing> | undefined) ?? {};
  const read = async () => moved((await kv.get(STORE)) as Pairing | undefined);
  const all = async () => {
    const [now, kept] = await Promise.all([read(), many()]);
    const listed = { ...kept };
    if (now && !now.code) {
      listed[now.mac] = now;
    }
    return Object.values(listed).map((p) => must(moved(p), "A pairing"));
  };
  const store = {
    // `read` says why a read failed; `get` takes that as none.
    read,
    get: () => read().catch(() => undefined),
    all,
    /** In use, and kept as its machine's once it has no code (without the one it replaced). */
    put: async (value: Pairing) =>
      kv.write(
        value.code
          ? { [STORE]: value }
          : {
              [STORE]: value,
              [MANY]: Object.fromEntries(
                [...(await all()), value].map((p) => [
                  p.mac,
                  { ...p, previous: undefined },
                ])
              ),
            }
      ),
    /** Other machines' pairings kept, not put in use: the linked Macs zerod listed. A machine kept already (by its own
     *  pairing, or listed before) is never written over. One read, one write. */
    keepOthers: async (values: Pairing[]) => {
      const [now, kept] = await Promise.all([read(), many()]);
      const fresh = values.filter((v) => v.mac !== now?.mac && !kept[v.mac]);
      if (fresh.length) {
        await kv.write({
          [MANY]: {
            ...kept,
            ...Object.fromEntries(fresh.map((v) => [v.mac, v])),
          },
        });
      }
    },
    /** Another kept machine's pairing in use; the link reads it on its next open. */
    use: async (mac: string) => {
      const kept = (await all()).find((p) => p.mac === mac);
      await kv.write({ [STORE]: must(kept, "That machine's pairing") });
    },
    /** The pairing in use gone, with its machine's record if it is this one; the other machines' stay. Never fails. */
    remove: async () => {
      const [now, kept] = await Promise.all([read(), many()]).catch(
        () => [undefined, {}] as const
      );
      const mine = !!now && kept[now.mac]?.publicKey === now.publicKey;
      const left = { ...kept };
      if (now && mine) {
        delete left[now.mac];
      }
      await kv
        .write(mine ? { [MANY]: left } : {}, [STORE])
        .catch(() => undefined);
    },
  };
  return store;
}

export const pairing = storeOf({ get, write });

/** A linked Mac as zerod's `devices` lists it: its relay id, Noise key (the pin) and relay. */
export interface LinkedRow {
  key: string;
  kind: string;
  mac?: string | null;
  relay?: string | null;
}

/** The linked Macs zerod lists, as pairings by this browser's one key (the one `using` holds): every linked machine
 *  knows it (zerod's G2), so any of them answers when the one in use doesn't. */
export const linkedPairings = (rows: LinkedRow[], using: Pairing): Pairing[] =>
  rows.flatMap(({ kind, mac, key, relay }) =>
    kind === "mac" && mac && relay && mac !== using.mac
      ? [
          {
            relay,
            mac,
            macKey: key,
            publicKey: using.publicKey,
            ...(using.privateKey && { privateKey: using.privateKey }),
            ...(using.wrap && { wrap: using.wrap }),
          },
        ]
      : []
  );

/** The machine to dial after a lost link: the next kept one not tried this round, at once; every one tried, the one
 *  that answered last (else the first) after the backoff, a new round. */
export function nextMachine(
  machines: string[],
  dialled: string[],
  last: string | null
): { mac: string; wait: boolean } {
  const left = machines.find((mac) => !dialled.includes(mac));
  if (left) {
    return { mac: left, wait: false };
  }
  return {
    mac: last && machines.includes(last) ? last : (machines[0] ?? ""),
    wait: true,
  };
}

/**
 * The X25519 private key, wrapped (pkcs8, AES-GCM) under a non-extractable AES-GCM key: only in a browser that loses
 * a plain one (keepsPlain), as WebKit does today (bug 328001: an X25519 CryptoKey comes back from IndexedDB as null;
 * fixed in WebKit 2026-11-09, in no iPhone yet). It is weaker than a plain non-extractable key: any script running in
 * the page's origin can unwrap it as extractable and export the private half for good, where a plain one can only be
 * used while the page runs. The strict CSP (no inline or foreign script) and removing the browser in Devices bound it.
 */
export interface Wrapped {
  aes: CryptoKey;
  iv: Uint8Array<ArrayBuffer>;
  wrapped: ArrayBuffer;
}

const base64 = (buffer: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(buffer)));

/**
 * A new X25519 key: its public half, a non-extractable handle to use now, and what is kept of it. Plain and not
 * extractable wherever the browser keeps that (`plain`, keepsPlain's answer); wrapped only where it doesn't, its
 * extractable handle going only to wrapKey, then dropped.
 */
export async function newKey(
  plain: boolean | Promise<boolean> = keepsPlainHere()
): Promise<{
  publicKey: string;
  privateKey: CryptoKey;
  kept: Pick<Pairing, "privateKey" | "wrap">;
}> {
  const wrapping = !(await plain);
  let made: CryptoKeyPair;
  try {
    made = (await crypto.subtle.generateKey({ name: "X25519" }, wrapping, [
      "deriveBits",
    ])) as CryptoKeyPair;
  } catch (cause) {
    throw new Error(
      "This browser can't make a key Zero needs (X25519): open the page in a current Chrome, Firefox or Safari.",
      { cause }
    );
  }
  const publicKey = base64(
    await crypto.subtle.exportKey("raw", made.publicKey)
  );
  if (!wrapping) {
    return {
      publicKey,
      privateKey: made.privateKey,
      kept: { privateKey: made.privateKey },
    };
  }
  const aes = await crypto.subtle.generateKey(
    { name: "AES-GCM", length: 256 },
    false,
    ["wrapKey", "unwrapKey"]
  );
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const wrap = {
    aes,
    iv,
    wrapped: await crypto.subtle.wrapKey("pkcs8", made.privateKey, aes, {
      name: "AES-GCM",
      iv,
    }),
  };
  return { publicKey, privateKey: await unwrapped(wrap), kept: { wrap } };
}

const unwrapped = ({ aes, iv, wrapped }: Wrapped) =>
  crypto.subtle.unwrapKey(
    "pkcs8",
    wrapped,
    aes,
    { name: "AES-GCM", iv },
    { name: "X25519" },
    false,
    ["deriveBits"]
  );

/** The pairing's private key, not extractable: as kept, or unwrapped. */
export function privateKeyOf(kept: Pairing): Promise<CryptoKey> {
  if (kept.wrap) {
    return unwrapped(kept.wrap);
  }
  if (kept.privateKey instanceof CryptoKey) {
    return Promise.resolve(kept.privateKey);
  }
  return Promise.reject(new Error("This browser's pairing has no key"));
}

const KEEP =
  "This browser couldn't keep the key it joined with, so it can't stay in";

/** Said first wherever a browser would pair or join, when canKeep says no. */
export const FORGOTTEN =
  "Your machine has forgotten this browser: it was removed in Devices, or it joined and didn't come back within 10 minutes. Join or pair it again";
export const CANT_KEEP =
  "This browser can't keep Zero's key, so it can't stay paired with your machines.";

// The probes' throwaway entries, beside the pairing.
const scratch = (name: string) => ({
  put: (value: Pairing) => write({ [name]: value }),
  read: () => get(name) as Promise<Pairing | undefined>,
  remove: () => write({}, [name]).catch(() => undefined),
});
type Scratch = Pick<typeof pairing, "put" | "read" | "remove">;

// A throwaway pairing kept, read back and used, past 3 s with no answer not; its entry dropped either way (not waited
// for: storage that hung would hang there too).
async function tried(
  store: Scratch,
  make: () => Promise<Pairing>
): Promise<boolean> {
  try {
    const late = new Promise<string>((done) =>
      setTimeout(() => done("late"), 3000)
    );
    return (
      (await Promise.race([
        make().then((value) => keep(value, store)),
        late,
      ])) === null
    );
  } catch {
    return false;
  } finally {
    store.remove();
  }
}

/** Whether this browser keeps a plain non-extractable X25519 key (WebKit today doesn't): the probe newKey heeds. */
export function keepsPlain(
  store: Scratch = scratch("plain-test")
): Promise<boolean> {
  return tried(store, async () => {
    const made = (await crypto.subtle.generateKey({ name: "X25519" }, false, [
      "deriveBits",
    ])) as CryptoKeyPair;
    return {
      relay: "",
      mac: "",
      macKey: "",
      publicKey: base64(await crypto.subtle.exportKey("raw", made.publicKey)),
      privateKey: made.privateKey,
    };
  });
}

let plainHere: Promise<boolean> | null = null;
const keepsPlainHere = () => {
  plainHere ??= keepsPlain();
  return plainHere;
};

/**
 * Whether this browser keeps Zero's key at all, before anyone signs in or pairs: a throwaway one kept the way newKey
 * would keep it here, read back, used and dropped. The test decides, never the browser's name.
 */
export const canKeep = (
  store: Scratch = scratch("keep-test"),
  plain: boolean | Promise<boolean> = keepsPlainHere()
) =>
  tried(store, async () => {
    const { publicKey, kept } = await newKey(plain);
    return { relay: "", mac: "", macKey: "", publicKey, ...kept };
  });

let keeps: Promise<boolean> | null = null;
/** canKeep, once a page. */
export const keepsKeys = () => {
  keeps ??= canKeep();
  return keeps;
};

// The key kept works: unwrapped (or as kept before the wrap), one X25519 with its own public half.
async function usable(kept: Pairing) {
  const own = await crypto.subtle.importKey(
    "raw",
    bytes(kept.publicKey),
    { name: "X25519" },
    false,
    []
  );
  return (
    (
      await crypto.subtle.deriveBits(
        { name: "X25519", public: own },
        await privateKeyOf(kept),
        256
      )
    ).byteLength === 32
  );
}

/**
 * A join's pairing kept, then read back with its key used, before anything relies on it: null once it is, else why
 * not. WebKit, as Chrome on iPhone has it, can take the write and give nothing back, without an error.
 */
export async function keep(
  value: Pairing,
  store: Pick<typeof pairing, "put" | "read"> = pairing
): Promise<string | null> {
  try {
    await store.put(value);
    const back = await store.read();
    if (
      back?.publicKey === value.publicKey &&
      (await usable(back).catch(() => false))
    ) {
      return null;
    }
    return `${KEEP}: its storage gave it back ${back ? "changed" : "empty"}`;
  } catch (error) {
    return `${KEEP}: ${error instanceof Error ? error.message : String(error)}`;
  }
}

const bytes = (text: string) =>
  Uint8Array.from(atob(text), (c) => c.charCodeAt(0));

// The wasm, fetched once; an instance of it per link (it keeps one session).
// ponytail: new URL so a build without web/noise/out still builds; pairing through a relay then says it can't.
const wasm = new URL("../../noise/out/zero_noise.wasm", import.meta.url);
/** `make`'s answer, asked for once and kept; one that failed is forgotten, so the next call asks again (a fetch that
 *  failed as the page woke isn't the answer for good). */
export function askedOnce<T>(make: () => Promise<T>): () => Promise<T> {
  let got: Promise<T> | null = null;
  return () => {
    got ??= make().catch((error) => {
      got = null;
      throw error;
    });
    return got;
  };
}

const module = askedOnce(() =>
  fetch(wasm)
    .then((response) =>
      response.ok
        ? response.arrayBuffer()
        : Promise.reject(new Error("No Noise wasm here"))
    )
    .then((buffer) => WebAssembly.compile(buffer))
);

export interface Exports {
  alloc: (len: number) => number;
  memory: WebAssembly.Memory;
  noise_join_code: () => number;
  noise_join_endorsed: (at: number, len: number) => number;
  noise_join_second: (at: number, len: number) => number;
  // A join (join.ts): the admit key, P and the code stay inside the wasm.
  noise_join_start: (
    publicKey: number,
    ephemeral: number,
    pinned: number,
    network: number,
    way: number
  ) => number;
  noise_join_third: (
    se: number,
    name: number,
    nameLen: number,
    symbols: number,
    symbolsLen: number
  ) => number;
  noise_open: (at: number, len: number) => number;
  noise_out: () => number;
  noise_seal: (at: number, len: number) => number;
  noise_second: (at: number, len: number) => number;
  noise_start: (publicKey: number, ephemeral: number, pinned: number) => number;
  noise_third: (se: number, at: number, len: number) => number;
  release: (at: number, len: number) => void;
}

/** `data` written into the wasm for one export `call` (each as its address and length), and given back once it
 *  returns: a link lives for days, and every frame kept would grow the wasm's memory without end. */
export function lend(
  x: Exports,
  data: Uint8Array[],
  call: (...lent: (readonly [number, number])[]) => number
) {
  const lent = data.map((written) => {
    const at = x.alloc(Math.max(written.length, 1));
    new Uint8Array(x.memory.buffer, at, written.length).set(written);
    return [at, written.length] as const;
  });
  try {
    return call(...lent);
  } finally {
    for (const [at, len] of lent) {
      x.release(at, Math.max(len, 1));
    }
  }
}

export async function session(): Promise<Exports> {
  return (await WebAssembly.instantiate(await module(), {}))
    .exports as unknown as Exports;
}

// The inbox's asks after one of zerod's changes to them (zero.ts's own, for the asks a later tab is given).
// ponytail: an ask's output streamed since the snapshot isn't kept; a later tab has it once the ask comes again.
function changedAsks(
  kept: { asks: { id?: unknown }[]; [field: string]: unknown },
  message: Record<string, unknown>
) {
  const { event } = message;
  if (event === "ask") {
    const ask = message.ask as { id?: unknown };
    const there = kept.asks.some((a) => a.id === ask.id);
    return {
      ...kept,
      asks: there
        ? kept.asks.map((a) => (a.id === ask.id ? ask : a))
        : [...kept.asks, ask],
    };
  }
  if (event === "removed") {
    return { ...kept, asks: kept.asks.filter((a) => a.id !== message.ask) };
  }
  if (event === "agents") {
    return {
      ...kept,
      offline: message.offline,
      reachable: message.reachable,
    };
  }
  return kept;
}

/** What zerod keeps per connection, held by every tab on the one link (connection.rs): its subscription, the tasks it
 *  follows whole (`recent` until `leave`) and the tasks whose files it watches. zerod hears a tab's subscribe only for
 *  the first (another starts zerod's afresh, forgetting what the others opened), and a leave or an unwatch only from
 *  the last tab that held it. `pass`: whether a request goes to zerod; false, it's answered here. */
export class Held {
  private readonly started = new Set<unknown>();
  private readonly by = new Map<string, Set<unknown>>();
  // What zerod sends a connection once, as its subscribe and inbox start, given to a later tab instead: the last of
  // each whole-state event, and the inbox's asks kept as each change tells them.
  private readonly last = new Map<string, string>();
  private asks: { asks: { id?: unknown }[]; [field: string]: unknown } | null =
    null;

  pass(port: unknown, request: { op?: unknown; session?: unknown }) {
    const { op, session: task } = request;
    if (op === "subscribe" || op === "inbox") {
      const first = !this.started.has(op);
      this.started.add(op);
      return first;
    }
    if (typeof task !== "string") {
      return true;
    }
    if (op === "recent" || op === "watchFiles") {
      const key = `${op === "recent" ? "open" : "files"} ${task}`;
      const holders = this.by.get(key) ?? new Set();
      this.by.set(key, holders.add(port));
      return op === "recent" || holders.size === 1;
    }
    if (op === "leave" || op === "unwatchFiles") {
      return this.letGo(`${op === "leave" ? "open" : "files"} ${task}`, port);
    }
    return true;
  }

  /** An event zerod sent the link (`text` as it came). */
  heard(message: Record<string, unknown>, text: string) {
    const { event } = message;
    if (event === "board" || event === "uses" || event === "left") {
      this.last.set(event, text);
    } else if (event === "asks") {
      this.asks = {
        ...message,
        asks: (message.asks as { id?: unknown }[] | undefined) ?? [],
      };
    } else if (this.asks) {
      this.asks = changedAsks(this.asks, message);
    }
  }

  /** The lines a later tab's subscribe or inbox is given, as zerod gave the first. */
  replay(op: unknown): string[] {
    if (op === "inbox") {
      return this.asks ? [JSON.stringify(this.asks)] : [];
    }
    return ["board", "uses", "left"].flatMap((e) => this.last.get(e) ?? []);
  }

  /** A tab gone: what only it held, to tell zerod. */
  gone(port: unknown) {
    return [...this.by.keys()].flatMap((key) => {
      const [what, task] = key.split(" ");
      return this.letGo(key, port)
        ? [{ op: what === "open" ? "leave" : "unwatchFiles", session: task }]
        : [];
    });
  }

  // Whether the port was the last to hold it.
  private letGo(key: string, port: unknown) {
    const holders = this.by.get(key);
    if (!holders?.delete(port)) {
      return !holders;
    }
    if (holders.size) {
      return false;
    }
    this.by.delete(key);
    return true;
  }
}

class Link {
  up?: boolean;
  private socket: WebSocket | null = null;
  private x: Exports | null = null;
  private next = 0;
  // The link's request id to the tab's port and its own id.
  private readonly asked = new Map<
    number,
    { port: MessagePort; id: unknown }
  >();

  private readonly tell: (message: FromLink, to?: MessagePort) => void;
  // A second link's machine (sideLink): dialled by its own pairing, and the kept pairings never changed by it.
  private readonly side?: Pairing;

  constructor(
    tell: (message: FromLink, to?: MessagePort) => void,
    side?: Pairing
  ) {
    this.tell = tell;
    this.side = side;
  }

  // The Noise session, there from open() on: every call below runs after it.
  private get noise(): Exports {
    return must(this.x, "The Noise session");
  }

  private out(len: number) {
    if (len < 0) {
      return null;
    }
    const x = this.noise;
    return new Uint8Array(x.memory.buffer, x.noise_out(), len).slice();
  }

  // `bare`: the hello without the code, by the key alone (a second try, below).
  async open(bare = false) {
    const kept =
      this.side ?? (await pairing.read().catch((error: Error) => error));
    // Dropped while it read: a link that never dials (a second relay conn for one browser closes the other).
    if (this.ended) {
      return;
    }
    if (kept instanceof Error) {
      return this.down(
        `This browser couldn't read its pairing: ${kept.message}. ${again(location.hostname)}`
      );
    }
    if (!kept) {
      return this.down("This browser has no relay pairing");
    }
    // Final, said on the Pair screen: a key that won't unwrap won't later either.
    const key = await privateKeyOf(kept).catch((error: Error) => error);
    if (this.ended) {
      return;
    }
    if (key instanceof Error) {
      return this.down(
        `This browser couldn't use the key it paired with: ${key.message}. ${again(location.hostname)}`
      );
    }
    try {
      this.x = await session();
    } catch (error) {
      return this.down(String(error));
    }
    if (this.ended) {
      return;
    }
    const socket = new WebSocket(`${kept.relay}/phone/${kept.mac}`);
    socket.binaryType = "arraybuffer";
    this.socket = socket;
    let step = 0;
    const hello = new TextEncoder().encode(
      JSON.stringify({
        name: browserName(navigator.userAgent),
        kind: "browser",
        ...(kept.code && !bare ? { code: kept.code } : {}),
      })
    );
    socket.onopen = () => {
      const x = this.noise;
      const first = this.out(
        lend(
          x,
          [
            bytes(kept.publicKey),
            crypto.getRandomValues(new Uint8Array(32)),
            bytes(kept.macKey),
          ],
          (publicKey, ephemeral, pinned) =>
            x.noise_start(publicKey[0], ephemeral[0], pinned[0])
        )
      );
      if (!first) {
        return shut(
          socket,
          CLOSE.start,
          "The Noise handshake's first message failed"
        );
      }
      socket.send(first);
    };
    socket.onmessage = async (event) => {
      if (!this.current(socket)) {
        return;
      }
      // The relay's word, never zerod's: its limit ends the link, before or after up; any other isn't for Noise.
      if (typeof event.data === "string") {
        return this.relaySaid(event.data);
      }
      const frame = new Uint8Array(event.data as ArrayBuffer);
      const x = this.noise;
      if (step === 0) {
        step = 1;
        const re = this.out(lend(x, [frame], (f) => x.noise_second(...f)));
        if (!re) {
          return this.down(
            "That isn't the Zero this browser paired with",
            kept
          );
        }
        const theirs = await crypto.subtle.importKey(
          "raw",
          re,
          { name: "X25519" },
          false,
          []
        );
        const se = new Uint8Array(
          await crypto.subtle.deriveBits(
            { name: "X25519", public: theirs },
            key,
            256
          )
        );
        const third = this.out(
          lend(x, [se, hello], (s, h) => x.noise_third(s[0], ...h))
        );
        if (!third) {
          return shut(
            socket,
            CLOSE.third,
            "The Noise handshake's last message failed"
          );
        }
        socket.send(third);
        // Paired once zerod answers: it closes a link it won't serve without a word.
        step = 2;
        return this.say({ id: 0, op: "hello" });
      }
      if (!frame.length) {
        return;
      }
      const n = lend(x, [frame], (f) => x.noise_open(...f));
      if (n === -2) {
        return;
      }
      const line = this.out(n);
      if (!line) {
        return shut(socket, CLOSE.frame, "A frame from Zero didn't open");
      }
      this.heard(new TextDecoder().decode(line), kept);
    };
    // Closed once up: the link just ended (the relay's idle close, sleep, zerod stopping), and comes back by the
    // key. Closed before zerod answered, a code offered: either the code wasn't taken, or the link ended after
    // zerod took it. One more try by the key alone tells which; only then is the code refused.
    // A bare close keeps the pairing whatever its moment (a restart, the relay, a phone's sleep): only zerod's word,
    // `forgotten` (heard), drops it. With a code offered, one more try by the key alone tells a code not taken.
    socket.onclose = (event) => {
      if (this.ended || this.socket !== socket) {
        return;
      }
      if (event.code === 1008 && relayLimit(event.reason)) {
        return this.limit(event.reason);
      }
      const pairingStep = !this.up && step === 2 && !!kept.code;
      if (pairingStep && !bare) {
        this.open(true);
        return;
      }
      this.down(
        pairingStep
          ? "Zero didn't take that pair link: it was used, or has expired"
          : undefined,
        kept,
        closedWords(event)
      );
    };
  }

  private async heard(text: string, kept: Pairing) {
    let message: Record<string, unknown>;
    try {
      message = JSON.parse(text);
    } catch {
      return;
    }
    // zerod's word, sealed after the handshake, for a key it doesn't know: a pair link's code not taken, or this
    // browser removed (in Devices, or a join never seen again).
    if (message.forgotten === true && !this.up) {
      if (kept.code) {
        return this.down(
          "Zero didn't take that pair link: it was used, or has expired",
          kept
        );
      }
      return this.forgotten(kept);
    }
    if (message.id === 0 && !this.up) {
      this.up = true;
      if (kept.code) {
        await settled(kept);
      }
      return this.tell({ type: "up" });
    }
    const asked =
      typeof message.id === "number" ? this.asked.get(message.id) : undefined;
    if (asked) {
      this.asked.delete(message.id as number);
      return this.tell(
        { type: "line", text: JSON.stringify({ ...message, id: asked.id }) },
        asked.port
      );
    }
    if (typeof message.event === "string") {
      this.held.heard(message, text);
      this.tell({ type: "line", text });
    }
  }

  private say(request: Record<string, unknown>) {
    const x = this.noise;
    const all = this.out(
      lend(x, [new TextEncoder().encode(JSON.stringify(request))], (r) =>
        x.noise_seal(...r)
      )
    );
    if (!all) {
      return shut(this.socket, CLOSE.seal, "A request couldn't be sealed");
    }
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
    if (!this.up) {
      return;
    }
    if (!this.held.pass(port, request)) {
      for (const line of this.held.replay(request.op)) {
        port.postMessage({ type: "line", text: line } satisfies FromLink);
      }
      port.postMessage({
        type: "line",
        text: JSON.stringify({ id: request.id, ok: true, result: null }),
      } satisfies FromLink);
      return;
    }
    this.next += 1;
    const id = this.next;
    this.asked.set(id, { port, id: request.id });
    this.say({ ...request, id });
  }

  private readonly held = new Held();

  // A tab gone: zerod lets go of what only it held. Nobody waits on the answers.
  release(port: MessagePort) {
    if (!this.up) {
      return;
    }
    for (const request of this.held.gone(port)) {
      this.next += 1;
      this.say({ ...request, id: this.next });
    }
  }

  // Dropped by a tab (its why, for zerod's log), or let go with the last tab: down for every tab, each opens anew.
  drop(why = "Dropped by a tab", code: number = CLOSE.dropped) {
    this.down(undefined, undefined, undefined, [code, why]);
  }

  private ended?: boolean;

  private relaySaid(data: string) {
    const said = limitIn(data);
    if (relayLimit(said)) {
      this.limit(said);
    }
  }

  // Whether a socket's frames are still this link's: not once it ended or opened another.
  private current(socket: WebSocket) {
    return !this.ended && this.socket === socket;
  }

  // Forgotten by zerod's word: ended at once (its close, just after, says nothing more), then this browser's
  // pairing with that machine goes (if still this one). Another machine kept: in use now, the tabs come back on it,
  // told which forgot. None: every tab told why.
  private forgotten(kept: Pairing) {
    if (this.ended) {
      return;
    }
    this.ended = true;
    shut(
      this.socket,
      CLOSE.forgotten,
      "Zero doesn't know this browser any more"
    );
    if (this.side) {
      return this.tell({ type: "down", refused: FORGOTTEN });
    }
    nextAfter(kept).then((next) =>
      this.tell(
        next
          ? { type: "down", forgot: kept.mac }
          : { type: "down", refused: FORGOTTEN }
      )
    );
  }

  // Refused by the relay for the day: every tab told its words; the pairing holds.
  private limit(said: string) {
    if (this.ended) {
      return;
    }
    this.ended = true;
    shut(this.socket, CLOSE.limit, `The relay's limit: ${said}`);
    this.tell({ type: "down", limited: said });
  }

  // Gone: every tab told. A refused code, or no pairing, is final: the tabs are told why. A link that was up just
  // comes back later. A refused code takes back only that code's pairing, giving back the one before it (refused).
  private down(
    refused?: string,
    kept?: Pairing,
    why?: string,
    // The close's code and words, for zerod's log (relay a1454ece): who let the link go and why.
    close: [number, string] = [CLOSE.down, refused ?? why ?? "The link ended"]
  ) {
    if (this.ended) {
      return;
    }
    this.ended = true;
    const final = !!refused && !this.up && (!kept || !!kept.code);
    shut(this.socket, ...close);
    const told = () =>
      this.tell({
        type: "down",
        refused: final ? refused : undefined,
        why: why ?? refused,
      });
    if (final && kept) {
      refusedCode(kept).finally(told);
    } else {
      told();
    }
  }
}

// A forgotten pairing gone (if still the one in use), then the next machine kept put in use: whether there was one.
async function nextAfter(kept: Pairing): Promise<boolean> {
  try {
    const now = await pairing.get();
    // Gone already, or another in use (a tab switched): nothing to drop here.
    if (now?.publicKey !== kept.publicKey) {
      return !!now;
    }
    await pairing.remove();
    const [next] = await pairing.all();
    if (next) {
      await pairing.use(next.mac);
    }
    return !!next;
  } catch {
    return false;
  }
}

// The code taken: the pairing kept without it (and without the one before), if it is still this one.
async function settled(kept: Pairing) {
  const now = await pairing.get();
  if (now?.publicKey === kept.publicKey && now.code) {
    await pairing.put({
      ...now,
      code: undefined,
      pairedBy: now.code,
      previous: undefined,
    });
  }
}

// The code refused: its pairing goes, and the one that worked before it comes back. A pairing already settled (by
// another tab's link, say) stays.
async function refusedCode(kept: Pairing) {
  const now = await pairing.get();
  if (now?.publicKey !== kept.publicKey || !now.code) {
    return;
  }
  await (now.previous ? pairing.put(now.previous) : pairing.remove());
}

// What serve needs of a link: made with how it tells the tabs, opened, asked, dropped, and whether it is up.
export interface Linking {
  ask: (port: MessagePort, text: string) => void;
  drop: (why?: string, code?: number) => void;
  open: () => void;
  release?: (port: MessagePort) => void;
  readonly up?: boolean;
}
type MakeLink = (
  tell: (message: FromLink, to?: MessagePort) => void
) => Linking;

// The answer to a tab's request while no link is up: never dropped in silence (the page would wait for good).
const NOT_UP = "Not connected to Zero";
const unanswered = (port: MessagePort, text: string) => {
  let id: unknown;
  try {
    ({ id } = JSON.parse(text) as { id?: unknown });
  } catch {
    return;
  }
  if (id !== undefined) {
    port.postMessage({
      type: "line",
      text: JSON.stringify({ id, ok: false, error: NOT_UP }),
    } satisfies FromLink);
  }
};

/** The SharedWorker's side: one link for every tab. Only the current link speaks: a link dropped while it opened, or
 *  replaced, is never heard again (it can't mark the tabs up, and its end doesn't end the one after it). `made` is the
 *  link's maker, for tests. */
export function linker(make: MakeLink = (tell) => new Link(tell)) {
  const ports = new Set<MessagePort>();
  let link: Linking | null = null;
  const start = () => {
    const made = make((message, to) => {
      if (link !== made) {
        return;
      }
      if (message.type === "down") {
        link = null;
      }
      for (const port of to ? [to] : ports) {
        port.postMessage(message);
      }
    });
    link = made;
    made.open();
  };
  const ping = (port: MessagePort) => {
    const pong = (paired: boolean) =>
      port.postMessage({ type: "pong", paired } satisfies FromLink);
    pairing.read().then(
      (kept) => pong(!!kept),
      () => pong(false)
    );
  };
  const line = (port: MessagePort, text: string) =>
    link?.up ? link.ask(port, text) : unanswered(port, text);
  // Given up on by a tab: gone here first, every tab told, then the link let go. A link stuck inside its open (a read
  // or a socket that never answers) never says down itself, and would be the one every later open waited on.
  const dropped = (why?: string) => {
    const was = link;
    link = null;
    was?.drop(why);
    for (const port of ports) {
      port.postMessage({ type: "down" } satisfies FromLink);
    }
  };
  // Asked to open: up already, said at once; none yet, one made.
  const opening = (port: MessagePort) => {
    if (link?.up) {
      port.postMessage({ type: "up" } satisfies FromLink);
    } else if (!link) {
      start();
    }
  };
  // A tab's port: it asks to open (the link, if it isn't up already), sends lines, and closes.
  // ponytail: a tab gone without saying so (a crash) keeps its port in `ports`, and with it the link, until the
  // browser ends the worker; tabs say so on pagehide (remote.ts), so only a crash leaves one.
  return (port: MessagePort) => {
    ports.add(port);
    port.onmessage = ({ data: message }: MessageEvent<ToLink>) => {
      if (message.type === "close") {
        ports.delete(port);
        link?.release?.(port);
        // The last tab gone (closed, reloaded, updated): its link let go at once, not held on the relay for nobody.
        if (!ports.size && link) {
          const was = link;
          link = null;
          was.drop(
            "The last tab went (closed, reloaded or updated)",
            CLOSE.lastTab
          );
        }
      } else if (message.type === "drop") {
        dropped(message.why);
      } else if (message.type === "ping") {
        ping(port);
      } else if (message.type === "line") {
        line(port, message.text);
      } else {
        opening(port);
      }
    };
    port.start();
  };
}

export const serve = linker();

/** A second link, beside the page's, to another machine this browser is paired with (add-machine.ts links two machines
 *  at once): in this tab, by that machine's own pairing, for one task, then closed. Null when it isn't up within `ms`.
 *  The relay counts it as one more of this browser's links to that machine, while it is open. */
export function sideLink(
  kept: Pairing,
  ms = 8000,
  make: MakeLink = (tell) => new Link(tell, kept)
): Promise<{
  call: (op: string, fields?: Record<string, unknown>) => Promise<unknown>;
  close: () => void;
} | null> {
  const { port1: answers, port2: asker } = new MessageChannel();
  const waiting = new Map<
    number,
    { resolve: (value: unknown) => void; reject: (error: Error) => void }
  >();
  let next = 0;
  return new Promise((resolve) => {
    const close = () => {
      clearTimeout(late);
      link.drop("Done with the second link");
      answers.close();
      for (const w of waiting.values()) {
        w.reject(new Error(NOT_UP));
      }
      waiting.clear();
    };
    const call = (op: string, fields: Record<string, unknown> = {}) =>
      new Promise<unknown>((done, failed) => {
        next += 1;
        waiting.set(next, { resolve: done, reject: failed });
        link.ask(asker, JSON.stringify({ ...fields, op, id: next }));
      });
    answers.onmessage = ({ data }: MessageEvent<FromLink>) => {
      if (data.type !== "line") {
        return;
      }
      const answer = JSON.parse(data.text) as {
        error?: string;
        id?: number;
        ok?: boolean;
        result?: unknown;
      };
      const w = typeof answer.id === "number" && waiting.get(answer.id);
      if (w) {
        waiting.delete(answer.id as number);
        if (answer.ok) {
          w.resolve(answer.result);
        } else {
          w.reject(new Error(answer.error ?? "Zero said no"));
        }
      }
    };
    answers.start();
    // Answers come to the asking port (Link.heard tells them `to` it), as the SharedWorker's tabs get theirs.
    const link = make((message, to) => {
      if (to) {
        to.postMessage(message);
      } else if (message.type === "up") {
        clearTimeout(late);
        resolve({ call, close });
      } else if (message.type === "down") {
        close();
        resolve(null);
      }
    });
    const late = setTimeout(() => {
      close();
      resolve(null);
    }, ms);
    link.open();
  });
}
