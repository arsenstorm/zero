// The browser's key read before the link: IndexedDB that never answers (or fails) is a failed try, counted to the
// lost line with its Retry, never Connecting (skeletons) for good. Bun, no browser, no server needed: the read never
// gets as far as a socket. Run: bun test ./e2e/connect-bound.check.ts
import { expect, test } from "bun:test";
import * as Bun from "bun";
import { installPage } from "./fake-browser";

const until = async (done: () => boolean, ms: number) => {
  for (const end = Date.now() + ms; !done(); await Bun.sleep(20)) {
    if (Date.now() > end) {
      throw new Error("Not in time");
    }
  }
};

test("IndexedDB silent: offline, then lost; answering again: the next try goes on", async () => {
  installPage("http://127.0.0.1:48865");
  const working = globalThis.indexedDB;
  // An open that never fires success or error, as a stuck store would.
  Object.assign(globalThis, { indexedDB: { open: () => ({}) } });
  const { WAIT, linkLost, zero } = await import("../src/lib/zero");
  WAIT.link = 200;
  zero.connect();
  await until(() => zero.state.status === "offline", 1000);
  expect(zero.state.tries).toBe(1);
  // 0.5, 1 and 2 s apart: lost by about 4.5 s.
  await until(() => linkLost(zero.state), 8000);

  Object.assign(globalThis, { indexedDB: working });
  zero.retryNow();
  // No key kept in this storage: the Pair screen, at once.
  await until(() => zero.state.status === "pairing", 2000);
}, 20_000);
