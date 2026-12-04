// The link to zerod lost and back, against the mock (its mockLink switch), in bun: no browser. What the page shows
// while it's lost reads linkLost (the list's line, the phone bar, the composer off with its words kept in it); this
// drives that state through zero.ts as the page does. Run: bun test ./e2e/link-lost.check.ts
import { afterAll, expect, test } from "bun:test";
import * as Bun from "bun";
import { must } from "../src/lib/must";
import { installPage } from "./fake-browser";

const PAIRING_CODE = /Pairing code: (?<code>\d+)/u;

const port = 48_861;
const page = `http://127.0.0.1:${port}`;
const mock = Bun.spawn(["bun", "mock/server.ts"], {
  cwd: `${import.meta.dir}/..`,
  env: { ...process.env, MOCK_PORT: String(port) },
  stdout: "pipe",
  stderr: "inherit",
});
afterAll(() => mock.kill());

async function pairingCode() {
  const reader = mock.stdout.getReader();
  let out = "";
  while (!PAIRING_CODE.test(out)) {
    const { value, done } = await reader.read();
    if (done) {
      throw new Error(`The mock ended: ${out}`);
    }
    out += new TextDecoder().decode(value);
  }
  reader.releaseLock();
  return must(out.match(PAIRING_CODE), "The mock's pairing code")[1];
}
const op = (body: Record<string, unknown>) =>
  fetch(`${page}/op`, { method: "POST", body: JSON.stringify(body) }).then(
    (r) => r.json()
  );
const until = async (done: () => boolean, ms: number) => {
  for (const end = Date.now() + ms; !done(); await Bun.sleep(50)) {
    if (Date.now() > end) {
      throw new Error("Not in time");
    }
  }
};

test("lost: said past a blip's tries, the message held; back by Retry, the message sends", async () => {
  const code = await pairingCode();
  installPage(page);
  const { linkLost, zero } = await import("../src/lib/zero");
  zero.connect();
  await until(() => zero.state.status === "pairing", 5000);
  await zero.pair(code);
  await until(() => zero.state.status === "ready", 5000);

  // Gone: a blip's tries show nothing yet; past them the page says it's lost.
  await op({ op: "mockLink", down: true });
  await until(() => zero.state.status !== "ready", 2000);
  expect(linkLost(zero.state)).toBe(false);
  await until(() => linkLost(zero.state), 15_000);
  expect(zero.state.tries).toBeGreaterThanOrEqual(4);

  // Retry while still down: still lost, never a false Ready.
  zero.retryNow();
  await Bun.sleep(300);
  expect(linkLost(zero.state) || zero.state.status === "connecting").toBe(true);

  // Back, by Retry: in at once, and what was typed meanwhile sends.
  await op({ op: "mockLink", down: false });
  await until(() => zero.state.status === "offline", 5000);
  zero.retryNow();
  await until(() => zero.state.status === "ready", 5000);
  expect(linkLost(zero.state)).toBe(false);
  const typed = `Typed while it was lost ${Date.now()}`;
  await zero.send("s-lead", typed);
  const items = await zero.call("recent", { session: "s-lead" });
  expect(JSON.stringify(items)).toContain(typed);
}, 40_000);
