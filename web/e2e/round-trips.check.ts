// What the page asks of zerod, counted against the mock in bun (no browser): the round trips from the key's proof
// to the first screen and to ready, and the outline read once, then extended. Run: bun test ./e2e/round-trips.check.ts
import { afterAll, expect, test } from "bun:test";
import * as Bun from "bun";
import { must } from "../src/lib/must";
import { installPage } from "./fake-browser";

const PAIRING_CODE = /Pairing code: (?<code>\d+)/u;

const port = 48_862;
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
const until = async (done: () => boolean, ms: number) => {
  for (const end = Date.now() + ms; !done(); await Bun.sleep(20)) {
    if (Date.now() > end) {
      throw new Error("Not in time");
    }
  }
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
      this.addEventListener("message", (m) => {
        heard += 1;
        bytes += String(m.data).length;
      });
    }
    send(data: string) {
      const { op } = JSON.parse(data);
      if (op !== "auth") {
        sent.push({
          op,
          heard,
          at:
            zero.state.status === "ready"
              ? "ready"
              : zero.state.rows.length
                ? "drawn"
                : zero.state.status,
        });
      }
      super.send(data);
    }
  } as typeof WebSocket;
  zero.connect();
  await until(() => zero.state.status === "pairing", 5000);
  await zero.pair(code);
  await until(() => zero.state.status === "ready", 5000);

  const load = sent.filter((s) => s.at !== "ready");
  const trips = (list: typeof sent) => new Set(list.map((s) => s.heard)).size;
  console.log(
    `load: ${trips(load)} round trips, ${load.map((s) => s.op).join(" ")}; ${bytes} bytes in`
  );
  expect(load.map((s) => s.op).sort()).toEqual([
    "hello",
    "inbox",
    "list",
    "subscribe",
    "workspaces",
  ]);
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
  await until(
    () =>
      JSON.stringify(zero.state.conversations["s-lead"]?.items ?? []).includes(
        typed
      ),
    5000
  );
  // Asked twice at once (a message and an answer in one burst): still no read.
  const [, again] = await Promise.all([
    zero.outline("s-lead"),
    zero.outline("s-lead"),
  ]);
  expect(outlines()).toBe(1);
  expect(again.length).toBe(first.length + 1);
  expect(again.at(-1)?.text).toBe(typed);
}, 20_000);

test("outline, on a task its workers drive: read once, though the user's last message is out of the items held", async () => {
  const { zero } = await import("../src/lib/zero");
  const report = (n: number) =>
    zero.send("s-dark", `<!-- from: worker -->\nreport ${n}`);
  const dark = () =>
    must(zero.state.conversations["s-dark"], "The conversation of s-dark");
  const mine = (items: any[]) =>
    items.filter(
      (i) => i.kind.type === "user" && !i.kind.text.startsWith("<!-- from: ")
    );
  const finals = (items: any[]) =>
    items.filter(
      (i) =>
        i.kind.type === "agent" && i.kind.finalAnswer && i.status === "done"
    ).length;
  // Sixteen reports, each a turn with its final answer, before the page opens the task: its 40 latest items, as a page
  // coming back holds them, hold none of the user's messages.
  // Apart by a few ms: the mock names items by the time.
  for (let n = 0; n < 16; n += 1) {
    await report(n);
    await Bun.sleep(15);
  }
  const latest = async () =>
    ((await zero.call("recent", { session: "s-dark" })) as any).conversation
      .items as any[];
  for (let end = Date.now() + 15_000; ; await Bun.sleep(100)) {
    const items = await latest();
    if (
      !mine(items).length &&
      items.at(-1).kind.type === "agent" &&
      items.at(-1).status === "done"
    ) {
      break;
    }
    if (Date.now() > end) {
      throw new Error("The reports didn't end");
    }
  }
  await zero.recent("s-dark");
  expect(mine(dark().items)).toEqual([]);

  const outlines = () => sent.filter((s) => s.op === "outline").length;
  const before = outlines();
  const first = await zero.outline("s-dark");
  expect(outlines()).toBe(before + 1);
  // More reports: the outline again on each answer, as the rail asks it, and twice at once on the last.
  for (let n = 16; n < 19; n += 1) {
    const was = finals(dark().items);
    await report(n);
    await until(() => finals(dark().items) > was, 10_000);
    await zero.outline("s-dark");
  }
  const [a, b] = await Promise.all([
    zero.outline("s-dark"),
    zero.outline("s-dark"),
  ]);
  expect(outlines()).toBe(before + 1);
  expect(a).toEqual(first);
  expect(b).toEqual(first);
}, 40_000);

test("outline after a gap: what came while the link was down is read again, once", async () => {
  const { zero } = await import("../src/lib/zero");
  const op = (body: Record<string, unknown>) =>
    fetch(`${page}/op`, { method: "POST", body: JSON.stringify(body) }).then(
      (r) => r.json()
    );
  await zero.recent("s-readme");
  const outlines = () => sent.filter((s) => s.op === "outline").length;
  const before = outlines();
  const first = await zero.outline("s-readme");
  expect(outlines()).toBe(before + 1);

  // Away: a message of the user's from another device, then enough reports to take it past the 40 the page reads back.
  await op({ op: "mockLink", down: true });
  await until(() => zero.state.status === "offline", 5000);
  const phone = `From the phone ${Date.now()}`;
  await op({ op: "send", session: "s-readme", text: phone });
  await Bun.sleep(15);
  for (let n = 0; n < 16; n += 1) {
    await op({
      op: "send",
      session: "s-readme",
      text: `<!-- from: worker -->\naway ${n}`,
    });
    await Bun.sleep(15);
  }
  for (let end = Date.now() + 15_000; ; await Bun.sleep(100)) {
    const items = (await op({ op: "recent", session: "s-readme" })).result
      .conversation.items as any[];
    if (
      !items.some((i) => i.kind.text === phone) &&
      items.at(-1).kind.type === "agent" &&
      items.at(-1).status === "done"
    ) {
      break;
    }
    if (Date.now() > end) {
      throw new Error("The reports didn't end");
    }
  }

  await op({ op: "mockLink", down: false });
  zero.retryNow();
  await until(() => zero.state.status === "ready", 5000);
  const now = await zero.outline("s-readme");
  expect(outlines()).toBe(before + 2);
  expect(now.length).toBe(first.length + 1);
  expect(now.at(-1)?.text).toBe(phone);
}, 40_000);
