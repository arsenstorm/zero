// The beta build's port to zero-beta (build-dev/web/remote-browser.md): Noise XX over a WebSocket to zero-beta's
// /link on this Mac, as the page's relay link does it (web/src/lib/remote-link.ts, web/PROTOCOL.md "Through a relay"),
// with web/noise's wasm. It stands where Chrome's native port does in the work build: the worker's messages
// ({type: hello | answer | request}) become zerod's ops, and zerod's lines come back as the native host made them
// (crates/zerod/src/browser.rs, `relay`). A sealed hello every 20 s keeps the service worker and the link alive.

import { pairing } from "./pairing.js";

const KEEPALIVE = 20_000;
const bytes = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
const base64 = (buffer) => btoa(String.fromCharCode(...new Uint8Array(buffer)));

let module = null;
async function noise() {
  module ??= fetch(chrome.runtime.getURL("zero_noise.wasm"))
    .then((response) => response.arrayBuffer())
    .then((buffer) => WebAssembly.compile(buffer));
  return (await WebAssembly.instantiate(await module, {})).exports;
}

/** This Chrome's new key, for a pairing: X25519, its private half not extractable. */
export async function newKey() {
  const pair = await crypto.subtle.generateKey({ name: "X25519" }, false, ["deriveBits"]);
  return { privateKey: pair.privateKey, publicKey: base64(await crypto.subtle.exportKey("raw", pair.publicKey)) };
}

export function linkPort() {
  const heard = [];
  const gone = [];
  const waiting = [];
  let socket = null;
  let x = null;
  let timer = null;
  let ended = false;
  const port = {
    up: false,
    error: null,
    onMessage: { addListener: (listener) => heard.push(listener) },
    onDisconnect: { addListener: (listener) => gone.push(listener) },
    postMessage(message) {
      if (port.up) send(message);
      else waiting.push(message);
    },
    // As Chrome's own port: the side that disconnects hears nothing.
    disconnect: () => end(null, false),
  };

  const put = (data) => {
    const at = x.alloc(Math.max(data.length, 1));
    new Uint8Array(x.memory.buffer, at, data.length).set(data);
    return [at, data.length];
  };
  const out = (len) => (len < 0 ? null : new Uint8Array(x.memory.buffer, x.noise_out(), len).slice());

  function say(request) {
    const all = out(x.noise_seal(...put(new TextEncoder().encode(JSON.stringify(request)))));
    if (!all) return end("The link to zero-beta broke");
    const view = new DataView(all.buffer);
    for (let at = 0; at < all.length; ) {
      const n = view.getUint32(at);
      socket.send(all.slice(at + 4, at + 4 + n));
      at += 4 + n;
    }
  }

  // The worker's messages as zerod's ops, as the native host relays them.
  function send(message) {
    if (message.type === "hello") say({ id: "attach", op: "browserAttach", browser: message });
    else if (message.type === "answer") say({ op: "browserAnswer", browser: message });
    else if (message.type === "request") say({ ...message.request, id: { chrome: message.id } });
  }

  // zerod's lines as the worker reads them.
  function heardLine(message) {
    let shown = null;
    if (message.event === "browserCall")
      shown = { type: "call", call: message.call, tool: message.tool, args: message.args, task: message.task };
    else if (message.event === "browserState") shown = { type: "state", session: message.session, state: message.state };
    else if (message.id?.chrome !== undefined)
      shown = { type: "reply", id: message.id.chrome, ok: message.ok, result: message.result, error: message.error };
    if (shown) for (const listener of heard) listener(shown);
  }

  function end(why, tell = true) {
    if (ended) return;
    ended = true;
    port.up = false;
    port.error = why || null;
    clearInterval(timer);
    socket?.close();
    if (tell) for (const listener of gone) listener(port);
  }

  async function start() {
    const kept = await pairing.get();
    if (!kept) return end("This Chrome isn't paired with zero-beta");
    x = await noise();
    socket = new WebSocket(`ws://127.0.0.1:${kept.local}/link`);
    socket.binaryType = "arraybuffer";
    let step = 0;
    const hello = { name: kept.name, kind: "extension", ...(kept.code ? { code: kept.code } : {}) };
    socket.onopen = () => {
      const [publicKey] = put(bytes(kept.publicKey));
      const [ephemeral] = put(crypto.getRandomValues(new Uint8Array(32)));
      const [pinned] = put(bytes(kept.macKey));
      socket.send(out(x.noise_start(publicKey, ephemeral, pinned)));
    };
    socket.onmessage = async (event) => {
      const frame = new Uint8Array(event.data);
      if (step === 0) {
        step = 1;
        const re = out(x.noise_second(...put(frame)));
        if (!re) return end("That isn't the zero-beta this Chrome paired with: pair it again");
        const theirs = await crypto.subtle.importKey("raw", re, { name: "X25519" }, false, []);
        const se = new Uint8Array(await crypto.subtle.deriveBits({ name: "X25519", public: theirs }, kept.privateKey, 256));
        socket.send(out(x.noise_third(put(se)[0], ...put(new TextEncoder().encode(JSON.stringify(hello))))));
        step = 2;
        // Paired once zero-beta answers: it closes a link it won't serve without a word.
        return say({ id: "up", op: "hello" });
      }
      if (!frame.length) return;
      const n = x.noise_open(...put(frame));
      if (n === -2) return;
      const line = out(n);
      if (!line) return end("The link to zero-beta broke");
      let message;
      try {
        message = JSON.parse(new TextDecoder().decode(line));
      } catch {
        return;
      }
      if (message.id === "up" && !port.up) {
        port.up = true;
        port.error = null;
        if (kept.code) await pairing.put({ ...kept, code: undefined });
        timer = setInterval(() => say({ id: "ping", op: "hello" }), KEEPALIVE);
        for (const message of waiting.splice(0)) send(message);
        return;
      }
      heardLine(message);
    };
    socket.onclose = async () => {
      if (ended) return;
      // Closed before zero-beta answered, a code offered: the code wasn't taken. Its pairing goes.
      if (!port.up && step === 2 && kept.code) {
        await pairing.remove();
        return end("zero-beta didn't take that link: it was used, or has expired. Make a new one in its page");
      }
      if (port.up) return end(null);
      end(
        step === 2
          ? "zero-beta closed the link: if this Chrome was removed in its Devices, pair it again"
          : "zero-beta isn't reachable on this Mac: is it running?"
      );
    };
  }

  start().catch((error) => end(String(error?.message || error)));
  return port;
}
