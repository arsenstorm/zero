import { afterAll, expect, test } from "bun:test";
import {
  keepKey,
  keptKey,
  type Machine,
  passkeyKeeps,
  removedNotice,
  signIn,
  signInWithPasskey,
} from "./account";
import { joinAfterPasskey, joinKept, KEY_REFUSED, LAST_JOINED } from "./join";
import { prfSalt, wrap, wrapKey } from "./passkey-wrap";
import { storeOf } from "./remote-link";
import { zero } from "./zero";

const SYMBOLS = "ABCDEFGHJKLMNPQRSTVWXYZ234";
const machine = (signing: string): Machine => ({
  signing,
  noise: "n",
  relay: "wss://relay.example",
  mac: `${signing}-mac-0000`,
});
// IndexedDB's "keys" store, as a Map.
const memory = () => {
  const kept = new Map<string, unknown>();
  return {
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
const prf = crypto.getRandomValues(new Uint8Array(32));
// A copy each time: wrapKey zeroes the buffer it is given.
const prfCopy = () => prf.slice().buffer;
const place = (signing: string) => ({
  credentialId: "cred-1",
  signing,
  userId: "u1",
});

// The account server, faked: each call recorded; `answers` says what a path answers.
const calls: { path: string; body: Record<string, unknown> }[] = [];
let answers: Record<string, () => Response> = {};
const real = { fetch: globalThis.fetch, pkc: globalThis.PublicKeyCredential };
globalThis.fetch = ((url: string, init?: RequestInit) => {
  const [path] = url.replace("/api/auth", "").split("?");
  calls.push({ path, body: init?.body ? JSON.parse(String(init.body)) : {} });
  return Promise.resolve(answers[path]?.() ?? Response.json({}));
}) as typeof fetch;
(globalThis as Record<string, unknown>).PublicKeyCredential = {
  parseRequestOptionsFromJSON: (o: object) => ({ ...o }),
  parseCreationOptionsFromJSON: (o: object) => ({ ...o }),
};
let asked: CredentialRequestOptions | undefined;
let withPrf = true;
Object.defineProperty(navigator, "credentials", {
  configurable: true,
  value: {
    get: (options: CredentialRequestOptions) => {
      asked = options;
      return Promise.resolve({
        id: "cred-1",
        rawId: new Uint8Array([1, 2, 3]).buffer,
        type: "public-key",
        authenticatorAttachment: "platform",
        response: {
          authenticatorData: new ArrayBuffer(4),
          clientDataJSON: new ArrayBuffer(4),
          signature: new ArrayBuffer(4),
          userHandle: null,
        },
        getClientExtensionResults: () =>
          withPrf ? { prf: { results: { first: prfCopy() } } } : {},
      });
    },
  },
});
afterAll(() => {
  globalThis.fetch = real.fetch;
  (globalThis as Record<string, unknown>).PublicKeyCredential = real.pkc;
});

// Signed in with the passkey; the server answers this passkey's blobs.
async function passkeyIn(wraps: Record<string, string> = {}) {
  answers = {
    "/passkey/verify-authentication": () =>
      Response.json({ session: {}, user: { id: "u1" }, wraps }),
  };
  calls.length = 0;
  await signInWithPasskey();
}
const sealed = async (symbols: string, signing: string) =>
  wrap(await wrapKey(prfCopy()), symbols, place(signing));

test("a passkey sign-in asks for PRF, posts no extension results, and opens only its own machine's blob", async () => {
  const blob = await sealed(SYMBOLS, "s-a");
  // The same blob listed under another machine: the AAD refuses it there.
  await passkeyIn({ "s-a": blob, "s-moved": blob });
  const extensions = asked?.publicKey?.extensions as unknown as {
    prf: { eval: { first: Uint8Array } };
  };
  const { first } = extensions.prf.eval;
  expect([...first]).toEqual([...(await prfSalt())]);
  const posted = calls.find((c) => c.path === "/passkey/verify-authentication");
  const response = posted?.body.response as Record<string, unknown>;
  expect(response.clientExtensionResults).toEqual({});
  expect(JSON.stringify(posted?.body)).not.toContain("prf");
  expect(passkeyKeeps("s-a")).toBe(true);
  expect(await keptKey("s-a")).toBe(`Z1${SYMBOLS}`);
  expect(await keptKey("s-moved")).toBeNull();
  expect(await keptKey("s-none")).toBeNull();
});

test("a key the machine took is kept with the passkey; a stale sign-in keeps nothing and drops the wrap key", async () => {
  await passkeyIn();
  await keepKey(SYMBOLS, "s-b");
  const kept = calls.find((c) => c.path === "/zero/wrap");
  expect(kept?.body.credentialID).toBe("cred-1");
  expect(kept?.body.signing).toBe("s-b");
  expect(atob(String(kept?.body.blob)).length).toBe(55);
  expect(await keptKey("s-b")).toBe(`Z1${SYMBOLS}`);
  answers["/zero/wrap"] = () =>
    Response.json({ code: "SESSION_NOT_FRESH" }, { status: 403 });
  await keepKey(SYMBOLS, "s-c");
  expect(passkeyKeeps("s-b")).toBe(false);
});

test("no PRF from the passkey, or a password sign-in after: no wrap key, nothing kept", async () => {
  withPrf = false;
  await passkeyIn({ "s-a": await sealed(SYMBOLS, "s-a") });
  withPrf = true;
  expect(passkeyKeeps("s-a")).toBe(false);
  await keepKey(SYMBOLS, "s-a");
  expect(calls.some((c) => c.path === "/zero/wrap")).toBe(false);
  await passkeyIn({ "s-a": await sealed(SYMBOLS, "s-a") });
  await signIn("a@b.c", "password");
  expect(passkeyKeeps("s-a")).toBe(false);
});

test("Join with the kept key: refused drops this passkey's blob; a timeout drops nothing; unopened sends no proof", async () => {
  const blob = await sealed(SYMBOLS, "s-a");
  await passkeyIn({ "s-a": blob });
  const tried: string[] = [];
  const refuse = (_: Machine, typed: string) => {
    tried.push(typed);
    return Promise.reject(new Error(KEY_REFUSED));
  };
  await expect(joinKept(machine("s-a"), refuse)).rejects.toThrow(
    "your passkey kept"
  );
  expect(tried).toEqual([`Z1${SYMBOLS}`]);
  const drop = calls.find((c) => c.path === "/zero/wrap/drop");
  expect(drop?.body).toEqual({ credentialID: "cred-1", signing: "s-a" });
  expect(passkeyKeeps("s-a")).toBe(false);

  await passkeyIn({ "s-a": blob });
  const silent = () =>
    Promise.reject(new Error("That machine didn't answer in time"));
  await expect(joinKept(machine("s-a"), silent)).rejects.toThrow("in time");
  expect(calls.some((c) => c.path === "/zero/wrap/drop")).toBe(false);
  expect(passkeyKeeps("s-a")).toBe(true);

  await passkeyIn({ "s-x": blob });
  tried.length = 0;
  await expect(joinKept(machine("s-x"), refuse)).rejects.toThrow(
    "Type it instead"
  );
  expect(tried).toEqual([]);
});

test("a removed passkey that kept keys names their machines, each to get a New Secret Key", () => {
  const listed = [machine("s-a"), machine("s-b")];
  expect(removedNotice([], listed)).toBeNull();
  expect(removedNotice(["s-a"], listed)).toBe(
    "That passkey kept the Secret Key of s-a-mac-. Removing it doesn't take those keys back: choose New Secret Key on that machine."
  );
  expect(removedNotice(["s-a", "s-b"], listed)).toContain(
    "s-a-mac- and s-b-mac-. Removing it doesn't take those keys back: choose New Secret Key on each of them."
  );
  expect(
    removedNotice(["s-a", "s-c"], [{ ...machine("s-a"), name: "Mac mini" }])
  ).toContain("Mac mini and a machine.");
});

// The user's target (2026-12-05), over the design's one click: a passkey sign-in with PRF joins at once, no Join click.
// one-step 4: every listed machine the passkey keeps a key for and this browser has no pairing with, one after another;
// the one joined last before is joined last, so it is the one in use. Never without PRF. Over a link that is in, the
// others are joined and the one in use stays. A refusal hands back the machine and why when none joined.
test("a passkey sign-in joins every machine it keeps a key for; the last one joined before ends in use", async () => {
  const stored = new Map<string, string>();
  globalThis.localStorage = {
    getItem: (k: string) => stored.get(k) ?? null,
    setItem: (k: string, v: string) => stored.set(k, v),
    removeItem: (k: string) => stored.delete(k),
  } as unknown as Storage;
  const status = (s: string) =>
    (zero as unknown as { set: (c: object) => void }).set({ status: s });
  const listed = [machine("s-a"), machine("s-b"), machine("s-c")];
  const wraps = {
    "s-b": await sealed(SYMBOLS, "s-b"),
    "s-c": await sealed(SYMBOLS, "s-c"),
  };
  // The browser's pairings, as IndexedDB keeps them; a join keeps its machine's and puts it in use, as dial does.
  let store = storeOf(memory());
  const pair = (m: Machine) =>
    store.put({
      relay: m.relay,
      mac: m.mac,
      macKey: m.noise,
      publicKey: `pub-${m.signing}`,
    });
  const joined: [string, string][] = [];
  const join = async (m: Machine, typed: string) => {
    joined.push([m.signing, typed]);
    await pair(m);
    stored.set(LAST_JOINED, m.signing);
  };
  const signedIn = async (w: Record<string, string> = wraps) => {
    await passkeyIn(w);
    answers["/zero/devices"] = () => Response.json(listed);
    joined.length = 0;
  };
  const inUse = async () => (await store.read())?.mac;
  status("pairing");

  // None paired: every machine with a kept key, in the order listed.
  await signedIn();
  expect(await joinAfterPasskey(join, store)).toBe("in");
  expect(joined).toEqual([
    ["s-b", `Z1${SYMBOLS}`],
    ["s-c", `Z1${SYMBOLS}`],
  ]);
  expect(await inUse()).toBe("s-c-mac-0000");

  // The one joined last before is joined last: in use after.
  store = storeOf(memory());
  stored.set(LAST_JOINED, "s-b");
  await signedIn();
  expect(await joinAfterPasskey(join, store)).toBe("in");
  expect(joined.map(([s]) => s)).toEqual(["s-c", "s-b"]);
  expect(await inUse()).toBe("s-b-mac-0000");

  // A machine paired already isn't joined again.
  store = storeOf(memory());
  await pair(listed[1]);
  await signedIn();
  expect(await joinAfterPasskey(join, store)).toBe("in");
  expect(joined.map(([s]) => s)).toEqual(["s-c"]);

  // No PRF: nothing joined, nothing asked of the machine. No kept key: the same.
  store = storeOf(memory());
  withPrf = false;
  await signedIn();
  withPrf = true;
  expect(await joinAfterPasskey(join, store)).toBeNull();
  await signedIn({});
  expect(await joinAfterPasskey(join, store)).toBeNull();
  expect(joined).toEqual([]);

  // In over a link: the others joined, the one in use and the last joined put back; nothing to open.
  await pair(listed[0]);
  stored.set(LAST_JOINED, "s-a");
  status("ready");
  const z = zero as unknown as { set: (c: object) => void };
  // zerod's own page: never.
  await signedIn();
  expect(await joinAfterPasskey(join, store)).toBeNull();
  expect(joined).toEqual([]);
  z.set({ relayed: true });
  await signedIn();
  expect(await joinAfterPasskey(join, store)).toBeNull();
  z.set({ relayed: false });
  expect(joined.map(([s]) => s)).toEqual(["s-b", "s-c"]);
  expect(await inUse()).toBe("s-a-mac-0000");
  expect(stored.get(LAST_JOINED)).toBe("s-a");
  expect((await store.all()).length).toBe(3);

  // One refused, one in: in. Every one refused: the first and why, for the Join screen.
  status("pairing");
  store = storeOf(memory());
  await signedIn();
  const refuseB = (m: Machine, typed: string) =>
    m.signing === "s-b"
      ? Promise.reject(new Error(KEY_REFUSED))
      : join(m, typed);
  expect(await joinAfterPasskey(refuseB, store)).toBe("in");
  store = storeOf(memory());
  await signedIn();
  const refused = await joinAfterPasskey(
    () => Promise.reject(new Error(KEY_REFUSED)),
    store
  );
  expect(refused).toEqual({
    machine: listed[1],
    said: "The machine didn't take the Secret Key your passkey kept. Type the one in your Zero Secret Key file",
  });
  status("connecting");
  Reflect.deleteProperty(globalThis, "localStorage");
});

// one-step 3: a passkey signed in on a browser already in seals the key of the machine its link reaches, read from that
// machine (accountKey), so the next browser this passkey signs in on joins it with nothing typed. Only with PRF, only
// over a link that is in, never for a machine it keeps one for already, and never shown.
test("a passkey sign-in over a link that is in seals the account's one key for every machine, read from the machine", async () => {
  const z = zero as unknown as {
    call: (op: string, fields?: object) => Promise<unknown>;
    set: (c: object) => void;
  };
  const ops: string[] = [];
  let given: string | null = SYMBOLS;
  z.call = (op: string) => {
    ops.push(op);
    if (op === "accountKept") {
      return Promise.resolve({
        mac: "s-a-mac-0000",
        secretKey: true,
        email: null,
      });
    }
    return Promise.resolve(op === "accountKey" ? { secretKey: given } : null);
  };
  const listing = () => {
    answers["/zero/devices"] = () =>
      Response.json([machine("s-b"), machine("s-a")]);
  };
  answers = {};
  const signedIn = async (wraps: Record<string, string> = {}) => {
    answers = {
      "/passkey/verify-authentication": () =>
        Response.json({ session: {}, user: { id: "u1" }, wraps }),
    };
    listing();
    calls.length = 0;
    ops.length = 0;
    await signInWithPasskey();
  };
  z.set({ status: "ready" });

  await signedIn();
  expect(ops).toEqual(["accountKey"]);
  const sealedFor = calls.filter((c) => c.path === "/zero/wrap");
  expect(sealedFor.map((c) => c.body.signing).sort()).toEqual(["s-a", "s-b"]);
  expect(await keptKey("s-a")).toBe(`Z1${SYMBOLS}`);
  expect(await keptKey("s-b")).toBe(`Z1${SYMBOLS}`);

  // Kept for one: sealed for the other only.
  await signedIn({ "s-a": await sealed(SYMBOLS, "s-a") });
  expect(
    calls.filter((c) => c.path === "/zero/wrap").map((c) => c.body.signing)
  ).toEqual(["s-b"]);
  // Kept already for every machine: nothing asked of it.
  await signedIn({
    "s-a": await sealed(SYMBOLS, "s-a"),
    "s-b": await sealed(SYMBOLS, "s-b"),
  });
  expect(ops).toEqual([]);
  // The machine keeps no key: nothing sealed.
  given = null;
  await signedIn();
  expect(calls.some((c) => c.path === "/zero/wrap")).toBe(false);
  // No PRF, or no link in: the machine isn't asked.
  given = SYMBOLS;
  withPrf = false;
  await signedIn();
  withPrf = true;
  expect(ops).toEqual([]);
  z.set({ status: "pairing" });
  await signedIn();
  expect(ops).toEqual([]);
  // A machine that won't say, or a list that fails: the sign-in goes on.
  z.set({ status: "ready" });
  z.call = () => Promise.reject(new Error("Not connected to Zero"));
  await signedIn();
  expect(passkeyKeeps("s-a")).toBe(false);
  z.set({ status: "connecting" });
  Reflect.deleteProperty(z, "call");
});
