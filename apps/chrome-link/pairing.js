// This Chrome's pairing with zerod, kept in the extension's IndexedDB (zero / keys / "link"): zerod's port
// on its machine, its relay and relay id, and its tailnet name (any may be missing), its key (pinned), this Chrome's X25519 key (its
// private half not extractable: the wasm is given only its public half and one DH), the name it pairs as, and the
// link's code until zerod has taken it.

function db() {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("zero", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("keys");
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function run(mode, act) {
  const open = await db();
  return new Promise((resolve, reject) => {
    const request = act(open.transaction("keys", mode).objectStore("keys"));
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  }).finally(() => open.close());
}

export const pairing = {
  get: () =>
    run("readonly", (store) => store.get("link")).catch(() => undefined),
  put: (value) => run("readwrite", (store) => store.put(value, "link")),
  remove: () =>
    run("readwrite", (store) => store.delete("link")).catch(() => {}),
};

/** A pair link from zerod's page: `zero://pair?relay=…&mac=…&key=…&code=…&local=<port>`. Null if it isn't one
 * this build can use. `local` reaches zerod on this machine; `relay` and `mac` reach it from another (job 4), and
 * the relay is taken only as wss://<host> with a relay id, so a link can't send this Chrome anywhere else. */
export function parseLink(text) {
  const query = String(text || "")
    .trim()
    .replace(/^zero:\/\/pair\?/, "");
  if (query === String(text || "").trim()) return null;
  const fields = new URLSearchParams(query.replace(/\+/g, "%2B"));
  const [key, code, local, relay, mac] = [
    "key",
    "code",
    "local",
    "relay",
    "mac",
  ].map((name) => fields.get(name) || "");
  if (!key || !code) return null;
  if (local && (!/^\d{1,5}$/.test(local) || +local < 1 || +local > 65535))
    return null;
  if (
    relay &&
    (!/^wss:\/\/[A-Za-z0-9.-]+(:\d{1,5})?$/.test(relay) ||
      !/^[A-Za-z0-9_-]{16,64}$/.test(mac))
  )
    return null;
  if (!local && !relay) return null;
  try {
    if (atob(key).length !== 32) return null;
  } catch {
    return null;
  }
  return {
    macKey: key,
    code,
    local: local ? +local : 0,
    relay,
    mac: relay ? mac : "",
  };
}

/** zerod's machine's tailnet name, as zerod's attach answer gives it (never a page): a bare MagicDNS host, else null. */
export function tailnetHost(value) {
  return typeof value === "string" &&
    /^[a-z0-9-]+(\.[a-z0-9-]+)*\.ts\.net$/.test(value)
    ? value
    : null;
}

/** Where zerod is tried, in turn: on this machine, over the tailnet (Tailscale Serve), then through its relay. */
export function addresses(kept) {
  const tailnet = tailnetHost(kept.tailnet);
  return [
    kept.local ? `ws://127.0.0.1:${kept.local}/link` : null,
    tailnet ? `wss://${tailnet}/link` : null,
    kept.relay ? `${kept.relay}/phone/${kept.mac}` : null,
  ].filter(Boolean);
}
