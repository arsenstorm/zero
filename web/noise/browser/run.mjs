// The browser half of web/noise: in each of Playwright's own headless browsers (never the user's Chrome), whether
// WebCrypto keeps an X25519 key non-extractable and agrees with it (remote.md: the static key's DH), and, once the
// .wasm is built, zerod's Noise and the CryptoKit vectors checked from it. No server, no network: the page is
// http://localhost/ (a secure context, as WebCrypto needs) answered by page.route, the .wasm and fixtures handed in.
//
//   cargo build --release --target wasm32-unknown-unknown   (in web/noise; needs the target installed)
//   node web/noise/browser/run.mjs
// Exits 1 if any check fails; prints one line per browser.

import { readFileSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, firefox, webkit } from "playwright";

const here = dirname(fileURLToPath(import.meta.url));
const fixtures = join(here, "../../../crates/zerod/tests/fixtures");
const target = process.env.CARGO_TARGET_DIR ?? join(here, "../target");
const wasmPath = join(target, "wasm32-unknown-unknown/release/zero_noise.wasm");
const wasm = existsSync(wasmPath) ? readFileSync(wasmPath).toString("base64") : null;
const vectors = ["noise-xx.json", "mesh-vectors.json"].map((name) => readFileSync(join(fixtures, name), "utf8"));

async function inPage({ wasm, vectors }) {
  const result = {};
  try {
    const pair = () => crypto.subtle.generateKey({ name: "X25519" }, false, ["deriveBits"]);
    const [a, b] = [await pair(), await pair()];
    const agree = async (mine, theirs) => new Uint8Array(await crypto.subtle.deriveBits({ name: "X25519", public: theirs }, mine, 256));
    const [ab, ba] = [await agree(a.privateKey, b.publicKey), await agree(b.privateKey, a.publicKey)];
    let exported = true;
    try {
      await crypto.subtle.exportKey("pkcs8", a.privateKey);
    } catch {
      exported = false;
    }
    result.x25519 = !a.privateKey.extractable && !exported && ab.every((byte, at) => byte === ba[at]) ? "non-extractable" : "extractable";
  } catch (error) {
    result.x25519 = `none (${error.name}: ${error.message})`;
  }
  if (!wasm) return result;
  const bytes = Uint8Array.from(atob(wasm), (c) => c.charCodeAt(0));
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const { memory, alloc, release, check } = instance.exports;
  result.vectors = vectors.map((json, kind) => {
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
for (const kind of [chromium, firefox, webkit]) {
  let browser;
  try {
    browser = await kind.launch({ headless: true });
  } catch {
    console.log(`${kind.name()}: not installed for this Playwright (npx playwright install ${kind.name()})`);
    continue;
  }
  const page = await browser.newPage();
  await page.route("http://localhost/**", (route) => route.fulfill({ contentType: "text/html", body: "<!doctype html>" }));
  await page.goto("http://localhost/");
  const result = await page.evaluate(inPage, { wasm, vectors });
  const version = browser.version();
  await browser.close();
  const checks = result.vectors ? `noise-xx ${result.vectors[0] ? "ok" : "FAILED"}, mesh-vectors ${result.vectors[1] ? "ok" : "FAILED"}` : "no .wasm built";
  if (result.vectors?.includes(false)) failed = true;
  console.log(`${kind.name()} ${version}: X25519 ${result.x25519}; ${checks}`);
}
process.exit(failed ? 1 : 0);
