// zero-beta through a relay, as zero.ts sees it: `relayPaired()` says whether this browser talks to zero-beta that
// way (taking a pair link from the page's address first), and `RemoteSocket` stands where the loopback bridge's
// WebSocket does: the same JSON lines in and out, `authed` once the link is up, `refused` when a pair link wasn't
// taken. The link itself is remote-link.ts, one per browser (a SharedWorker), or one per tab where there's none.
import { type FromLink, pairing, serve, type ToLink } from "./remote-link";

// In slices: spreading a key's bytes is fine, a file's would overflow the stack (zero.ts has the same).
const base64 = (buffer: ArrayBuffer) => btoa(String.fromCharCode(...new Uint8Array(buffer)));

// A pair link opened here: zero-beta's `zero://pair?relay=…&mac=…&key=…&code=…`, its query as the page's fragment
// (`/#relay=…&mac=…&key=…&code=…`). The fragment never reaches a server, and is taken off the address at once.
function linkInAddress() {
  const fields = new URLSearchParams(location.hash.slice(1));
  const [relay, mac, key, code] = ["relay", "mac", "key", "code"].map((name) => fields.get(name));
  // Another page's fragment (the account's confirm and reset links) is that page's to read and take off.
  if (!relay && !mac && !key && !code) return null;
  history.replaceState(history.state, "", location.pathname + location.search);
  // zero-beta's relays only, as zerod's beta_relay allows them: a link naming another isn't taken.
  if (!relay || !mac || !key || !code || !/^(ws:\/\/(127\.0\.0\.1|localhost|\[::1\])(:\d+)?|wss:\/\/beta-relay\.withzero\.dev)$/.test(relay)) return null;
  return { relay, mac, key, code };
}

// Whether this browser has a relay pairing: one from a pair link in the address replaces any kept. Its key is made
// here: WebCrypto X25519, the private half not extractable, kept in IndexedDB. A browser without X25519 can't pair
// this way (and keeps no key in the clear): it says so.
export async function relayPaired(): Promise<boolean> {
  const link = linkInAddress();
  // A read that fails says why (zero.ts shows it on the Pair screen), as does a join's pairing gone since. A new link
  // pairs anyway.
  const kept = await pairing.read().catch((error: Error) => (link ? undefined : Promise.reject(error)));
  if (!link) {
    if (kept || !localStorage.getItem(JOINED)) return !!kept;
    localStorage.removeItem(JOINED);
    throw new Error("This browser lost the key it joined your machine with. Join it again from your account");
  }
  // The very link this browser paired by (opened again from a message or history): its pairing holds. A new link from
  // the same zero-beta (a new code) pairs again, as after this browser was removed.
  const same = kept && !kept.code && kept.pairedBy === link.code && kept.relay === link.relay && kept.mac === link.mac;
  if (same && kept.macKey === link.key) return true;
  let pair: CryptoKeyPair;
  try {
    pair = (await crypto.subtle.generateKey({ name: "X25519" }, false, ["deriveBits"])) as CryptoKeyPair;
  } catch {
    throw new Error("This browser can't keep a key Zero needs (X25519): open the link in a current Chrome, Firefox or Safari.");
  }
  const publicKey = base64(await crypto.subtle.exportKey("raw", pair.publicKey));
  // A pairing that worked stays behind this one until its code is taken (remote-link.ts refusedCode).
  const previous = kept && !kept.code ? kept : kept?.previous;
  await pairing.put({ relay: link.relay, mac: link.mac, macKey: link.key, privateKey: pair.privateKey, publicKey, code: link.code, previous });
  localStorage.removeItem(JOINED);
  return true;
}

/** Set once a join's pairing is kept (join.ts): a pairing gone after it is lost, not never made. */
export const JOINED = "zero.joined";

export const forgetRelay = () => (localStorage.removeItem(JOINED), pairing.remove());

// The link's port: the browser's SharedWorker, else a link of this tab's own.
function port(): MessagePort {
  if (typeof SharedWorker !== "undefined") {
    return new SharedWorker(new URL("./remote-worker.ts", import.meta.url), { type: "module", name: "zero-relay" }).port;
  }
  const channel = new MessageChannel();
  serve(channel.port2);
  return channel.port1;
}

// What zero.ts uses of a WebSocket, over the relay link.
export class RemoteSocket {
  readyState: number = WebSocket.CONNECTING;
  onmessage: ((message: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  private port = port();

  constructor() {
    this.port.onmessage = (event: MessageEvent<FromLink>) => this.heard(event.data);
    this.port.start();
    this.post({ type: "open" });
  }

  private post(message: ToLink) {
    this.port.postMessage(message);
  }

  private heard(message: FromLink) {
    if (this.readyState === WebSocket.CLOSED) return;
    if (message.type === "up") {
      this.readyState = WebSocket.OPEN;
      return this.onmessage?.({ data: JSON.stringify({ event: "authed" }) });
    }
    if (message.type === "line") return this.onmessage?.({ data: message.text });
    if (message.refused) this.onmessage?.({ data: JSON.stringify({ event: "refused", error: message.refused }) });
    this.ended();
  }

  send(text: string) {
    if (this.readyState === WebSocket.OPEN) this.post({ type: "line", text });
  }

  close() {
    this.ended();
  }

  private ended() {
    if (this.readyState === WebSocket.CLOSED) return;
    this.readyState = WebSocket.CLOSED;
    this.post({ type: "close" });
    this.port.close();
    queueMicrotask(() => this.onclose?.());
  }
}
