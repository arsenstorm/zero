// The link build's port to zerod (build-dev/web/remote-browser.md): Noise XX over a WebSocket to zerod's
// /link on this machine, else on its machine's tailnet (Tailscale Serve, build-dev/web/plan-browser-tailnet.md), else
// through its relay (job 4), as the page's relay link does it (web/src/lib/remote-link.ts, web/PROTOCOL.md "Through a relay"),
// with web/noise's wasm. It stands where Chrome's native port does in the work build: the worker's messages
// ({type: hello | answer | request}) become zerod's ops, and zerod's lines come back as the native host made them
// (crates/zerod/src/browser.rs, `relay`). A sealed hello every 20 s keeps the service worker and the link alive.

import { addresses, pairing, tailnetHost } from "./pairing.js";

const KEEPALIVE = 20_000;
// The relay's limits are per Mac and both ways (apps/relay/relay.js): 100 frames a second after a burst of 1000. This
// Chrome keeps to half, so the page's and zerod's own frames still pass: a long answer (a recording) is paced.
const PACE = { burst: 500, rate: 50 };
// A video goes to zerod as one line, and a line is 64 MB at most (crates/zerod/src/noise.rs, MOST): recordings are
// made at 2 Mbit/s (about 20 MB a minute as sent, not up to 160) and refused past 40 MB (tools.js, RECORD_BYTES).
const BITRATE = 2_000_000;
// Something on this machine's port that takes the socket and never answers: the relay is tried after this. A link
// past its handshake that isn't up by then ends too, as does an up one whose pings go unanswered this many times: the
// worker tries again only once the port ends.
const ANSWER_WITHIN = 8000;
const UNANSWERED = 2;

// Whether the link is through the relay: only it is paced.
let relayed = false;
/** The recording bitrate: offscreen.js's own pick is for a port with no cap on a line. */
export const recordBitrate = () => BITRATE;
const bytes = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
const base64 = (buffer) => btoa(String.fromCharCode(...new Uint8Array(buffer)));

let module = null;
async function noise() {
  module ??= fetch(chrome.runtime.getURL("zero_noise.wasm"))
    .then((response) => response.arrayBuffer())
    .then((buffer) => WebAssembly.compile(buffer))
    // One that failed (the extension's files replaced as it woke) isn't the answer for good.
    .catch((error) => {
      module = null;
      throw error;
    });
  return (await WebAssembly.instantiate(await module, {})).exports;
}

/** This Chrome's new key, for a pairing: X25519, its private half not extractable. */
export async function newKey() {
  const pair = await crypto.subtle.generateKey({ name: "X25519" }, false, [
    "deriveBits",
  ]);
  return {
    privateKey: pair.privateKey,
    publicKey: base64(await crypto.subtle.exportKey("raw", pair.publicKey)),
  };
}

// Dotted versions, compared number by number ("0.10" is newer than "0.9"; a missing part is 0).
const newer = (a, b) => {
  const [x, y] = [a, b].map((v) => v.split(".").map(Number));
  for (let i = 0; i < Math.max(x.length, y.length); i++)
    if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) > (y[i] || 0);
  return false;
};

/** zerod ships `shipped` in the folder this build is loaded from (scripts/install-zerod.sh): when it's newer than this
 * build, Chrome reloads it from there. Once per version, kept, so a folder that wasn't updated never loops. */
export async function reloadFor(shipped) {
  if (!shipped || !newer(shipped, chrome.runtime.getManifest().version))
    return false;
  const { reloadedFor } = await chrome.storage.local.get("reloadedFor");
  if (reloadedFor === shipped) return false;
  await chrome.storage.local.set({ reloadedFor: shipped });
  chrome.runtime.reload();
  return true;
}

