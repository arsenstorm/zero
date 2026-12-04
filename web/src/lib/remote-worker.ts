// The SharedWorker holding the browser's one relay link (remote-link.ts): each tab connects a port.
import { serve } from "./remote-link";

(self as unknown as { onconnect: (event: MessageEvent) => void }).onconnect = (
  event
) => serve(event.ports[0]);
