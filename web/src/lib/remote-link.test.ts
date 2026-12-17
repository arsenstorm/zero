import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { must } from "./must";
import {
  canKeep,
  closeWords,
  committed,
  type Exports,
  Held,
  keep,
  keepsPlain,
  lend,
  linkedPairings,
  moved,
  newKey,
  nextMachine,
  type Pairing,
  privateKeyOf,
  storeOf,
} from "./remote-link";

const COULDNT_KEEP_THE = /couldn't keep the key it joined with/u;
const COULDNT_KEEP = /couldn't keep/u;
const DATACLONEERROR_THE_KEY_CAN = /DataCloneError: the key can't be read/u;
const EXPORTKEY_RAW_PUBLICKEY = /^exportKey\("raw", [\w.]*publicKey\)$/u;

// A pairing kept the old way: a plain X25519 CryptoKey (desktop browsers before the wrap).
async function made(): Promise<Pairing> {
  const pair = (await crypto.subtle.generateKey({ name: "X25519" }, false, [
    "deriveBits",
  ])) as CryptoKeyPair;
  const raw = new Uint8Array(
    await crypto.subtle.exportKey("raw", pair.publicKey)
  );
  return {
    relay: "wss://relay",
    mac: "m",
    macKey: "k",
    privateKey: pair.privateKey,
    publicKey: btoa(String.fromCharCode(...raw)),
  };
}

// A store as IndexedDB would be after the write: `back` is what a read then gives.
const store = (
  back: (kept: Pairing) => Pairing | undefined | Promise<never>
) => {
  let kept: Pairing | undefined;
  return {
    put: (value: Pairing) => {
      kept = value;
      return Promise.resolve();
    },
    read: async () => (kept ? back(kept) : undefined),
  };
};

test("a pairing kept and read back with a working key is kept", async () => {
  expect(
    await keep(
      await made(),
      store((kept) => kept)
    )
  ).toBeNull();
});

test("a pairing the browser's storage gives back empty, with no error, isn't kept", async () => {
  // WebKit in a WKWebView host: the write succeeds, and the read gives nothing (the iPhone fault).
  expect(
    await keep(
      await made(),
      store(() => undefined)
    )
  ).toMatch(COULDNT_KEEP_THE);
});

test("a pairing read back as another, or with a key that no longer works, isn't kept", async () => {
  const other = await made();
  expect(
    await keep(
      await made(),
      store(() => other)
    )
  ).toMatch(COULDNT_KEEP);
  expect(
    await keep(
      await made(),
      store((kept) => ({ ...kept, privateKey: {} as CryptoKey }))
    )
  ).toMatch(COULDNT_KEEP);
});

test("a read that fails says why", async () => {
  expect(
    await keep(
      await made(),
      store(() =>
        Promise.reject(new Error("DataCloneError: the key can't be read"))
      )
    )
  ).toMatch(DATACLONEERROR_THE_KEY_CAN);
});