export function linkPort() {
  const heard = [];
  const gone = [];
  const waiting = [];
  const queue = [];
  let socket = null;
  let x = null;
  let timer = null;
  let pumping = null;
  let tokens = PACE.burst;
  let filled = Date.now();
  let ended = false;
  let unanswered = 0;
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
  const out = (len) =>
    len < 0
      ? null
      : new Uint8Array(x.memory.buffer, x.noise_out(), len).slice();

  // Frames leave in the order they were sealed (Noise's nonces are), through one queue; through the relay, paced.
  function pump() {
    pumping = null;
    const now = Date.now();
    tokens = Math.min(PACE.burst, tokens + ((now - filled) / 1000) * PACE.rate);
    filled = now;
    while (queue.length && (!relayed || tokens >= 1)) {
      socket.send(queue.shift());
      tokens -= 1;
    }
    if (queue.length)
      pumping = setTimeout(pump, Math.ceil(((1 - tokens) / PACE.rate) * 1000));
  }

  function say(request) {
    const all = out(
      x.noise_seal(...put(new TextEncoder().encode(JSON.stringify(request))))
    );
    if (!all) return end("The link to Zero broke");
    const view = new DataView(all.buffer);
    for (let at = 0; at < all.length; ) {
      const n = view.getUint32(at);
      queue.push(all.slice(at + 4, at + 4 + n));
      at += 4 + n;
    }
    if (!pumping) pump();
  }

  // The worker's messages as zerod's ops, as the native host relays them.
  function send(message) {
    if (message.type === "hello")
      say({ id: "attach", op: "browserAttach", browser: message });
    else if (message.type === "answer")
      say({ op: "browserAnswer", browser: message });
    else if (message.type === "request")
      say({ ...message.request, id: { chrome: message.id } });
  }

  // zerod's lines as the worker reads them.
  function heardLine(message) {
    let shown = null;
    if (message.event === "browserCall")
      shown = {
        type: "call",
        call: message.call,
        tool: message.tool,
        args: message.args,
        task: message.task,
      };
    else if (message.event === "browserState")
      shown = { type: "state", session: message.session, state: message.state };
    else if (message.event === "browserControl")
      shown = {
        type: "control",
        session: message.session,
        action: message.action,
      };
    else if (message.event === "browserLookOnly")
      shown = { type: "lookOnly", on: message.on };
    // The tasks the user let act here though it's Look only (their cards), for the popup.
    else if (message.event === "browserGranted")
      shown = { type: "granted", tasks: message.tasks };
    // A call zerod refused before it came here, for the task's card: why, and the site where there is one.
    else if (message.event === "browserRefused")
      shown = {
        type: "refused",
        session: message.session,
        tool: message.tool,
        why: message.why,
        site: message.site,
      };
    // The hello's answer: the version zerod ships, and its machine's tailnet name while Tailscale serves it.
    else if (message.id === "attach" && message.ok) {
      reloadFor(message.result?.version).catch(() => {});
      keepTailnet(message.result?.tailnet).catch(() => {});
    } else if (message.id?.chrome !== undefined)
      shown = {
        type: "reply",
        id: message.id.chrome,
        ok: message.ok,
        result: message.result,
        error: message.error,
      };
    if (shown) for (const listener of heard) listener(shown);
  }

  /** zerod's tailnet name kept for the next link, or dropped once zerod gives none. A new one moves a relay link
   * there: the port ends once, and the worker links again, the tailnet first. */
  async function keepTailnet(given) {
    const kept = await pairing.get();
    const tailnet = tailnetHost(given) || undefined;
    if (!kept || kept.tailnet === tailnet) return;
    await pairing.put({ ...kept, tailnet });
    if (tailnet && relayed) end("Moving to Tailscale");
  }

  function end(why, tell = true) {
    if (ended) return;
    ended = true;
    port.up = false;
    port.error = why || null;
    relayed = false;
    clearInterval(timer);
    clearTimeout(pumping);
    queue.length = 0;
    socket?.close();
    if (tell) for (const listener of gone) listener(port);
  }

  /** One address tried. True once it proved to be the zerod this Chrome paired with (from then on this socket is
   * the link, and its end is the port's); false if it wasn't reached, or isn't that zerod: the next is tried.
   * The hello, and the pair code in it, go only to the paired key, so a stranger on this machine's port never sees it. */
  function attempt(url, kept, wrong) {
    return new Promise((settle) => {
      const mine = new WebSocket(url);
      mine.binaryType = "arraybuffer";
      socket = mine;
      let step = 0;
      const hello = {
        name: kept.name,
        kind: "extension",
        ...(kept.code ? { code: kept.code } : {}),
      };
      setTimeout(() => {
        if (port.up || ended) return;
        if (step === 0) {
          mine.close();
          return settle(false);
        }
        if (socket === mine) end("Zero didn't answer: trying again");
      }, ANSWER_WITHIN);
      mine.onopen = () => {
        const [publicKey] = put(bytes(kept.publicKey));
        const [ephemeral] = put(crypto.getRandomValues(new Uint8Array(32)));
        const [pinned] = put(bytes(kept.macKey));
        mine.send(out(x.noise_start(publicKey, ephemeral, pinned)));
      };
      mine.onmessage = async (event) => {
        const frame = new Uint8Array(event.data);
        if (step === 0) {
          step = 1;
          const re = out(x.noise_second(...put(frame)));
          if (!re) {
            wrong();
            mine.close();
            return settle(false);
          }
          settle(true);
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
              kept.privateKey,
              256
            )
          );
          mine.send(
            out(
              x.noise_third(
                put(se)[0],
                ...put(new TextEncoder().encode(JSON.stringify(hello)))
              )
            )
          );
          step = 2;
          // Paired once zerod answers: it closes a link it won't serve without a word.
          return say({ id: "up", op: "hello" });
        }
        if (!frame.length) return;
        const n = x.noise_open(...put(frame));
        if (n === -2) return;
        const line = out(n);
        if (!line) return end("The link to Zero broke");
        unanswered = 0;
        let message;
        try {
          message = JSON.parse(new TextDecoder().decode(line));
        } catch {
          return;
        }
        // zerod's word that it doesn't know this Chrome: the only thing that drops its pairing.
        if (message.forgotten === true) {
          end(
            kept.code
              ? "Zero didn't take that link: it was used, or has expired. Make a new one in its page"
              : "Zero doesn't know this Chrome any more: pair it again in its page"
          );
          return pairing.remove();
        }
        if (message.id === "up" && !port.up) {
          port.up = true;
          port.error = null;
          if (kept.code) await pairing.put({ ...kept, code: undefined });
          timer = setInterval(() => {
            if (unanswered++ >= UNANSWERED)
              return end("Zero stopped answering: trying again");
            say({ id: "ping", op: "hello" });
          }, KEEPALIVE);
          for (const message of waiting.splice(0)) send(message);
          return;
        }
        heardLine(message);
      };
      // A bare close keeps the pairing whatever its moment (a restart mid-handshake too): only `forgotten` drops it.
      mine.onclose = () => {
        if (step === 0) return settle(false);
        if (ended) return;
        if (step === 1) return end("The link to Zero broke");
        if (port.up) return end(null);
        end(
          "Zero closed the link: if this Chrome was removed in its Devices, pair it again"
        );
      };
    });
  }

  async function start() {
    const kept = await pairing.get();
    if (!kept) return end("This Chrome isn't paired with Zero");
    let stranger = false;
    for (const url of addresses(kept)) {
      if (ended) return;
      x = await noise();
      relayed = !url.endsWith("/link");
      if (await attempt(url, kept, () => (stranger = true))) return;
    }
    end(
      stranger && !kept.relay
        ? "That isn't the Zero this Chrome paired with: pair it again"
        : kept.relay
          ? "Zero isn't reachable, on this machine or through its relay: is it running?"
          : "Zero isn't reachable on this machine: is it running?"
    );
  }

  start().catch((error) => end(String(error?.message || error)));
  return port;
}
