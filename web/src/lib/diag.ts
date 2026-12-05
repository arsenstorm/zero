// /diag's checks (routes/diag.tsx): what this browser keeps of a CryptoKey, where, and across a reload, plus its
// passkey abilities, each one line with its error text as the browser said it. Throwaway keys only, nothing secret,
// no account, no Mac: the page is safe to screenshot. Its own database (zero-diag), never the pairing's.

import { inTurn } from "./in-turn";
import { must } from "./must";
import {
  committed,
  keepsPlain,
  newKey,
  type Pairing,
  privateKeyOf,
} from "./remote-link";

const IPHONE_IPAD_IPOD = /iPhone|iPad|iPod/u;
const MACINTOSH = /Macintosh/u;
const MOBILE = /Mobile\//u;
const CRIOS_FXIOS_EDGIOS_OPIOS =
  /\b(?<browser>CriOS|FxiOS|EdgiOS|OPiOS|OPT|GSA|DuckDuckGo|Brave)\/?[\d.]*/u;
const VERSION_SAFARI = /Version\/[\d.]+.*Safari\//u;

export interface Line {
  name: string;
  ok: boolean | null;
  said: string;
}

/** The browser by its user agent, and whether it is an app hosting WebKit (WKWebView) rather than Safari. */
export function host(ua: string): string {
  const ios =
    IPHONE_IPAD_IPOD.test(ua) || (MACINTOSH.test(ua) && MOBILE.test(ua));
  const token = ua.match(CRIOS_FXIOS_EDGIOS_OPIOS)?.[1];
  const name = {
    CriOS: "Chrome",
    FxiOS: "Firefox",
    EdgiOS: "Edge",
    OPiOS: "Opera",
    OPT: "Opera",
    GSA: "Google app",
    DuckDuckGo: "DuckDuckGo",
    Brave: "Brave",
  }[token ?? ""];
  if (!ios) {
    return "Not iOS: not a WKWebView host";
  }
  if (name) {
    return `${name} on iOS: a WKWebView host`;
  }
  if (VERSION_SAFARI.test(ua)) {
    return "Safari on iOS: not a WKWebView host";
  }
  return "An iOS app's web view: a WKWebView host";
}

const late = <T>(run: Promise<T>, ms = 3000) =>
  Promise.race([
    run,
    new Promise<never>((_, no) =>
      setTimeout(() => no(new Error(`no answer in ${ms / 1000} s`)), ms)
    ),
  ]);
const said = (e: unknown) =>
  e instanceof Error ? `${e.name}: ${e.message}` : String(e);

