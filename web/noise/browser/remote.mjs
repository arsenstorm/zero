// The remote path end to end on this machine, deploying nothing (build-dev/web/remote.md): apps/relay/relay.js run by
// `wrangler dev` from wrangler.beta.toml (its own ports and state folder), a zerod with a home of its own and the
// fake agent on that relay, and Playwright's headless browsers (never the user's Chrome) that pair and speak
// Noise_XX through the relay's /phone side, the static key a non-extractable WebCrypto X25519 key that the wasm never
// sees (it is given the key's public half and its one DH). Each browser: pairs, lists tasks, starts one and reads the
// reply, sends a message, answers the ask; is refused a typed key and a Slack token; a page pinning another key sends
// no third message.
//
//   CARGO_TARGET_DIR=… cargo build --release --target wasm32-unknown-unknown   (in web/noise)
//   cargo build -p zerod --features standalone                                      (zerod)
//   ZEROD=<that zerod> CARGO_TARGET_DIR=… [RELAY=wss://relay.withzero.dev] node web/noise/browser/remote.mjs
// Exits 1 if any check fails.

import { spawn } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
} from "node:fs";
import { createServer } from "node:http";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { chromium, firefox, webkit } from "@playwright/test";
import { inTurn } from "./in-turn.mjs";

const WHITESPACE = /\s+/u;

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../../..");
const target = process.env.CARGO_TARGET_DIR ?? join(here, "../target");
const wasm = readFileSync(
  join(target, "wasm32-unknown-unknown/release/zero_noise.wasm")
).toString("base64");
const zerod = process.env.ZEROD;
if (!(zerod && existsSync(zerod))) {
  throw new Error("ZEROD: the zerod built with --features standalone");
}
const [relayPort, inspectorPort] = [48_711, 48_712];
const work = join(root, "build-beta/relay-d2");
mkdirSync(work, { recursive: true });
const run = mkdtempSync(join(work, "run-"));

const children = [];
const stop = () => {
  for (const child of children) {
    try {
      process.kill(-child.pid, "SIGTERM");
    } catch {
      // Already gone.
    }
  }
};
process.on("exit", stop);

/** A child in a process group of its own, its stdout's lines given to `heard` until it returns true. */
function start(command, args, options, heard) {
  const child = spawn(command, args, {
    ...options,
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
  });
  children.push(child);
  return new Promise((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error(`${command}: nothing in time`)),
      120_000
    );
    for (const stream of [child.stdout, child.stderr]) {
      createInterface({ input: stream }).on("line", (line) => {
        if (process.env.VERBOSE) {
          console.error(`[${command.split("/").pop()}] ${line}`);
        }
        const got = heard(line);
        if (got) {
          clearTimeout(timer);
          resolve(got);
        }
      });
    }
    child.on("exit", (code) => reject(new Error(`${command} exited ${code}`)));
  });
}

const env = {
  ...process.env,
  WRANGLER_SEND_METRICS: "false",
  WRANGLER_LOG_PATH: join(work, "logs"),
  XDG_CONFIG_HOME: join(work, "config"),
};
// RELAY=wss://relay.withzero.dev runs against the deployed relay instead (a few frames a browser).
const relay = process.env.RELAY ?? `ws://127.0.0.1:${relayPort}`;
if (!process.env.RELAY) {
  await start(
    "npx",
    [
      "-y",
      "wrangler@latest",
      "dev",
      "-c",
      "wrangler.beta.toml",
      "--ip",
      "127.0.0.1",
      "--port",
      `${relayPort}`,
      "--inspector-port",
      `${inspectorPort}`,
      "--persist-to",
      join(work, "state"),
    ],
    { cwd: join(root, "apps/relay"), env },
    (line) => line.includes("Ready on")
  );
}
const link = await start(
  zerod,
  [
    "serve",
    "--port",
    "0",
    "--fake-agent",
    "--home",
    join(run, "zerod"),
    "--socket",
    join(run, "zerod.sock"),
    "--relay",
    relay,
  ],
  { env: { ...process.env, HOME: run } },
  (line) =>
    line.split(WHITESPACE).find((word) => word.startsWith("zero://pair?"))
);
const invite = Object.fromEntries(
  new URL(link.replace("zero://", "https://x/")).searchParams
);
await onRelay(invite);

/** Until the relay holds zerod's socket: it refuses a phone side before. */
function onRelay({ relay: relayUrl, mac }) {
  const until = Date.now() + 30_000;
  // A try every 250 ms, each after the last one's answer.
  const tryRelay = async () => {
    if (Date.now() >= until) {
      throw new Error("zerod never reached the relay");
    }
    const opened = await new Promise((resolve) => {
      const ws = new WebSocket(`${relayUrl}/phone/${mac}`);
      ws.onopen = () => {
        ws.close();
        return resolve(true);
      };
      ws.onerror = () => resolve(false);
    });
    if (opened) {
      return;
    }
    await new Promise((r) => setTimeout(r, 250));
    return tryRelay();
  };
  return tryRelay();
}

