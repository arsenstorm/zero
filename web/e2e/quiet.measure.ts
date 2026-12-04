// The bytes a page hears from zerod while 50 tasks stream and one is open, against the mock in bun (no browser): as an
// older zerod sends them (SUMMARIES=0: every change) or as a quiet subscriber (summaries of the rest). Not a check:
// it takes MEASURE_MS (5 minutes by default). Run: SUMMARIES=0 bun test --timeout 0 ./e2e/quiet.measure.ts
import { expect, test } from "bun:test";
import { sleep } from "bun";
import { installPage } from "./fake-browser";
import { startMock } from "./mock-run";
import { pollUntil } from "./wait";

const MS = Number(process.env.MEASURE_MS ?? 300_000);
const summaries = process.env.SUMMARIES !== "0";
const { page, code } = await startMock();
const op = (body: Record<string, unknown>) =>
  fetch(`${page}/op`, { method: "POST", body: JSON.stringify(body) }).then(
    (r) => r.json()
  );

test("the bytes heard while 50 tasks stream and one is open", async () => {
  installPage(page);
  let bytes = 0;
  const Socket = globalThis.WebSocket;
  globalThis.WebSocket = class extends Socket {
    constructor(address: string | URL) {
      super(address);
      this.addEventListener("message", (m) => {
        bytes += String(m.data).length;
      });
    }
  } as typeof WebSocket;
  await op({ op: "mockSummaries", on: summaries });
  const { zero } = await import("../src/lib/zero");
  zero.connect();
  await pollUntil(() => zero.state.status === "pairing", 5000);
  await zero.pair(code);
  await pollUntil(() => zero.state.status === "ready", 5000);
  zero.openTask("s-lead");
  await zero.recent("s-lead");
  await op({ op: "mockStreams", count: 50, pace: 50 });
  bytes = 0;
  await sleep(MS);
  await op({ op: "mockStreams", on: false });
  console.log(
    `${summaries ? "summaries" : "every change"}: ${bytes} bytes in ${MS / 1000} s, ${Object.keys(zero.state.conversations).length} conversations held`
  );
  expect(bytes).toBeGreaterThan(0);
}, 0);