function db(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("zero-diag", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("kept");
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}
async function idb<T>(
  mode: IDBTransactionMode,
  act: (store: IDBObjectStore) => IDBRequest
): Promise<T> {
  const open = await db();
  const tx = open.transaction("kept", mode);
  return committed<T>(tx, act(tx.objectStore("kept"))).finally(() =>
    open.close()
  );
}

type Kind = "ECDSA P-256" | "X25519" | "AES-GCM";
export const KINDS: Kind[] = ["ECDSA P-256", "X25519", "AES-GCM"];
// Each kind of key, kept as it can't be read out and as it can: tried one after another, so each is timed alone.
const keyKinds = KINDS.flatMap((kind) =>
  [false, true].map((extractable) => [kind, extractable] as const)
);
// What is kept: the key, and for X25519 its public half's bytes to use it with.
interface Kept {
  at: number;
  key: CryptoKey;
  pub?: ArrayBuffer;
}

async function made(kind: Kind, extractable: boolean): Promise<Kept> {
  const at = Date.now();
  if (kind === "AES-GCM") {
    return {
      key: await crypto.subtle.generateKey(
        { name: "AES-GCM", length: 256 },
        extractable,
        ["encrypt"]
      ),
      at,
    };
  }
  if (kind === "ECDSA P-256") {
    const pair = (await crypto.subtle.generateKey(
      { name: "ECDSA", namedCurve: "P-256" },
      extractable,
      ["sign"]
    )) as CryptoKeyPair;
    return { key: pair.privateKey, at };
  }
  const pair = (await crypto.subtle.generateKey(
    { name: "X25519" },
    extractable,
    ["deriveBits"]
  )) as CryptoKeyPair;
  return {
    key: pair.privateKey,
    pub: await crypto.subtle.exportKey("raw", pair.publicKey),
    at,
  };
}

// The key used once: what a kept key is for.
async function use(kind: Kind, kept: Kept) {
  const data = new Uint8Array(16);
  if (kind === "AES-GCM") {
    await crypto.subtle.encrypt(
      { name: "AES-GCM", iv: new Uint8Array(12) },
      kept.key,
      data
    );
    return;
  }
  if (kind === "ECDSA P-256") {
    await crypto.subtle.sign(
      { name: "ECDSA", hash: "SHA-256" },
      kept.key,
      data
    );
    return;
  }
  const pub = await crypto.subtle.importKey(
    "raw",
    must(kept.pub, "The X25519 key's public half"),
    { name: "X25519" },
    false,
    []
  );
  await crypto.subtle.deriveBits(
    { name: "X25519", public: pub },
    kept.key,
    256
  );
}

// What a read gave back, as plainly as it can be said.
function back(value: unknown): string {
  if (value === undefined) {
    return "read gave back nothing (undefined)";
  }
  if (value === null) {
    return "read gave back null";
  }
  const { key } = value as Kept;
  if (!(key instanceof CryptoKey)) {
    return `read gave back a record without its key (key: ${key === undefined ? "undefined" : String(key)})`;
  }
  return "";
}

const label = (kind: Kind, extractable: boolean) =>
  `${kind}, ${extractable ? "extractable" : "not extractable"}`;
const age = (at: number) =>
  `kept ${Math.round((Date.now() - at) / 1000)} s ago`;

// Zero's own way to keep its key (remote-link.ts newKey): X25519 wrapped under a non-extractable AES-GCM key.
const WRAPPED = "Zero's key: X25519 wrapped under AES-GCM";
// `peer` a throwaway peer's public half, `secret` the SHA-256 of the DH with it as the join's handshake makes it (the
// handle newKey gives), to compare after a reload. Throwaway keys: nothing secret.
type Kept2 = Pairing & { at: number; peer?: string; secret?: string };
const b64 = (buffer: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(buffer)));
export async function secretOf(key: CryptoKey, peer: string) {
  const pub = await crypto.subtle.importKey(
    "raw",
    Uint8Array.from(atob(peer), (c) => c.charCodeAt(0)),
    { name: "X25519" },
    false,
    []
  );
  const bits = await crypto.subtle.deriveBits(
    { name: "X25519", public: pub },
    key,
    256
  );
  return b64(await crypto.subtle.digest("SHA-256", bits));
}
/** The same secret from the unwrapped key as from the handshake's handle when kept: "" if so, else why not. */
export async function sameSecret(read: Kept2): Promise<string> {
  if (!(read.peer && read.secret)) {
    return "kept by an older /diag, without a secret to compare";
  }
  return (await secretOf(await privateKeyOf(read), read.peer)) === read.secret
    ? ""
    : "a different secret";
}
async function wrappedUsed(read: Kept2 | undefined): Promise<string> {
  if (read === undefined) {
    return "read gave back nothing (undefined)";
  }
  if (!(read?.wrap?.aes instanceof CryptoKey)) {
    return `read gave back a record without its AES-GCM key (aes: ${String(read?.wrap?.aes)})`;
  }
  const own = await crypto.subtle.importKey(
    "raw",
    Uint8Array.from(atob(read.publicKey), (c) => c.charCodeAt(0)),
    { name: "X25519" },
    false,
    []
  );
  await crypto.subtle.deriveBits(
    { name: "X25519", public: own },
    await privateKeyOf(read),
    256
  );
  return "";
}

