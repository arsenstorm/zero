// /diag's SharedWorker: as diag-sw.js, in a SharedWorker's memory (alive while a page holds a port to it).
let held: unknown = null;
(self as unknown as { onconnect: (event: MessageEvent) => void }).onconnect = (
  event
) => {
  const port = event.ports[0];
  port.onmessage = (message) => {
    if (message.data && "put" in message.data) {
      held = message.data.put;
    }
    port.postMessage({ held });
  };
};