test("a write is done only once its transaction is: its request's success alone isn't enough", async () => {
  const tx = {} as IDBTransaction;
  const request = { result: "r", onsuccess: null as null | (() => void) };
  let done: unknown = null;
  committed(tx, request as unknown as IDBRequest).then((r) => {
    done = r;
    return done;
  });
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
  const s = {
    removed: false,
    put: (value: Pairing) => {
      kept = value;
      return Promise.resolve();
    },
    read: async () => (kept ? back(kept) : undefined),
    remove: () => {
      s.removed = true;
      return Promise.resolve();
    },
  };
  return s;
};

test("a browser that keeps a throwaway key and uses it again can keep Zero's; the entry is dropped", async () => {
  const scratchStore = scratch((kept) => kept);
  expect(await canKeep(scratchStore, true)).toBe(true);
  expect(scratchStore.removed).toBe(true);
});

test("a browser that gives the throwaway key back empty can't; the entry is dropped all the same", async () => {
  const emptyStore = scratch(() => undefined);
  expect(await canKeep(emptyStore, false)).toBe(false);
  expect(emptyStore.removed).toBe(true);
});

test("a browser whose storage fails can't", async () => {
  expect(
    await canKeep(
      {
        put: () => Promise.reject(new Error("QuotaExceededError")),
        read: async () => undefined,
        remove: async () => undefined,
      },
      true
    )
  ).toBe(false);
});

const unbase64 = (text: string) =>
  Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
const dh = async (key: CryptoKey, publicKey: string) =>
  new Uint8Array(
    await crypto.subtle.deriveBits(
      {
        name: "X25519",
        public: await crypto.subtle.importKey(
          "raw",
          unbase64(publicKey),
          { name: "X25519" },
          false,
          []
        ),
      },
      key,
      256
    )
  );

test("a browser that loses a plain key keeps it wrapped: a non-extractable AES-GCM key and ciphertext", async () => {
  const { publicKey, kept, privateKey } = await newKey(false);
  const wrap = must(kept.wrap, "The wrapped key");
  expect(kept.privateKey).toBeUndefined();
  expect(wrap.aes.extractable).toBe(false);
  expect(wrap.aes.algorithm.name).toBe("AES-GCM");
  expect(wrap.iv.length).toBe(12);
  expect(privateKey.extractable).toBe(false);
  // Unwrapped on a later load: the same key, still not extractable, agreeing with a peer as the first handle does.
  const pairing: Pairing = {
    relay: "r",
    mac: "m",
    macKey: "k",
    publicKey,
    ...kept,
  };
  const unwrapped = await privateKeyOf(pairing);
  expect(unwrapped.extractable).toBe(false);
  const peer = (await crypto.subtle.generateKey({ name: "X25519" }, false, [
    "deriveBits",
  ])) as CryptoKeyPair;
  const peerPublic = btoa(
    String.fromCharCode(
      ...new Uint8Array(await crypto.subtle.exportKey("raw", peer.publicKey))
    )
  );
  expect(await dh(unwrapped, peerPublic)).toEqual(
    await dh(privateKey, peerPublic)
  );
  expect(await dh(peer.privateKey, publicKey)).toEqual(
    await dh(unwrapped, peerPublic)
  );
  // Each key its own IV.
  expect(
    must((await newKey(false)).kept.wrap, "The second wrapped key").iv
  ).not.toEqual(wrap.iv);
});

// A scratch store for the probe: `back` as the read gives it.
const probing = (back: (kept: Pairing) => Pairing | undefined) => {
  let kept: Pairing | undefined;
  return {
    put: (value: Pairing) => {
      kept = value;
      return Promise.resolve();
    },
    read: async () => (kept ? back(kept) : undefined),
    remove: async () => undefined,
  };
};

test("a browser whose probe keeps a plain key stores no AES key and no wrapped bytes: the key stays non-extractable", async () => {
  const plain = await keepsPlain(probing((key) => key));
  expect(plain).toBe(true);
  const { kept, privateKey } = await newKey(plain);
  expect(kept.wrap).toBeUndefined();
  expect(kept.privateKey).toBe(privateKey);
  expect(privateKey.extractable).toBe(false);
});

test("a browser whose probe gives the plain key back empty (WebKit today) keeps it wrapped", async () => {
  const plain = await keepsPlain(probing(() => undefined));
  expect(plain).toBe(false);
  expect((await newKey(plain)).kept.wrap).toBeDefined();
});

test("a wrapped pairing kept and read back is kept; one whose ciphertext comes back changed isn't", async () => {
  const { publicKey, kept } = await newKey(false);
  const pairing: Pairing = {
    relay: "r",
    mac: "m",
    macKey: "k",
    publicKey,
    ...kept,
  };
  expect(
    await keep(
      pairing,
      store((key) => key)
    )
  ).toBeNull();
  const bent = new Uint8Array(
    must(kept.wrap, "The wrapped key").wrapped.slice(0)
  );
  bent[0] = (bent[0] + 1) % 256;
  expect(
    await keep(
      pairing,
      store((key) => ({
        ...key,
        wrap: { ...must(key.wrap, "The kept wrap"), wrapped: bent.buffer },
      }))
    )
  ).toMatch(COULDNT_KEEP);
});

test("a pairing kept the old way still reads, its key as it was", async () => {
  const old = await made();
  expect(await privateKeyOf(old)).toBe(
    must(old.privateKey, "The old pairing's key")
  );
  expect(
    await keep(
      old,
      store((kept) => kept)
    )
  ).toBeNull();
});

test("the relay key's private half is never exported: only public halves, as raw bytes", () => {
  for (const file of ["remote-link.ts", "remote.ts", "join.ts"]) {
    const source = readFileSync(new URL(`./${file}`, import.meta.url), "utf8");
    for (const call of source.match(/exportKey\([^)]*\)/gu) ?? []) {
      expect(call).toMatch(EXPORTKEY_RAW_PUBLICKEY);
    }
  }
});

