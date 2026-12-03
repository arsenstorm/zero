// What the page asks of zero-beta, counted against the mock in bun (no browser): the round trips from the key's proof
// to the first screen and to ready, and the outline read once, then extended. Run: bun test ./e2e/round-trips.check.ts
import { afterAll, expect, test } from "bun:test";
import { installPage } from "./fake-browser";

const port = 48862;
const page = `http://127.0.0.1:${port}`;
const mock = Bun.spawn(["bun", "mock/server.ts"], { cwd: `${import.meta.dir}/..`, env: { ...process.env, MOCK_PORT: String(port) }, stdout: "pipe", stderr: "inherit" });
afterAll(() => mock.kill());

async function pairingCode() {
  const reader = mock.stdout.getReader();
  let out = "";
  while (!/Pairing code: (\d+)/.test(out)) {
    const { value, done } = await reader.read();
    if (done) throw new Error(`The mock ended: ${out}`);
    out += new TextDecoder().decode(value);
  }
  reader.releaseLock();
  return out.match(/Pairing code: (\d+)/)![1];
}
const until = async (done: () => boolean, ms: number) => {
  for (const end = Date.now() + ms; !done(); await Bun.sleep(20)) if (Date.now() > end) throw new Error("Not in time");
};

// Each op sent, with how many lines had come in by then: ops sent on the same count went out together, so the distinct
// counts are the round trips the page waited for.
const sent: { op: string; heard: number; at: string }[] = [];
let heard = 0;
let bytes = 0;

test("load: one round trip to the first screen, two to ready, the board once", async () => {
  const code = await pairingCode();
  installPage(page);
  const { zero } = await import("../src/lib/zero");
  const Socket = globalThis.WebSocket;
  globalThis.WebSocket = class extends Socket {
    constructor(address: string | URL) {
      super(address);
      this.addEventListener("message", (m) => (heard++, (bytes += String(m.data).length)));
    }
    send(data: string) {
      const { op } = JSON.parse(data);
      if (op !== "auth") sent.push({ op, heard, at: zero.state.status === "ready" ? "ready" : zero.state.rows.length ? "drawn" : zero.state.status });
      super.send(data);
    }
  } as typeof WebSocket;
  zero.connect();
  await until(() => zero.state.status === "pairing", 5000);
  await zero.pair(code);
  await until(() => zero.state.status === "ready", 5000);

  const load = sent.filter((s) => s.at !== "ready");
  const trips = (list: typeof sent) => new Set(list.map((s) => s.heard)).size;
  console.log(`load: ${trips(load)} round trips, ${load.map((s) => s.op).join(" ")}; ${bytes} bytes in`);
  expect(load.map((s) => s.op).sort()).toEqual(["hello", "inbox", "list", "subscribe", "workspaces"]);
  expect(trips(load.filter((s) => s.at !== "drawn"))).toBe(1);
  expect(trips(load)).toBe(2);
  expect(zero.state.rows.length).toBeGreaterThan(0);
}, 20_000);

test("outline: read once, then extended from the items held as messages come", async () => {
  const { zero } = await import("../src/lib/zero");
  await zero.recent("s-lead");
  const outlines = () => sent.filter((s) => s.op === "outline").length;
  const first = await zero.outline("s-lead");
  expect(outlines()).toBe(1);
  const typed = `One more ${Date.now()}`;
  await zero.send("s-lead", typed);
  await until(() => JSON.stringify(zero.state.conversations["s-lead"]?.items ?? []).includes(typed), 5000);
  // Asked twice at once (a message and an answer in one burst): still no read.
  const [, again] = await Promise.all([zero.outline("s-lead"), zero.outline("s-lead")]);
  expect(outlines()).toBe(1);
  expect(again.length).toBe(first.length + 1);
  expect(again.at(-1)!.text).toBe(typed);
}, 20_000);
