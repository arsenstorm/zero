// web/src/lib/remote.ts in a headless Chromium (never the user's Chrome): the page from vite on 127.0.0.1, a
// zerod with a home of its own and the fake agent on a relay (wrangler dev of apps/relay, or RELAY=wss://…).
// Checks: a pair link in the address pairs and leaves the address; the key isn't extractable; two tabs share one
// link and get their own answers; a reload links again without a code; the used link is refused and forgotten.
//
//   sh web/noise/build.sh; cargo build -p zerod --features standalone
//   ZEROD=<that zerod> [RELAY=wss://relay.withzero.dev] node web/noise/browser/transport.mjs
// Exits 1 if any check fails.

import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync } from "node:fs";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";

const WHITESPACE = /\s+/u;

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../../..");
const zerod = process.env.ZEROD;
if (!(zerod && existsSync(zerod))) {
  throw new Error("ZEROD: the zerod built with --features standalone");
}
const [relayPort, inspectorPort, vitePort] = [48_711, 48_712, 48_720];
const work = join(root, "build-beta/relay-d2");
mkdirSync(work, { recursive: true });
const run = mkdtempSync(join(work, "run-"));

const children = [];
process.on("exit", () => {
  for (const child of children) {
    try {
      process.kill(-child.pid, "SIGTERM");
    } catch {
      // Already gone.
    }
  }
});

function start(command, args, options, heard) {
  const child = spawn(command, args, {
    ...options,
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
  });
  children.push(child);
  return new Promise((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error(`${command}: nothing in time`)),
      120_000
    );
    for (const stream of [child.stdout, child.stderr]) {
      createInterface({ input: stream }).on("line", (line) => {
        if (process.env.VERBOSE) {
          console.error(`[${command.split("/").pop()}] ${line}`);
        }
        const got = heard(line);
        if (got) {
          clearTimeout(timer);
          resolve(got);
        }
      });
    }
    child.on("exit", (code) => reject(new Error(`${command} exited ${code}`)));
  });
}

const env = {
  ...process.env,
  WRANGLER_SEND_METRICS: "false",
  WRANGLER_LOG_PATH: join(work, "logs"),
  XDG_CONFIG_HOME: join(work, "config"),
};
const relay = process.env.RELAY ?? `ws://127.0.0.1:${relayPort}`;
if (!process.env.RELAY) {
  await start(
    "npx",
    [
      "-y",
      "wrangler@latest",
      "dev",
      "-c",
      "wrangler.beta.toml",
      "--ip",
      "127.0.0.1",
      "--port",
      `${relayPort}`,
      "--inspector-port",
      `${inspectorPort}`,
      "--persist-to",
      join(work, "state"),
    ],
    { cwd: join(root, "apps/relay"), env },
    (line) => line.includes("Ready on")
  );
}
const link = await start(
  zerod,
  [
    "serve",
    "--port",
    "0",
    "--fake-agent",
    "--home",
    join(run, "zerod"),
    "--socket",
    join(run, "zerod.sock"),
    "--relay",
    relay,
  ],
  { env: { ...process.env, HOME: run } },
  (line) =>
    line.split(WHITESPACE).find((word) => word.startsWith("zero://pair?"))
);
await start(
  join(root, "web/node_modules/.bin/vite"),
  [
    "serve",
    "--bypass-lock",
    "--host",
    "127.0.0.1",
    "--port",
    `${vitePort}`,
    "--strictPort",
  ],
  {
    cwd: join(root, "web"),
    env: { ...process.env, ZERO_URL: "http://127.0.0.1:9" },
  },
  (line) => line.includes(`${vitePort}`)
);
const query = link.slice("zero://pair?".length);
const origin = `http://127.0.0.1:${vitePort}`;

// In the page: a RemoteSocket, its lines collected; `ask` sends a request and waits for its answer.
async function socket() {
  const { RemoteSocket } = await import("/src/lib/remote.ts");
  const lines = [];
  const s = new RemoteSocket();
  s.onmessage = ({ data }) => lines.push(JSON.parse(data));
  s.onclose = () => lines.push({ closed: true });
  const until = (test, ms = 20_000) => {
    const end = Date.now() + ms;
    // A look every 50 ms until the line is in or the time is up.
    const look = async () => {
      if (Date.now() >= end) {
        return null;
      }
      const found = lines.find(test);
      if (found) {
        return found;
      }
      await new Promise((r) => setTimeout(r, 50));
      return look();
    };
    return look();
  };
  window.zeroProbe = { s, lines, until };
  return (await until((l) => l.event || l.closed))?.event ?? "closed";
}

const results = [];
const check = (name, ok, detail) => {
  results.push({ name, ok: !!ok });
  console.log(
    `${ok ? "ok  " : "FAIL"} ${name}${!ok && detail !== undefined ? `: ${JSON.stringify(detail)}` : ""}`
  );
};