test("a pairing the browser can't use names the step its host has", async () => {
  const { again } = await import("./remote-link");
  expect(again("console.withzero.dev")).toBe(
    "Join it again with your Secret Key"
  );
  expect(again("local.console.withzero.dev")).toBe("Pair it again");
  expect(again("zero.localhost")).toBe("Pair it again");
});

test("a pairing kept on the retired beta relay is read on the production one", () => {
  const kept = {
    relay: "wss://beta-relay.withzero.dev",
    mac: "m",
    macKey: "k",
    publicKey: "p",
  };
  expect(moved({ ...kept, previous: kept })).toEqual({
    ...kept,
    relay: "wss://relay.withzero.dev",
    previous: { ...kept, relay: "wss://relay.withzero.dev" },
  });
  expect(moved({ ...kept, relay: "wss://relay.example" })?.relay).toBe(
    "wss://relay.example"
  );
  expect(moved(undefined)).toBeUndefined();
});

test("the Noise wasm's fetch that failed is asked again: one blip isn't kept for good", async () => {
  const { askedOnce } = await import("./remote-link");
  let asked = 0;
  const read = askedOnce(() => {
    asked += 1;
    return asked < 3
      ? Promise.reject(new TypeError("Failed to fetch"))
      : Promise.resolve("wasm");
  });
  await expect(read()).rejects.toThrow("Failed to fetch");
  await expect(read()).rejects.toThrow("Failed to fetch");
  expect(await read()).toBe("wasm");
  // Got once, it is kept.
  expect(await read()).toBe("wasm");
  expect(asked).toBe(3);
});

// The relay's limit, in its exact words (apps/relay/relay.js `spent`): the words, and the next 00:00 UTC.
test("the relay's daily limit is read from its words; another 1008 is not a limit", async () => {
  const { relayLimit } = await import("./remote-link");
  const spent =
    "Today's 2 GB through the relay are used: phones reach this Mac again after 00:00 UTC.";
  const now = Date.parse("2026-12-04T21:30:00Z");
  expect(relayLimit(spent, now)).toEqual({
    text: spent,
    until: Date.parse("2026-12-05T00:00:00Z"),
  });
  expect(relayLimit(spent, Date.parse("2026-12-04T00:00:00Z"))?.until).toBe(
    Date.parse("2026-12-05T00:00:00Z")
  );
  expect(relayLimit("2 phones at once at most", now)).toBeNull();
  expect(relayLimit("Mac reconnected", now)).toBeNull();
});

// one-step 4: a pairing per machine. IndexedDB as a Map: its "relay" entry the pairing in use, as before; "relays" every
// machine's, by its Mac id.
const kv = (entries: Record<string, unknown> = {}) => {
  const kept = new Map(Object.entries(entries));
  return {
    kept,
    get: (key: string) => Promise.resolve(kept.get(key)),
    write: (put: Record<string, unknown>, drop: string[] = []) => {
      for (const [key, value] of Object.entries(put)) {
        kept.set(key, value);
      }
      for (const key of drop) {
        kept.delete(key);
      }
      return Promise.resolve();
    },
  };
};
const paired = (mac: string, more: Partial<Pairing> = {}): Pairing => ({
  relay: "wss://relay.withzero.dev",
  mac,
  macKey: `key-${mac}`,
  publicKey: `pub-${mac}`,
  ...more,
});
const macs = (all: Pairing[]) => all.map((p) => p.mac).sort();

test("a browser paired before several are kept still has its one: listed, in use, nothing rewritten", async () => {
  const backing = kv({ relay: paired("a") });
  const pairings = storeOf(backing);
  expect(macs(await pairings.all())).toEqual(["a"]);
  expect((await pairings.read())?.mac).toBe("a");
  expect(backing.kept.has("relays")).toBe(false);
});