/** Each kind's key, kept, read back on this page and used: as join.ts keeps the pairing. Left there for the reload. */
export async function inIndexedDB(): Promise<Line[]> {
  const lines: Line[] = [];
  try {
    await late(
      idb("readwrite", (s) => s.put({ plain: "text", at: Date.now() }, "plain"))
    );
    const read = await late(
      idb<{ plain?: string }>("readonly", (s) => s.get("plain"))
    );
    lines.push({
      name: "IndexedDB: a plain record",
      ok: read?.plain === "text",
      said: read?.plain === "text" ? "kept and read back" : back(read),
    });
  } catch (e) {
    lines.push({ name: "IndexedDB: a plain record", ok: false, said: said(e) });
  }
  await inTurn(keyKinds, async ([kind, extractable]) => {
    const name = `IndexedDB: ${label(kind, extractable)}`;
    let step = "make";
    try {
      const kept = await made(kind, extractable);
      step = "keep";
      await late(
        idb("readwrite", (s) => s.put(kept, label(kind, extractable)))
      );
      step = "read";
      const read = await late(
        idb<Kept | undefined>("readonly", (s) =>
          s.get(label(kind, extractable))
        )
      );
      const wrong = back(read);
      if (wrong || !read) {
        lines.push({ name, ok: false, said: wrong });
        return;
      }
      step = "use";
      await use(kind, read);
      lines.push({ name, ok: true, said: "kept, read back and used" });
    } catch (e) {
      lines.push({ name, ok: false, said: `${step}: ${said(e)}` });
    }
  });
  let step = "make";
  try {
    const { publicKey, kept, privateKey } = await newKey(false);
    const wrap = must(kept.wrap, "The wrapped key");
    const other = (await crypto.subtle.generateKey({ name: "X25519" }, false, [
      "deriveBits",
    ])) as CryptoKeyPair;
    const peer = b64(await crypto.subtle.exportKey("raw", other.publicKey));
    const record: Kept2 = {
      relay: "",
      mac: "",
      macKey: "",
      publicKey,
      wrap,
      at: Date.now(),
      peer,
      secret: await secretOf(privateKey, peer),
    };
    step = "keep";
    await late(idb("readwrite", (s) => s.put(record, WRAPPED)));
    step = "read, unwrap and use";
    const read = await late(
      idb<Kept2 | undefined>("readonly", (s) => s.get(WRAPPED))
    );
    const wrong =
      (await wrappedUsed(read)) || (read ? await sameSecret(read) : "");
    lines.push({
      name: `IndexedDB: ${WRAPPED}`,
      ok: !wrong,
      said: wrong || "kept, read back, unwrapped; derives the same secret",
    });
  } catch (e) {
    lines.push({
      name: `IndexedDB: ${WRAPPED}`,
      ok: false,
      said: `${step}: ${said(e)}`,
    });
  }
  const plain = await keepsPlain().catch(() => false);
  lines.push({
    name: "Zero keeps its key here",
    ok: null,
    said: plain
      ? "plain, not extractable (this browser keeps it)"
      : "wrapped (this browser loses a plain X25519 key)",
  });
  return lines;
}