const browser = await chromium.launch();
try {
  const context = await browser.newContext();
  const page = await context.newPage();
  page.on(
    "pageerror",
    (e) => process.env.VERBOSE && console.error("[page]", e.message)
  );
  await page.goto(`${origin}/#${query}`);
  const paired = await page.evaluate(async () => {
    const { relayPaired } = await import("/src/lib/remote.ts");
    const { pairing } = await import("/src/lib/remote-link.ts");
    const ok = await relayPaired();
    const kept = await pairing.get();
    return {
      ok,
      hash: location.hash,
      extractable: kept?.privateKey.extractable,
      code: !!kept?.code,
    };
  });
  check("a pair link pairs", paired.ok && paired.code, paired);
  check("the link leaves the address", paired.hash === "", paired.hash);
  check(
    "the key isn't extractable",
    paired.extractable === false,
    paired.extractable
  );

  check("the first tab is linked", (await page.evaluate(socket)) === "authed");
  const list = await page.evaluate(() => {
    window.zeroProbe.s.send(JSON.stringify({ op: "list", id: 7 }));
    return window.zeroProbe.until((l) => l.id === 7);
  });
  check("its request is answered with its own id", list?.ok, list);

  const second = await context.newPage();
  await second.goto(`${origin}/`);
  check(
    "a second tab shares the link",
    (await second.evaluate(socket)) === "authed"
  );
  const both = await Promise.all(
    [page, second].map((p, n) =>
      p.evaluate(async (index) => {
        window.zeroProbe.s.send(JSON.stringify({ op: "workspaces", id: 1 }));
        const answer = await window.zeroProbe.until((l) => l.id === 1);
        return {
          n: index,
          answers: window.zeroProbe.lines.filter((l) => l.id === 1).length,
          ok: answer?.ok,
        };
      }, n)
    )
  );
  check(
    "each tab gets its own answer, once",
    both.every((b) => b.ok && b.answers === 1),
    both
  );
  const started = await second.evaluate(async () => {
    await window.zeroProbe.s.send(JSON.stringify({ op: "subscribe", id: 2 }));
    await window.zeroProbe.until((l) => l.id === 2);
    return true;
  });
  const event = await page.evaluate(() =>
    window.zeroProbe.until(
      (l) => typeof l.event === "string" && l.event !== "authed",
      3000
    )
  );
  check("events reach every tab", started && event !== null, event);

  const stored = await page.evaluate(
    async () =>
      !!(await (await import("/src/lib/remote-link.ts")).pairing.get())?.code
  );
  check("the code is spent once linked", stored === false);

  await second.close();
  await page.reload();
  const kept = await page.evaluate(async () =>
    (await import("/src/lib/remote.ts")).relayPaired()
  );
  const again = kept && (await page.evaluate(socket));
  check("a reload links again without a code", again === "authed", again);
  await context.close();

  const other = await browser.newContext();
  const used = await other.newPage();
  await used.goto(`${origin}/#${query}`);
  const refused = await used.evaluate(async () => {
    const { relayPaired } = await import("/src/lib/remote.ts");
    await relayPaired();
    const { RemoteSocket } = await import("/src/lib/remote.ts");
    const lines = [];
    const s = new RemoteSocket();
    s.onmessage = ({ data }) => lines.push(JSON.parse(data));
    await new Promise((r) => {
      s.onclose = r;
      return s.onclose;
    });
    const { pairing } = await import("/src/lib/remote-link.ts");
    return { lines, kept: !!(await pairing.get()) };
  }, undefined);
  check(
    "a used pair link is refused",
    refused.lines.some((l) => l.event === "refused"),
    refused
  );
  check("and its pairing forgotten", !refused.kept, refused);
  await other.close();

  // A link naming a relay zerod wouldn't use: not taken, and still taken off the address (nothing is dialled).
  const elsewhere = await (await browser.newContext()).newPage();
  await elsewhere.goto(
    `${origin}/#${query.replace(/relay=[^&]*/u, `relay=${encodeURIComponent("wss://beta-relay.withzero.dev")}`)}`
  );
  const foreign = await elsewhere.evaluate(async () => {
    const taken = await (await import("/src/lib/remote.ts")).relayPaired();
    return {
      taken,
      kept: !!(await (await import("/src/lib/remote-link.ts")).pairing.get()),
      hash: location.hash,
    };
  });
  check(
    "a link to another relay isn't taken",
    !(foreign.taken || foreign.kept) && foreign.hash === "",
    foreign
  );
  await elsewhere.close();
} finally {
  await browser.close();
}
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed}/${results.length} checks`);
process.exit(failed ? 1 : 0);