test("each machine joined is kept beside the others; the last in use; Use switches without dropping any", async () => {
  const pairings = storeOf(kv({ relay: paired("a") }));
  await pairings.put(paired("b"));
  expect(macs(await pairings.all())).toEqual(["a", "b"]);
  expect((await pairings.read())?.mac).toBe("b");
  await pairings.use("a");
  expect((await pairings.read())?.mac).toBe("a");
  expect(macs(await pairings.all())).toEqual(["a", "b"]);
  // A machine paired again replaces its own record only.
  await pairings.put(paired("b", { publicKey: "pub-b-2" }));
  const b = (await pairings.all()).find((p) => p.mac === "b");
  expect(b?.publicKey).toBe("pub-b-2");
  expect(macs(await pairings.all())).toEqual(["a", "b"]);
  await expect(pairings.use("z")).rejects.toThrow();
});

test("a pairing waiting on its code is in use but not listed until zerod takes it; refused, the one before is back", async () => {
  const pairings = storeOf(kv());
  await pairings.put(paired("a"));
  await pairings.put(paired("b", { code: "123456", previous: paired("a") }));
  expect((await pairings.read())?.mac).toBe("b");
  expect(macs(await pairings.all())).toEqual(["a"]);
  await pairings.put(paired("b", { pairedBy: "123456" }));
  const all = await pairings.all();
  expect(macs(all)).toEqual(["a", "b"]);
  expect(all.every((p) => !p.previous)).toBe(true);
});

test("removed, only the machine in use goes; the others stay kept, none in use", async () => {
  const pairings = storeOf(kv());
  await pairings.put(paired("a"));
  await pairings.put(paired("b"));
  await pairings.remove();
  expect(await pairings.read()).toBeUndefined();
  expect(macs(await pairings.all())).toEqual(["a"]);
  // A code's pairing refused with none before it: removed, the kept ones untouched.
  await pairings.use("a");
  await pairings.put(paired("c", { code: "1" }));
  await pairings.remove();
  expect(macs(await pairings.all())).toEqual(["a"]);
});

test("a close's words fit the 123 bytes a close carries, cut by whole characters", () => {
  expect(closeWords("short")).toBe("short");
  const long = "é".repeat(100);
  const cut = closeWords(long);
  expect(new TextEncoder().encode(cut).length).toBeLessThanOrEqual(123);
  expect(cut).toBe("é".repeat(61));
});

// G1: the page reaches any linked machine. Every linked Mac zerod lists is kept as a pairing by this browser's one key.
test("a linked Mac zerod lists is kept beside the others by this browser's key; one kept already is never written over", async () => {
  const pairings = storeOf(kv());
  await pairings.put(paired("a"));
  await pairings.put(paired("b", { publicKey: "pub-own-b" }));
  await pairings.use("a");
  const using = must(await pairings.read(), "a");
  const rows = [
    { kind: "mac", mac: "b", key: "key-b-listed", relay: "wss://r" },
    { kind: "mac", mac: "c", key: "key-c", relay: "wss://relay.withzero.dev" },
    { kind: "mac", mac: "d", key: "key-d" },
    { kind: "browser", mac: "e", key: "key-e", relay: "wss://r" },
    { kind: "mac", mac: "a", key: "key-a-2", relay: "wss://r" },
  ];
  await pairings.keepOthers(linkedPairings(rows, using));
  const all = await pairings.all();
  expect(macs(all)).toEqual(["a", "b", "c"]);
  // b had its own record: untouched.
  expect(all.find((p) => p.mac === "b")?.publicKey).toBe("pub-own-b");
  expect(all.find((p) => p.mac === "c")).toEqual({
    relay: "wss://relay.withzero.dev",
    mac: "c",
    macKey: "key-c",
    publicKey: "pub-a",
  });
  // Still a in use.
  expect((await pairings.read())?.mac).toBe("a");
});

test("a lost link tries every other kept machine in turn, then waits and starts again from the one that answered last", () => {
  const kept = ["a", "b", "c"];
  expect(nextMachine(kept, ["a"], "a")).toEqual({ mac: "b", wait: false });
  expect(nextMachine(kept, ["a", "b"], "a")).toEqual({
    mac: "c",
    wait: false,
  });
  expect(nextMachine(kept, ["a", "b", "c"], "b")).toEqual({
    mac: "b",
    wait: true,
  });
  // The one that answered last no longer kept: the first kept.
  expect(nextMachine(kept, ["a", "b", "c"], "z")).toEqual({
    mac: "a",
    wait: true,
  });
  // One machine: always it, after the wait.
  expect(nextMachine(["a"], ["a"], "a")).toEqual({ mac: "a", wait: true });
});