/** The keys the last run kept in IndexedDB, read after the reload, before this run replaces them. */
export async function afterReload(): Promise<Line[]> {
  const lines: Line[] = [];
  await inTurn(keyKinds, async ([kind, extractable]) => {
    const name = `After reload, IndexedDB: ${label(kind, extractable)}`;
    try {
      const read = await late(
        idb<Kept | undefined>("readonly", (s) =>
          s.get(label(kind, extractable))
        )
      );
      if (read === undefined) {
        lines.push({ name, ok: null, said: "none kept by a last run" });
        return;
      }
      const wrong = back(read);
      if (wrong) {
        lines.push({ name, ok: false, said: wrong });
      } else {
        await use(kind, read);
        lines.push({
          name,
          ok: true,
          said: `${age(read.at)}, read back and used`,
        });
      }
    } catch (e) {
      lines.push({ name, ok: false, said: said(e) });
    }
  });
  try {
    const read = await late(
      idb<Kept2 | undefined>("readonly", (s) => s.get(WRAPPED))
    );
    if (read === undefined) {
      lines.push({
        name: `After reload, ${WRAPPED}`,
        ok: null,
        said: "none kept by a last run",
      });
    } else {
      const wrong = await wrappedUsed(read);
      lines.push({
        name: `After reload, ${WRAPPED}`,
        ok: !wrong,
        said: wrong || `${age(read.at)}, read back, unwrapped and used`,
      });
      // The join's handshake step, after the navigation: the key unwrapped now agrees with the one the handshake used.
      const different = wrong || (await sameSecret(read));
      lines.push({
        name: "After reload, wrapped key derives the same secret",
        ok:
          !wrong &&
          (different.startsWith("kept by an older") ? null : !different),
        said: different || `the same secret as when kept, ${age(read.at)}`,
      });
    }
  } catch (e) {
    lines.push({ name: `After reload, ${WRAPPED}`, ok: false, said: said(e) });
  }
  return lines;
}

// A worker's memory: what it holds from the last run, then this run's key given to it.
async function heldBy(
  name: string,
  talk: (message: unknown) => Promise<{ held: unknown }>
): Promise<Line[]> {
  const lines: Line[] = [];
  try {
    const { held } = await late(talk({}));
    if (held === null || held === undefined) {
      lines.push({
        name: `After reload, ${name}`,
        ok: null,
        said: "holds nothing (none given, or it was stopped)",
      });
    } else {
      const wrong = back(held);
      if (wrong) {
        lines.push({ name: `After reload, ${name}`, ok: false, said: wrong });
      } else {
        await use("X25519", held as Kept);
        lines.push({
          name: `After reload, ${name}`,
          ok: true,
          said: `${age((held as Kept).at)}, given back and used`,
        });
      }
    }
  } catch (e) {
    lines.push({ name: `After reload, ${name}`, ok: false, said: said(e) });
  }
  try {
    const kept = await made("X25519", false);
    const { held } = await late(talk({ put: kept }));
    const wrong = back(held);
    if (!wrong) {
      await use("X25519", held as Kept);
    }
    lines.push({
      name: `${name}: X25519, not extractable`,
      ok: !wrong,
      said: wrong || "given, given back and used",
    });
  } catch (e) {
    lines.push({
      name: `${name}: X25519, not extractable`,
      ok: false,
      said: said(e),
    });
  }
  return lines;
}

const ask = (to: MessagePort | ServiceWorker, message: unknown) =>
  new Promise<{ held: unknown }>((resolve) => {
    if (to instanceof MessagePort) {
      to.onmessage = (event) => resolve(event.data);
      return to.postMessage(message);
    }
    const channel = new MessageChannel();
    channel.port1.onmessage = (event) => resolve(event.data);
    to.postMessage(message, [channel.port2]);
  });

export async function inWorkers(): Promise<Line[]> {
  const lines: Line[] = [];
  if (typeof SharedWorker === "undefined") {
    lines.push({
      name: "SharedWorker",
      ok: false,
      said: "this browser has no SharedWorker",
    });
  } else {
    const { port } = new SharedWorker(
      new URL("./diag-worker.ts", import.meta.url),
      { type: "module", name: "zero-diag" }
    );
    port.start();
    lines.push(...(await heldBy("SharedWorker", (m) => ask(port, m))));
  }
  if ("serviceWorker" in navigator) {
    try {
      const registration = await late(
        navigator.serviceWorker.register("/diag-sw.js", { scope: "/diag-sw/" }),
        5000
      );
      const worker =
        registration.active ?? registration.waiting ?? registration.installing;
      if (worker && worker.state !== "activated") {
        await late(
          new Promise((done) =>
            worker.addEventListener(
              "statechange",
              () => worker.state === "activated" && done(null)
            )
          ),
          5000
        );
      }
      const active = must(registration.active, "The active service worker");
      lines.push(...(await heldBy("Service worker", (m) => ask(active, m))));
    } catch (e) {
      lines.push({ name: "Service worker", ok: false, said: said(e) });
    }
  } else {
    lines.push({
      name: "Service worker",
      ok: false,
      said: "this browser has no service worker",
    });
  }
  return lines;
}

