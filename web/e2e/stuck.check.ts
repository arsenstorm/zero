// No skeletons for good, against the mock in bun (no browser): an answer that never comes after the link is back
// (mockSilent) runs load() once more, then shows the link as lost with its Retry; a call waiting on a socket that is
// replaced is refused, not left waiting. Run: bun test ./e2e/stuck.check.ts
import { afterAll, expect, test } from "bun:test";
import * as Bun from "bun";
import { must } from "../src/lib/must";
import { installPage } from "./fake-browser";

const PAIRING_CODE = /Pairing code: (?<code>\d+)/u;

const port = 48_864;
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
  for (const end = Date.now() + ms; !done(); await Bun.sleep(20)) {
    if (Date.now() > end) {
      throw new Error("Not in time");
    }
  }
};
let code = "";

test("a call waiting on a socket that is replaced is refused", async () => {
  code = await pairingCode();
  installPage(page);
  const { zero } = await import("../src/lib/zero");
  zero.connect();
  await until(() => zero.state.status === "pairing", 5000);
  await zero.pair(code);
  await until(() => zero.state.status === "ready", 5000);
  await op({ op: "mockSilent", ops: ["settings"] });
  const waiting = zero.call("settings").then(
    () => "answered",
    (e: Error) => e.message
  );
  // Paired again: open() replaces the socket.
  await zero.pair(code);
  expect(
    await Promise.race([waiting, Bun.sleep(2000).then(() => "still waiting")])
  ).toBe("Zero closed the connection");
  await op({ op: "mockSilent", ops: [] });
  await until(() => zero.state.status === "ready", 5000);
}, 20_000);

test("the list never answered after a reconnect: load once more, then lost with Retry; Retry when it answers again", async () => {
  const { WAIT, linkLost, zero } = await import("../src/lib/zero");
  WAIT.load = 600;
  await op({ op: "mockSilent", ops: ["list"] });
  await op({ op: "mockLink", down: true });
  await until(() => zero.state.status === "offline", 5000);
  await op({ op: "mockLink", down: false });
  const at = Date.now();
  zero.retryNow();
  // A try after a failed one stays "offline": Reconnecting… holds.
  expect(zero.state.status).toBe("offline");
  await until(() => linkLost(zero.state), 5000);
  // Twice the bound, not the backoff's tries: about 1.2 s.
  expect(Date.now() - at).toBeLessThan(3000);

  await op({ op: "mockSilent", ops: [] });
  zero.retryNow();
  await until(() => zero.state.status === "ready", 5000);
  expect(linkLost(zero.state)).toBe(false);
  expect(zero.state.rows.length).toBeGreaterThan(0);
  expect(zero.state.workspaces.length).toBeGreaterThan(0);
}, 20_000);

test("a task open here, archived while the link was down: ready again, its conversation gone", async () => {
  const { zero } = await import("../src/lib/zero");
  const gone = must(
    zero.state.rows.find((r) => !r.team?.length),
    "A task with no team"
  ).session;
  await zero.recent(gone);
  expect(zero.state.conversations[gone]).toBeDefined();
  await op({ op: "mockLink", down: true });
  await until(() => zero.state.status === "offline", 5000);
  await op({ op: "archive", session: gone });
  await op({ op: "mockLink", down: false });
  zero.retryNow();
  await until(() => zero.state.status === "ready", 5000);
  expect(zero.state.conversations[gone]).toBeUndefined();
}, 20_000);