test("a machine reached as a fallback that forgets this browser drops only its own record; the first stays", async () => {
  const pairings = storeOf(kv());
  await pairings.put(paired("a"));
  const using = must(await pairings.read(), "a");
  await pairings.keepOthers(
    linkedPairings(
      [{ kind: "mac", mac: "b", key: "kb", relay: "wss://r" }],
      using
    )
  );
  await pairings.use("b");
  await pairings.remove();
  expect(macs(await pairings.all())).toEqual(["a"]);
});

test("two tabs on one link: one tab's subscribe, leave or unwatch never undoes the other's", () => {
  const held = new Held();
  const [a, b] = [{}, {}];
  // Tab A subscribes, opens task x and watches its files: each goes to zerod.
  expect(held.pass(a, { op: "subscribe" })).toBe(true);
  expect(held.pass(a, { op: "recent", session: "x" })).toBe(true);
  expect(held.pass(a, { op: "watchFiles", session: "x" })).toBe(true);
  // Tab B loads: its subscribe would start zerod's afresh, forgetting A's open task (connection.rs): answered here.
  expect(held.pass(b, { op: "subscribe" })).toBe(false);
  expect(held.pass(b, { op: "recent", session: "x" })).toBe(true);
  expect(held.pass(b, { op: "watchFiles", session: "x" })).toBe(false);
  // B leaves x: A still has it open, so zerod keeps following it.
  expect(held.pass(b, { op: "leave", session: "x" })).toBe(false);
  expect(held.pass(b, { op: "unwatchFiles", session: "x" })).toBe(false);
  // A, the last, lets go: zerod told.
  expect(held.pass(a, { op: "leave", session: "x" })).toBe(true);
  expect(held.pass(a, { op: "unwatchFiles", session: "x" })).toBe(true);
  // Any other op goes as it is.
  expect(held.pass(b, { op: "send", session: "x" })).toBe(true);
});

test("a tab gone lets go of what only it held", () => {
  const held = new Held();
  const [a, b] = [{}, {}];
  held.pass(a, { op: "recent", session: "x" });
  held.pass(b, { op: "recent", session: "x" });
  held.pass(a, { op: "recent", session: "y" });
  held.pass(a, { op: "watchFiles", session: "y" });
  expect(held.gone(a)).toEqual([
    { op: "leave", session: "y" },
    { op: "unwatchFiles", session: "y" },
  ]);
  expect(held.pass(b, { op: "leave", session: "x" })).toBe(true);
});

test("a late tab is given what zerod told the link once: board, uses, left, and the inbox as it is now", () => {
  const held = new Held();
  const [a, b] = [{}, {}];
  held.pass(a, { op: "subscribe" });
  expect(held.pass(a, { op: "inbox" })).toBe(true);
  const hear = (m: Record<string, unknown>) => held.heard(m, JSON.stringify(m));
  hear({ event: "board", rows: [1] });
  hear({ event: "uses", tasks: { x: 1 } });
  hear({ event: "asks", asks: [{ id: "q1" }, { id: "q2" }], offline: [] });
  hear({ event: "ask", ask: { id: "q3" } });
  hear({ event: "ask", ask: { id: "q1", text: "again" } });
  hear({ event: "removed", ask: "q2" });
  hear({ event: "agents", offline: ["m"], reachable: [] });
  expect(held.pass(b, { op: "subscribe" })).toBe(false);
  expect(held.replay("subscribe").map((t) => JSON.parse(t).event)).toEqual([
    "board",
    "uses",
  ]);
  expect(held.pass(b, { op: "inbox" })).toBe(false);
  expect(held.replay("inbox").map((t) => JSON.parse(t))).toEqual([
    {
      event: "asks",
      asks: [{ id: "q1", text: "again" }, { id: "q3" }],
      offline: ["m"],
      reachable: [],
    },
  ]);
});

test("bytes lent to the wasm for a call are given back, so a long link's memory stays flat", async () => {
  const x = (
    await WebAssembly.instantiate(readFileSync("noise/out/zero_noise.wasm"), {})
  ).instance.exports as unknown as Exports;
  const frame = new Uint8Array(100_000).fill(7);
  for (let i = 0; i < 2000; i += 1) {
    // No session: each open fails, as zerod's frames would leak the same.
    expect(lend(x, [frame], (f) => x.noise_open(...f))).toBe(-1);
  }
  expect(x.memory.buffer.byteLength).toBeLessThan(16 * 1024 * 1024);
});