export async function storage(): Promise<Line[]> {
  const s = navigator.storage;
  if (!s) {
    return [{ name: "navigator.storage", ok: false, said: "missing" }];
  }
  const lines: Line[] = [];
  await inTurn(
    [
      ["storage.persisted()", () => s.persisted()],
      ["storage.persist()", () => s.persist()],
      [
        "storage.estimate()",
        () =>
          s
            .estimate()
            .then(
              (e) => `usage ${e.usage ?? "?"} B of quota ${e.quota ?? "?"} B`
            ),
      ],
    ] as const,
    async ([name, run]) => {
      try {
        const value: string | boolean = await late<string | boolean>(run());
        // Whether the browser keeps this site's storage when space runs low: said, not passed or failed.
        lines.push({ name, ok: null, said: String(value) });
      } catch (e) {
        lines.push({ name, ok: false, said: said(e) });
      }
    }
  );
  return lines;
}

type Capable = typeof PublicKeyCredential & {
  getClientCapabilities?: () => Promise<Record<string, boolean>>;
};

export async function passkeys(): Promise<Line[]> {
  if (typeof PublicKeyCredential === "undefined") {
    return [{ name: "WebAuthn", ok: false, said: "no PublicKeyCredential" }];
  }
  const lines: Line[] = [];
  const pkc = PublicKeyCredential as Capable;
  try {
    const all = pkc.getClientCapabilities
      ? await late(pkc.getClientCapabilities())
      : null;
    if (all) {
      for (const name of [
        "extension:prf",
        "conditionalGet",
        "hybridTransport",
        "passkeyPlatformAuthenticator",
      ]) {
        lines.push({
          name: `capability ${name}`,
          ok: all[name] ?? null,
          said: name in all ? String(all[name]) : "not listed",
        });
      }
      lines.push({
        name: "getClientCapabilities(), in full",
        ok: null,
        said: JSON.stringify(all),
      });
    } else {
      lines.push({
        name: "getClientCapabilities()",
        ok: false,
        said: "not in this browser",
      });
    }
  } catch (e) {
    lines.push({ name: "getClientCapabilities()", ok: false, said: said(e) });
  }
  try {
    const uv = await late(
      PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable()
    );
    lines.push({
      name: "isUserVerifyingPlatformAuthenticatorAvailable()",
      ok: uv,
      said: String(uv),
    });
  } catch (e) {
    lines.push({
      name: "isUserVerifyingPlatformAuthenticatorAvailable()",
      ok: false,
      said: said(e),
    });
  }
  return lines;
}

interface Prf {
  enabled?: boolean;
  results?: { first?: ArrayBuffer };
}
const prfOf = (credential: Credential | null) =>
  (
    (credential as PublicKeyCredential | null)?.getClientExtensionResults() as
      | { prf?: Prf }
      | undefined
  )?.prf;
const same = (a: ArrayBuffer, b: ArrayBuffer) =>
  a.byteLength === b.byteLength &&
  new Uint8Array(a).every((x, i) => x === new Uint8Array(b)[i]);

/**
 * PRF, end to end, only on the user's tap: a throwaway passkey made for this site (named "Zero diagnostics, delete
 * me"), then PRF evaluated twice with one salt. Its outputs are compared, never shown.
 */
