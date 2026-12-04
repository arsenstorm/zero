// /diag's service worker (scope /diag-sw/, so it controls no page): holds in memory what /diag gives it, to see
// whether a key held there outlives a reload. Nothing here is secret: a throwaway key.
let held = null;
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("message", (event) => {
  const port = event.ports[0];
  if (event.data && "put" in event.data) {
    held = event.data.put;
  }
  port.postMessage({ held });
});
