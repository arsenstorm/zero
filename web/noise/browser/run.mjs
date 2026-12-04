// The browser half of web/noise: in each of Playwright's own headless browsers (never the user's Chrome), whether
// WebCrypto keeps an X25519 key non-extractable and agrees with it (remote.md: the static key's DH), and, once the
// .wasm is built, zerod's Noise and the CryptoKit vectors checked from it. No server, no network: the page is
// http://localhost/ (a secure context, as WebCrypto needs) answered by page.route, the .wasm and fixtures handed in.
//
//   cargo build --release --target wasm32-unknown-unknown   (in web/noise; needs the target installed)
//   node web/noise/browser/run.mjs
// Exits 1 if any check fails; prints one line per browser.

import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, firefox, webkit } from "@playwright/test";
import { inTurn } from "./in-turn.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const fixtures = join(here, "../../../crates/zerod/tests/fixtures");
const target = process.env.CARGO_TARGET_DIR ?? join(here, "../target");
const wasmPath = join(target, "wasm32-unknown-unknown/release/zero_noise.wasm");
const wasm = existsSync(wasmPath)
  ? readFileSync(wasmPath).toString("base64")
  : null;
const vectors = ["noise-xx.json", "mesh-vectors.json"].map((name) =>
  readFileSync(join(fixtures, name), "utf8")
);

// Runs in the page (page.evaluate sends only this function's source, so its helpers live inside it).
async function inPage({ wasm: wasmBase64, vectors: vectorFiles, keep }) {
  const derive = async (mine, theirs) =>
    new Uint8Array(
      await crypto.subtle.deriveBits(
        { name: "X25519", public: theirs },
        mine,
        256
      )
    );

  // Stores the private key in IndexedDB as the page keeps it, reads it back, and agrees with it again.
  async function keptAgrees(key, theirs, expected) {
    const db = await new Promise((done, fail) => {
      const open = indexedDB.open("zero", 1);
      open.onupgradeneeded = () => open.result.createObjectStore("keys");
      open.onsuccess = () => done(open.result);
      open.onerror = () => fail(open.error);
    });
    const store = (mode) => db.transaction("keys", mode).objectStore("keys");
    await new Promise((done, fail) =>
      Object.assign(store("readwrite").put(key, "static"), {
        onsuccess: done,
        onerror: fail,
      })
    );
    const back = await new Promise((done, fail) =>
      Object.assign(store("readonly").get("static"), {
        onerror: fail,
        onsuccess: (e) => done(e.target.result),
      })
    );
    const again = await derive(back, theirs);
    return (
      !back.extractable && again.every((byte, at) => byte === expected[at])
    );
  }

  const result = {};
  try {
    const pair = () =>
      crypto.subtle.generateKey({ name: "X25519" }, false, ["deriveBits"]);
    const [a, b] = [await pair(), await pair()];
    const [ab, ba] = [
      await derive(a.privateKey, b.publicKey),
      await derive(b.privateKey, a.publicKey),
    ];
    let exported = true;
    try {
      await crypto.subtle.exportKey("pkcs8", a.privateKey);
    } catch {
      exported = false;
    }
    const agreed = ab.every((byte, at) => byte === ba[at]);
    result.x25519 =
      !(a.privateKey.extractable || exported) && agreed
        ? "non-extractable"
        : "extractable";
    if (keep) {
      result.x25519 += (await keptAgrees(a.privateKey, b.publicKey, ba))
        ? ", kept in IndexedDB"
        : ", NOT kept in IndexedDB";
    } else {
      result.x25519 += ", IndexedDB not checked";
    }
  } catch (error) {
    result.x25519 = `none (${error.name}: ${error.message})`;
  }
  if (!wasmBase64) {
    return result;
  }
  const bytes = Uint8Array.from(atob(wasmBase64), (c) => c.charCodeAt(0));
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const { memory, alloc, release, check } = instance.exports;
  result.vectors = vectorFiles.map((json, kind) => {
    const data = new TextEncoder().encode(json);
    const at = alloc(data.length);
    new Uint8Array(memory.buffer, at, data.length).set(data);
    const held = check(kind, at, data.length) === 0;
    release(at, data.length);
    return held;
  });
  return result;
}

let failed = false;
await inTurn([chromium, firefox, webkit], async (kind) => {
  let browser;
  try {
    browser = await kind.launch({ headless: true });
  } catch {
    console.log(
      `${kind.name()}: not installed for this Playwright (npx playwright install ${kind.name()})`
    );
    return;
  }
  const page = await browser.newPage();
  await page.route("http://localhost/**", (route) =>
    route.fulfill({ contentType: "text/html", body: "<!doctype html>" })
  );
  await page.goto("http://localhost/");
  // WebKit on macOS wraps a CryptoKey it stores with a master key from the login Keychain, and headless it hangs
  // there: the Keychain is out of bounds, so its IndexedDB step is left to a real Safari.
  const result = await page.evaluate(inPage, {
    wasm,
    vectors,
    keep: kind !== webkit,
  });
  const version = browser.version();
  await browser.close();
  const checks = result.vectors
    ? `noise-xx ${result.vectors[0] ? "ok" : "FAILED"}, mesh-vectors ${result.vectors[1] ? "ok" : "FAILED"}`
    : "no .wasm built";
  if (result.vectors?.includes(false)) {
    failed = true;
  }
  console.log(`${kind.name()} ${version}: X25519 ${result.x25519}; ${checks}`);
});
process.exit(failed ? 1 : 0);