export async function prfRoundTrip(): Promise<Line[]> {
  const lines: Line[] = [];
  const salt = new TextEncoder().encode("zero diag prf v1");
  let id: ArrayBuffer;
  try {
    const created = await navigator.credentials.create({
      publicKey: {
        rp: { id: location.hostname, name: "Zero diagnostics" },
        user: {
          id: crypto.getRandomValues(new Uint8Array(16)),
          name: "zero-diagnostics",
          displayName: "Zero diagnostics, delete me",
        },
        challenge: crypto.getRandomValues(new Uint8Array(32)),
        pubKeyCredParams: [
          { type: "public-key", alg: -7 },
          { type: "public-key", alg: -257 },
        ],
        authenticatorSelection: {
          residentKey: "required",
          userVerification: "required",
        },
        extensions: {
          prf: { eval: { first: salt } },
        } as AuthenticationExtensionsClientInputs,
      },
    });
    const prf = prfOf(created);
    id = (created as PublicKeyCredential).rawId;
    lines.push({
      name: "PRF: passkey made",
      ok: true,
      said: `prf.enabled ${String(prf?.enabled)}; output at creation ${prf?.results?.first ? "given" : "not given"}`,
    });
  } catch (e) {
    return [{ name: "PRF: passkey made", ok: false, said: said(e) }];
  }
  const outputs: ArrayBuffer[] = [];
  await inTurn([1, 2], async (n) => {
    try {
      const got = await navigator.credentials.get({
        publicKey: {
          challenge: crypto.getRandomValues(new Uint8Array(32)),
          rpId: location.hostname,
          allowCredentials: [{ type: "public-key", id }],
          userVerification: "required",
          extensions: {
            prf: { eval: { first: salt } },
          } as AuthenticationExtensionsClientInputs,
        },
      });
      const first = prfOf(got)?.results?.first;
      if (first) {
        outputs.push(first);
      }
      lines.push({
        name: `PRF: evaluation ${n}`,
        ok: !!first,
        said: first ? `${first.byteLength} bytes` : "no PRF output",
      });
    } catch (e) {
      lines.push({ name: `PRF: evaluation ${n}`, ok: false, said: said(e) });
    }
  });
  if (outputs.length === 2) {
    lines.push({
      name: "PRF: both evaluations the same",
      ok: same(outputs[0], outputs[1]),
      said: same(outputs[0], outputs[1]) ? "the same" : "different",
    });
  }
  return lines;
}

// Which private key a pairing keeps.
const keyKept = (kept: Pairing) => {
  if (kept.wrap) {
    return "wrapped key";
  }
  return kept.privateKey ? "plain key" : "no private key";
};