// In the page: everything below runs in the browser.
async function inPage({ wasm: wasmBase64, invite: theInvite, steps }) {
  const bytes = Uint8Array.from(atob(wasmBase64), (c) => c.charCodeAt(0));
  const unbase64 = (text) =>
    Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
  const result = { steps: [] };
  const step = (name, ok, detail) =>
    result.steps.push({ name, ok: !!ok, detail });

  const pair = await crypto.subtle.generateKey({ name: "X25519" }, false, [
    "deriveBits",
  ]);
  const publicKey = new Uint8Array(
    await crypto.subtle.exportKey("raw", pair.publicKey)
  );
  step("static key non-extractable", !pair.privateKey.extractable);

  /** A Noise session in its own wasm instance, through the relay's /phone side. */
  async function connect(pinnedKey, hello) {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    const x = instance.exports;
    const put = (data) => {
      const at = x.alloc(Math.max(data.length, 1));
      new Uint8Array(x.memory.buffer, at, data.length).set(data);
      return [at, data.length];
    };
    const out = (len) =>
      len < 0
        ? null
        : new Uint8Array(x.memory.buffer, x.noise_out(), len).slice();
    // zerod prints its link before its relay socket is up: the relay refuses a phone side until then.
    const opens = (socket) =>
      new Promise((resolve) => {
        socket.onopen = () => resolve(true);
        socket.onerror = () => resolve(false);
      });
    const relayBy = Date.now() + 15_000;
    const openToRelay = async () => {
      const socket = new WebSocket(`${theInvite.relay}/phone/${theInvite.mac}`);
      if (await opens(socket)) {
        return socket;
      }
      if (Date.now() > relayBy) {
        throw new Error("The relay never let this page through");
      }
      await new Promise((r) => setTimeout(r, 250));
      return openToRelay();
    };
    const ws = await openToRelay();
    ws.binaryType = "arraybuffer";
    const frames = [];
    let wake = null;
    let closed = false;
    ws.onmessage = (event) => {
      frames.push(new Uint8Array(event.data));
      wake?.();
    };
    ws.onclose = () => {
      closed = true;
      wake?.();
    };
    // A frame, the socket closing, or 100 ms: whichever comes first.
    const nap = () =>
      new Promise((r) => {
        wake = r;
        setTimeout(r, 100);
      });
    const frame = (ms = 8000) => {
      const end = Date.now() + ms;
      const waitFrame = async () => {
        if (frames.length || closed || Date.now() >= end) {
          return frames.shift() ?? null;
        }
        await nap();
        return waitFrame();
      };
      return waitFrame();
    };
    const [p] = put(publicKey);
    const [e] = put(crypto.getRandomValues(new Uint8Array(32)));
    const [k] = put(pinnedKey);
    ws.send(out(x.noise_start(p, e, k)));
    const second = await frame();
    if (!second) {
      return { refused: "no second message" };
    }
    const re = out(x.noise_second(...put(second)));
    if (!re) {
      ws.close();
      // The session ended inside the wasm: no message 3 (it would carry the code) can be made.
      const [s] = put(new Uint8Array(32));
      return {
        refused: "not the pinned key",
        third: x.noise_third(s, ...put(new Uint8Array(1))),
      };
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
        pair.privateKey,
        256
      )
    );
    const [s] = put(se);
    const third = out(
      x.noise_third(s, ...put(new TextEncoder().encode(JSON.stringify(hello))))
    );
    ws.send(third);

    let next = 0;
    const lines = [];
    const send = (request) => {
      const all = out(
        x.noise_seal(...put(new TextEncoder().encode(JSON.stringify(request))))
      );
      for (let at = 0; at < all.length; ) {
        const n = new DataView(all.buffer).getUint32(at);
        ws.send(all.slice(at + 4, at + 4 + n));
        at += 4 + n;
      }
    };
    const line = () => {
      if (lines.length) {
        return lines.shift();
      }
      // Frames until one opens to a line: empty ones and those still mid-handshake (-2) are passed over.
      const nextLine = async () => {
        const got = await frame();
        if (!got) {
          return null;
        }
        if (!got.length) {
          return nextLine();
        }
        const n = x.noise_open(...put(got));
        if (n === -2) {
          return nextLine();
        }
        if (n < 0) {
          return null;
        }
        return JSON.parse(new TextDecoder().decode(out(n)));
      };
      return nextLine();
    };
    const call = (op, fields = {}) => {
      next += 1;
      const id = next;
      send({ id, op, ...fields });
      // Lines until its answer; the others are kept for whoever reads next.
      const answer = async (kept) => {
        const got = await line();
        if (!got) {
          return { ok: false, error: "closed" };
        }
        if (got.id === id) {
          lines.push(...kept);
          return got;
        }
        return answer([...kept, got]);
      };
      return answer([]);
    };
    const until = async (check) => {
      const got = await line();
      if (!got || check(got)) {
        return got;
      }
      return until(check);
    };
    return { call, until, close: () => ws.close() };
  }

  const pinned = unbase64(theInvite.key);
  if (steps.includes("pin")) {
    const wrong = await connect(crypto.getRandomValues(new Uint8Array(32)), {
      name: "Browser",
      kind: "browser",
      code: theInvite.code,
    });
    step(
      "a page pinning another key is refused at message 2, no third",
      wrong.refused === "not the pinned key" && wrong.third === -1,
      wrong
    );
  }
  const pinnedLink = await connect(pinned, {
    name: "Headless",
    kind: "browser",
    ...(steps.includes("pair") ? { code: theInvite.code } : {}),
  });
  if ("refused" in pinnedLink) {
    step("paired", false, pinnedLink.refused);
    return result;
  }
  const listed = await pinnedLink.call("list");
  step("lists tasks", listed.ok, listed.error);
  if (!listed.ok) {
    return result;
  }
  await pinnedLink.call("subscribe", { lazy: true });
  await pinnedLink.call("inbox");
  const said = (text) => (m) => JSON.stringify(m).includes(text);
  const started = await pinnedLink.call("start", {
    provider: "claude",
    prompt: "hello from a browser",
    workspace: "zero",
  });
  const session = started.result?.session;
  step("starts a task", !!session, started.error);
  step(
    "reads the reply",
    !!(await pinnedLink.until(said("Fake reply to: hello from a browser")))
  );
  const again = await pinnedLink.call("list");
  step(
    "the task is listed",
    JSON.stringify(again.result ?? []).includes(session)
  );
  step(
    "sends a message",
    (await pinnedLink.call("send", { session, text: "please ask me" })).ok
  );
  const ask = await pinnedLink.until(
    (m) => m.event === "ask" && m.ask?.state === "waiting"
  );
  step("an ask comes", !!ask);
  step(
    "answers it",
    ask && (await pinnedLink.call("choose", { ask: ask.ask.id, option: 0 })).ok
  );
  step(
    "the agent reads the answer",
    !!(await pinnedLink.until(said("You chose Yes.")))
  );
  const key = await pinnedLink.call("saveSignIn", {
    signin: {
      cli: "claude",
      kind: "apiKey",
      label: "Typed",
      value: "sk-ant-remote-marker",
    },
  });
  step("a typed key is refused", !key.ok, key.error);
  const slack = await pinnedLink.call("connectSlack", {
    token: "xoxp-remote-marker",
  });
  step("a Slack token is refused", !slack.ok, slack.error);
  pinnedLink.close();
  return result;
}

