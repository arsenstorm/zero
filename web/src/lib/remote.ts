// zerod through a relay, as zero.ts sees it: `relayPaired()` says whether this browser talks to zerod that
// way (taking a pair link from the page's address first), and `RemoteSocket` stands where the loopback bridge's
// WebSocket does: the same JSON lines in and out, `authed` once the link is up, `refused` when a pair link wasn't
// taken. The link itself is remote-link.ts, one per browser (a SharedWorker), or one per tab where there's none.
import {
  type FromLink,
  newKey,
  type Pairing,
  pairing,
  serve,
  type ToLink,
} from "./remote-link";

const CHECK = /^[A-Z0-9]{3}-[A-Z0-9]{3}$/u;
const WS_LOCALHOST_WSS_RELAY =
  /^(?<local>ws:\/\/(?<host>127\.0\.0\.1|localhost|\[::1\])(?<port>:\d+)?|wss:\/\/relay\.withzero\.dev)$/u;

// A pair link opened here: zerod's `zero://pair?relay=…&mac=…&key=…&code=…`, its query as the page's fragment
// (`/#relay=…&mac=…&key=…&code=…`); `zero login`'s also has `check`, the short code its terminal shows (ABC-234).
// The fragment never reaches a server, and is taken off the address at once.
function linkInAddress() {
  const fields = new URLSearchParams(location.hash.slice(1));
  const [relay, mac, key, code] = ["relay", "mac", "key", "code"].map((name) =>
    fields.get(name)
  );
  // Another page's fragment (the account's confirm and reset links) is that page's to read and take off.
  if (!(relay || mac || key || code)) {
    return null;
  }
  history.replaceState(history.state, "", location.pathname + location.search);
  // zerod's relays only, as zerod's allowed_relay allows them: a link naming another isn't taken.
  if (!(relay && mac && key && code && WS_LOCALHOST_WSS_RELAY.test(relay))) {
    return null;
  }
  const check = fields.get("check");
  return {
    relay,
    mac,
    key,
    code,
    check: check && CHECK.test(check) ? check : null,
  };
}

/** The machine this tab just paired with by a link, and its link's check code: the Add screen's (add-machine.tsx),
 *  shown once that machine is in no account and the browser is signed in. This tab's only, taken off by the screen. */
export const ADDING = "zero.adding";
/** The machines an Add couldn't reach, kept in this browser to link later (add-machine.ts Later). */
export const LATER = "zero.addLater";
export interface Adding {
  check: string | null;
  mac: string;
}

// Whether this browser has a relay pairing: one from a pair link in the address replaces any kept. Its key is made
// here (remote-link.ts newKey): WebCrypto X25519, its private half not extractable (wrapped only where the browser
// loses a plain one), kept in IndexedDB. A browser without X25519 can't pair this way (and keeps no key in the
// clear): it says so.
export async function relayPaired(): Promise<boolean> {
  const link = linkInAddress();
  // A read that fails says why (zero.ts shows it on the Pair screen), as does a join's pairing gone since. A new link
  // pairs anyway.
  const kept = await pairing
    .read()
    .catch((error: Error) => (link ? undefined : Promise.reject(error)));
  if (!link) {
    if (kept || !localStorage.getItem(JOINED)) {
      return !!kept;
    }
    localStorage.removeItem(JOINED);
    throw new Error(
      "This browser lost the key it joined your machine with. Join it again from your account"
    );
  }
  // The very link this browser paired by (opened again from a message or history): its pairing holds. A new link from
  // the same zerod (a new code) pairs again, as after this browser was removed.
  const same =
    kept &&
    !kept.code &&
    kept.pairedBy === link.code &&
    kept.relay === link.relay &&
    kept.mac === link.mac;
  if (same && kept.macKey === link.key) {
    return true;
  }
  await pairBy(link, kept);
  sessionStorage.setItem(
    ADDING,
    JSON.stringify({ mac: link.mac, check: link.check } satisfies Adding)
  );
  return true;
}

/** A machine's pairing by its pair code, put in use with a key made here: a pair link's, or /link's (the code
 *  `zero login` showed, which the account server gave the machine for). The link reads it on its next open. Only
 *  zerod's relays. */
export async function pairBy(
  link: { relay: string; mac: string; key: string; code: string },
  kept?: Pairing
) {
  if (!WS_LOCALHOST_WSS_RELAY.test(link.relay)) {
    throw new Error("That machine's relay isn't one Zero uses.");
  }
  const { publicKey, kept: key } = await newKey();
  // A pairing that worked stays behind this one until its code is taken (remote-link.ts refusedCode).
  const previous = kept && !kept.code ? kept : kept?.previous;
  await pairing.put({
    relay: link.relay,
    mac: link.mac,
    macKey: link.key,
    publicKey,
    ...key,
    code: link.code,
    previous,
  });
  localStorage.removeItem(JOINED);
}