// The link to the machine, opened as the app opens it (remote.ts: the SharedWorker's, else this tab's own), then the
// first screen's ops through it, each with its time and size, or the machine's refusal, or no answer. Only sizes and
// times are shown, never what came.
export async function link(
  wait = { open: 20_000, answer: 15_000, board: 5000 }
): Promise<Line[]> {
  const { JOINED, linkPort, pairing } = {
    ...(await import("./remote")),
    ...(await import("./remote-link")),
  };
  const lines: Line[] = [];
  // Bounded: a read IndexedDB never answers would hang every check after it, and the app's connect with it.
  const timeout = new Promise<never>((_, fail) =>
    setTimeout(
      () =>
        fail(new Error(`no answer from IndexedDB in ${wait.open / 1000} s`)),
      wait.open
    )
  );
  const kept = await Promise.race([pairing.read(), timeout]).catch(
    (e) => e as Error
  );
  if (kept instanceof Error) {
    return [
      {
        name: "Link: the pairing",
        ok: false,
        said: `can't be read: ${said(kept)}`,
      },
    ];
  }
  if (!kept) {
    return [
      {
        name: "Link",
        ok: localStorage.getItem(JOINED) ? false : null,
        said: localStorage.getItem(JOINED)
          ? "this browser joined, but its pairing is gone"
          : "this browser isn't joined, nor paired by a link",
      },
    ];
  }
  lines.push({
    name: "Link: the pairing",
    ok: true,
    said: `kept: ${keyKept(kept)}${kept.code ? ", pair link not taken yet" : ""}`,
  });
  let port: MessagePort;
  try {
    const opened = await linkPort();
    ({ port } = opened);
    lines.push({ name: "Link: runs in", ok: null, said: opened.runs });
  } catch (e) {
    return [...lines, { name: "Link: opened", ok: false, said: said(e) }];
  }
  const answers = new Map<string, (text: string) => void>();
  let board: ((bytes: number) => void) | null = null;
  let down: ((why: string) => void) | null = null;
  let up: (() => void) | null = null;
  port.onmessage = (
    event: MessageEvent<{
      type: string;
      text?: string;
      refused?: string;
      why?: string;
    }>
  ) => {
    const m = event.data;
    if (m.type === "up") {
      return up?.();
    }
    if (m.type === "down") {
      return down?.(m.refused ?? m.why ?? "it closed, no reason given");
    }
    if (m.type !== "line" || !m.text) {
      return;
    }
    const line = JSON.parse(m.text);
    if (line.event === "board") {
      board?.(m.text.length);
    } else if (typeof line.id === "string") {
      answers.get(line.id)?.(m.text);
    }
  };
  port.start();
  const timed = <T>(limit: number, run: (done: (v: T) => void) => void) =>
    new Promise<T | "late">((resolve) => {
      const timer = setTimeout(() => resolve("late"), limit);
      run((v) => {
        clearTimeout(timer);
        return resolve(v);
      });
    });
  const started = performance.now();
  const opened = await timed<string>(wait.open, (done) => {
    up = () => done("up");
    down = (why) => done(`down: ${why}`);
    return port.postMessage({ type: "open" });
  });
  const ms = () => `${Math.round(performance.now() - started)} ms`;
  const openedSaid = () => {
    if (opened === "up") {
      return ms();
    }
    return opened === "late" ? `no answer in ${wait.open / 1000} s` : opened;
  };
  lines.push({
    name: "Link: opened",
    ok: opened === "up",
    said: openedSaid(),
  });
  if (opened !== "up") {
    port.postMessage({ type: "close" });
    return lines;
  }
  down = (why) =>
    lines.push({ name: "Link: closed while checking", ok: false, said: why });
  const ops: [string, Record<string, unknown>][] = [
    ["hello", {}],
    ["list", { macs: true }],
    ["workspaces", {}],
    ["subscribe", { lazy: true, macs: true }],
    ["devices", {}],
  ];
  const awaitBoard = (done: (v: number) => void) => {
    board = done;
    return board;
  };
  await inTurn(ops, async ([op, fields]) => {
    const id = `diag-${op}`;
    const at = performance.now();
    const first =
      op === "subscribe" ? timed<number>(wait.board, awaitBoard) : null;
    const got = await timed<string>(wait.answer, (done) => {
      answers.set(id, done);
      return port.postMessage({
        type: "line",
        text: JSON.stringify({ ...fields, op, id }),
      });
    });
    const took = `${Math.round(performance.now() - at)} ms`;
    if (got === "late") {
      lines.push({
        name: `Link: ${op}`,
        ok: false,
        said: `no answer in ${wait.answer / 1000} s`,
      });
    } else {
      const answer = JSON.parse(got);
      lines.push({
        name: `Link: ${op}`,
        ok: answer.ok === true,
        said: answer.ok
          ? `${took}, ${got.length} bytes`
          : `refused (${took}): ${answer.error}`,
      });
    }
    if (first) {
      const bytes = await first;
      lines.push({
        name: "Link: the board (subscribe's first event)",
        ok: bytes !== "late",
        said:
          bytes === "late"
            ? `none in ${wait.board / 1000} s`
            : `${Math.round(performance.now() - at)} ms, ${bytes} bytes`,
      });
      board = null;
    }
  });
  port.postMessage({ type: "close" });
  return lines;
}
