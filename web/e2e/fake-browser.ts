// The page's browser for bun checks (no browser): its storage as WebKit has it, and what zero.ts reads of a page.

import { must } from "../src/lib/must";

const isX25519 = (value: unknown): boolean =>
  value instanceof CryptoKey
    ? value.algorithm.name === "X25519"
    : !!value &&
      typeof value === "object" &&
      Object.values(value).some(isX25519);

// A minimal IndexedDB: one store per database, events after the call as a browser fires them. A record holding an
// X25519 CryptoKey anywhere reads back as null (WebKit's readOKPKey refuses it, and the whole read fails quietly).
export function webkitIndexedDB() {
  const stores = new Map<string, Map<IDBValidKey, unknown>>();
  const later = (run: () => void) => setTimeout(run, 0);
  const request = <T>() => {
    const r: {
      result?: T;
      error: null;
      onsuccess?: () => void;
      onerror?: () => void;
      onupgradeneeded?: () => void;
    } = { error: null };
    return r;
  };
  return {
    open(name: string) {
      const r = request<null>() as ReturnType<typeof request> & {
        result?: unknown;
      };
      later(() => {
        const fresh = !stores.has(name);
        const db = {
          createObjectStore: () => stores.set(name, new Map()),
          close: () => undefined,
          transaction() {
            const tx: {
              oncomplete?: () => void;
              onabort?: () => void;
              onerror?: () => void;
              objectStore: () => unknown;
            } = {
              objectStore: () => {
                const store = must(stores.get(name), `The store ${name}`);
                const act = (run: () => unknown) => {
                  const q = request<null>() as {
                    result?: unknown;
                    onsuccess?: () => void;
                  };
                  later(() => {
                    q.result = run();
                    q.onsuccess?.();
                    later(() => tx.oncomplete?.());
                  });
                  return q;
                };
                return {
                  get: (key: IDBValidKey) =>
                    act(() =>
                      isX25519(store.get(key)) ? null : store.get(key)
                    ),
                  put: (value: unknown, key: IDBValidKey) =>
                    act(() => {
                      store.set(key, value);
                    }),
                  delete: (key: IDBValidKey) =>
                    act(() => {
                      store.delete(key);
                    }),
                };
              },
            };
            return tx;
          },
        };
        r.result = db;
        if (fresh) {
          r.onupgradeneeded?.();
        }
        r.onsuccess?.();
      });
      return r;
    },
    raw: (name: string) => stores.get(name),
  };
}

/** A page at `origin` for zero.ts: its storage, address, document, and sockets and fetches that name its origin as a
 *  browser's do. */
export function installPage(origin: string) {
  const kept = new Map<string, string>();
  const url = new URL(origin);
  const real = { fetch: globalThis.fetch, WebSocket: globalThis.WebSocket };
  class OriginSocket extends real.WebSocket {
    constructor(address: string | URL) {
      super(address, { headers: { origin } } as never);
    }
  }
  Object.assign(globalThis, {
    indexedDB: webkitIndexedDB(),
    localStorage: {
      getItem: (k: string) => kept.get(k) ?? null,
      setItem: (k: string, v: string) => {
        kept.set(k, v);
      },
      removeItem: (k: string) => {
        kept.delete(k);
      },
    },
    location: {
      origin,
      protocol: url.protocol,
      host: url.host,
      hostname: url.hostname,
      pathname: "/",
      search: "",
      hash: "",
    },
    document: { visibilityState: "visible", addEventListener: () => undefined },
    window: { addEventListener: () => undefined },
    fetch: (input: string | URL | Request, init?: RequestInit) =>
      real.fetch(
        typeof input === "string" && input.startsWith("/")
          ? origin + input
          : input,
        init
      ),
    WebSocket: OriginSocket,
  });
}

// A SharedWorker as a page sees one, its far side played here. `pong`: its answer to the link's ping, as a worker that
// sees the pairing (true) or doesn't (false: WKWebView's, which doesn't see the tab's storage); null never answers (an
// older worker). `refuse`: what it says when opened anyway, as remote-link.ts's says with no pairing.
export function fakeSharedWorker(
  pong: boolean | null,
  refuse = "This browser has no relay pairing"
) {
  return class {
    port: MessagePort;
    constructor() {
      const { port1, port2 } = new MessageChannel();
      this.port = port1;
      port2.onmessage = (event: MessageEvent<{ type: string }>) => {
        if (pong === null) {
          return;
        }
        if (event.data.type === "ping") {
          port2.postMessage({ type: "pong", paired: pong });
        }
        if (event.data.type === "open") {
          port2.postMessage({ type: "down", refused: refuse });
        }
      };
      port2.start();
    }
  };
}