/** Set once a join's pairing is kept (join.ts): a pairing gone after it is lost, not never made. */
export const JOINED = "zero.joined";

export const forgetRelay = () => {
  localStorage.removeItem(JOINED);
  return pairing.remove();
};

// The link's port: the browser's SharedWorker (one link for every tab), else a link of this tab's own. The worker is
// asked once, within `PROBE.ms`, whether it sees the pairing: in Chrome on iOS (WKWebView) it doesn't see the tab's
// storage, and an older worker (a dev server's, from before) doesn't answer. Either way this tab runs its own link from
// then on, and `runs` says where and why (/diag shows it).
export const shared = () => typeof SharedWorker !== "undefined";
// `inTab`: why this tab runs its own link, once found (kept for the page's life).
export const PROBE = { ms: 3000, inTab: null as string | null };
export async function linkPort(): Promise<{ port: MessagePort; runs: string }> {
  if (shared() && !PROBE.inTab) {
    let worker: MessagePort;
    try {
      worker = new SharedWorker(
        new URL("./remote-worker.ts", import.meta.url),
        { type: "module", name: "zero-relay" }
      ).port;
    } catch (e) {
      PROBE.inTab = `the worker didn't start: ${e instanceof Error ? e.message : String(e)}`;
      return linkPort();
    }
    const pong = await new Promise<boolean | null>((resolve) => {
      const timer = setTimeout(() => resolve(null), PROBE.ms);
      worker.onmessage = (event: MessageEvent<FromLink>) => {
        if (event.data.type === "pong") {
          clearTimeout(timer);
          resolve(event.data.paired);
        }
      };
      worker.start();
      worker.postMessage({ type: "ping" } satisfies ToLink);
    });
    if (pong) {
      worker.onmessage = null;
      return {
        port: worker,
        runs: "the SharedWorker (shared by this browser's tabs)",
      };
    }
    worker.postMessage({ type: "close" } satisfies ToLink);
    worker.close();
    PROBE.inTab =
      pong === false
        ? "the worker has no pairing"
        : `the worker didn't answer in ${PROBE.ms / 1000} s`;
  }
  const channel = new MessageChannel();
  serve(channel.port2);
  return {
    port: channel.port1,
    runs: `this tab (${PROBE.inTab ?? "no SharedWorker here"})`,
  };
}

// What zero.ts uses of a WebSocket, over the relay link.
export class RemoteSocket {
  readyState: number = WebSocket.CONNECTING;
  onmessage: ((message: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  private port: MessagePort | null = null;

  // A tab leaving (closed, reloaded, an update) tells the link at once, so the worker can let a link no tab uses go.
  private readonly hide = () => this.close();

  constructor() {
    addEventListener("pagehide", this.hide);
    linkPort().then(({ port }) => {
      this.port = port;
      // Closed while the worker was asked: let go of it at once.
      if (this.readyState === WebSocket.CLOSED) {
        port.postMessage({ type: "close" } satisfies ToLink);
        port.close();
        return;
      }
      port.onmessage = (event: MessageEvent<FromLink>) =>
        this.heard(event.data);
      port.start();
      this.post({ type: "open" });
    });
  }

  private post(message: ToLink) {
    this.port?.postMessage(message);
  }

  private heard(message: FromLink) {
    if (this.readyState === WebSocket.CLOSED) {
      return;
    }
    if (message.type === "up") {
      this.readyState = WebSocket.OPEN;
      return this.onmessage?.({ data: JSON.stringify({ event: "authed" }) });
    }
    if (message.type === "line") {
      return this.onmessage?.({ data: message.text });
    }
    if (message.type === "pong") {
      return;
    }
    if (message.refused) {
      this.onmessage?.({
        data: JSON.stringify({ event: "refused", error: message.refused }),
      });
    }
    if (message.forgot) {
      this.onmessage?.({
        data: JSON.stringify({ event: "forgot", mac: message.forgot }),
      });
    }
    if (message.limited) {
      this.onmessage?.({
        data: JSON.stringify({ event: "limited", text: message.limited }),
      });
    }
    if (message.why) {
      this.onmessage?.({
        data: JSON.stringify({ event: "closed", why: message.why }),
      });
    }
    this.ended();
  }

  send(text: string) {
    if (this.readyState === WebSocket.OPEN) {
      this.post({ type: "line", text });
    }
  }

  close() {
    this.ended();
  }

  // The link given up on, not only this tab's use of it: a link that stopped answering would otherwise be the one
  // every Retry got back.
  drop(why?: string) {
    this.post({ type: "drop", why });
    this.ended();
  }

  private ended() {
    if (this.readyState === WebSocket.CLOSED) {
      return;
    }
    this.readyState = WebSocket.CLOSED;
    removeEventListener("pagehide", this.hide);
    this.post({ type: "close" });
    this.port?.close();
    queueMicrotask(() => this.onclose?.());
  }
}
