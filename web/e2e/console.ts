// The console's build as withzero.dev would serve it, for the checks: its files with the headers of its _headers
// (the CSP above all), with /pair and /ws passed to the mock, the page's Origin with them, and /api/* to ACCOUNT_URL.
//   bun e2e/console.ts <dist> [port]   (MOCK_PORT: where the mock is)
// Run by e2e/console.sh, which builds the console into a folder of its own first.
import { existsSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { file as bunFile, serve } from "bun";

const [given, port = "5293"] = process.argv.slice(2);
const dist = resolve(given);
const mock = `127.0.0.1:${process.env.MOCK_PORT ?? 5198}`;
// ACCOUNT_URL: where an account server answers /api/* (e2e/account.sh), else the console has none, as zerod's page.
const account = process.env.ACCOUNT_URL;
const headers: Record<string, string> = {};
for (const line of readFileSync(join(dist, "_headers"), "utf8")
  .split("\n")
  .slice(1)) {
  const header = line.match(/^\s+(?<name>[\w-]+):\s*(?<value>.*)$/u);
  if (header) {
    headers[header[1]] = header[2];
  }
}
// RELAY_URL: a relay on this machine (e2e/join.sh), allowed beside withzero.dev's in the CSP, as a deploy names its own.
if (process.env.RELAY_URL) {
  headers["Content-Security-Policy"] = headers[
    "Content-Security-Policy"
  ].replace(
    "connect-src 'self'",
    `connect-src 'self' ${process.env.RELAY_URL}`
  );
}

interface Pipe {
  origin: string;
  upstream?: WebSocket;
  held: string[];
}
serve<Pipe, never>({
  port: Number(port),
  hostname: "127.0.0.1",
  async fetch(req, server) {
    const url = new URL(req.url);
    const origin = req.headers.get("origin") ?? "";
    if (url.pathname === "/ws") {
      return server.upgrade(req, { data: { origin, held: [] } })
        ? undefined
        : new Response("no", { status: 400 });
    }
    // The account server (apps/account under wrangler dev), as the console's own Worker serves it at /api.
    if (account && url.pathname.startsWith("/api/")) {
      const forwarded = new Headers(req.headers);
      forwarded.set("cf-connecting-ip", "127.0.0.1");
      const answer = await fetch(`${account}${url.pathname}${url.search}`, {
        method: req.method,
        headers: forwarded,
        body: req.method === "GET" ? undefined : await req.arrayBuffer(),
        redirect: "manual",
      });
      const back = new Headers(answer.headers);
      back.delete("content-encoding"); // Bun's fetch has decoded the body already
      back.delete("content-length");
      return new Response(answer.body, {
        status: answer.status,
        headers: back,
      });
    }
    if (url.pathname === "/pair") {
      return fetch(`http://${mock}/pair`, {
        method: req.method,
        headers: { "content-type": "application/json", origin },
        body: await req.text(),
      });
    }
    let file = join(dist, decodeURIComponent(url.pathname));
    if (
      !(file.startsWith(dist) && existsSync(file)) ||
      statSync(file).isDirectory()
    ) {
      file = join(dist, "index.html");
    }
    return new Response(bunFile(file), { headers });
  },
  websocket: {
    open(ws) {
      const upstream = new WebSocket(`ws://${mock}/ws`, {
        headers: { origin: ws.data.origin },
      } as never);
      ws.data.upstream = upstream;
      upstream.onopen = () => {
        for (const m of ws.data.held.splice(0)) {
          upstream.send(m);
        }
      };
      upstream.onmessage = (e) => ws.send(String(e.data));
      upstream.onclose = () => ws.close();
    },
    message(ws, message) {
      const { upstream } = ws.data;
      if (upstream?.readyState === WebSocket.OPEN) {
        upstream.send(String(message));
      } else {
        ws.data.held.push(String(message));
      }
    },
    close(ws) {
      ws.data.upstream?.close();
    },
  },
});
console.log(
  `The console build on http://127.0.0.1:${port}, its CSP on, the mock at ${mock}`
);