// The page from a server on loopback, not page.route: Chromium counts a routed page as public, and its Local Network
// Access rule then keeps it off the relay on 127.0.0.1 (a page from withzero.dev reaching relay.withzero.dev is public to
// public). 127.0.0.1 is a secure context, as WebCrypto needs.
const server = createServer((_, response) => response.end("<!doctype html>"));
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const page = `http://127.0.0.1:${server.address().port}/`;

let failed = false;
let first = true;
await inTurn([chromium, firefox, webkit], async (kind) => {
  let browser;
  try {
    browser = await kind.launch({ headless: true });
  } catch {
    console.log(`${kind.name()}: not installed for this Playwright`);
    return;
  }
  const tab = await browser.newPage();
  await tab.goto(page);
  // A code pairs once: each browser after the first gets a fresh one (freshInvite).
  const steps = ["pin", "pair"];
  let result;
  try {
    result = await tab.evaluate(inPage, {
      wasm,
      invite: first ? invite : await freshInvite(),
      steps,
    });
  } catch (error) {
    result = { steps: [{ name: "ran", ok: false, detail: String(error) }] };
  }
  first = false;
  await browser.close();
  for (const s of result.steps) {
    if (!s.ok) {
      failed = true;
    }
    console.log(
      `${kind.name()} ${browser.version()}: ${s.ok ? "ok" : "FAILED"} ${s.name}${s.ok || !s.detail ? "" : ` (${JSON.stringify(s.detail)})`}`
    );
  }
});

/** A new browser code: zerod prints one at start only, so a second zerod on the same home and relay id. */
async function freshInvite() {
  // The one before gone first: a second on the same home would find it still running.
  const before = children.filter((child) => child.spawnfile === zerod);
  children.splice(
    0,
    children.length,
    ...children.filter((child) => !before.includes(child))
  );
  await inTurn(before, async (child) => {
    if (child.exitCode !== null || child.signalCode !== null) {
      return;
    }
    const gone = new Promise((resolve) => child.once("exit", resolve));
    try {
      process.kill(-child.pid, "SIGTERM");
    } catch {
      // Already gone: its exit is in.
    }
    await gone;
  });
  const fresh = await start(
    zerod,
    [
      "serve",
      "--port",
      "0",
      "--fake-agent",
      "--home",
      join(run, "zerod"),
      "--socket",
      join(run, "zerod.sock"),
      "--relay",
      relay,
    ],
    { env: { ...process.env, HOME: run } },
    (line) =>
      line.split(WHITESPACE).find((word) => word.startsWith("zero://pair?"))
  );
  const reinvite = Object.fromEntries(
    new URL(fresh.replace("zero://", "https://x/")).searchParams
  );
  await onRelay(reinvite);
  return reinvite;
}

server.close();
stop();
rmSync(run, { recursive: true, force: true });
process.exit(failed ? 1 : 0);
