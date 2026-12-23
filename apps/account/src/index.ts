// The console's Worker: the account API at /api/auth/*, the console's static files for everything else (wrangler.toml
// runs this first only for /api/*, /assets/*, /version.json, /refresh and the iPhone app's association file). Cloudflare's rate limiter stands in front, per address and path, and per e-mail
// for the routes that take an e-mail with no session; a second one caps the mail any one e-mail gets.

import { Hono } from "hono";
import { account, type Env } from "./auth";
import { recorded, recording } from "./mail";
import { normalEmail } from "./sig";

const BY_EMAIL = new Set([
  "/api/auth/sign-up/email",
  "/api/auth/sign-in/email",
  "/api/auth/send-verification-email",
  "/api/auth/zero/reset/request",
  "/api/auth/zero/backup/sign-in",
]);

/** The routes that mail an address given in the body. */
const MAILING = new Set([
  "/api/auth/sign-up/email",
  "/api/auth/send-verification-email",
  "/api/auth/zero/reset/request",
]);

const WRITING_READS = [
  "/api/auth/zero/challenge",
  "/api/auth/passkey/generate-",
];

const app = new Hono<{ Bindings: Env }>();

// The recorded mail, for the tests and account.sh only: never on a deployed origin.
app.get("/api/test/mail", (c) =>
  recording(c.env) ? c.json(recorded()) : c.notFound()
);

app.use("/api/auth/*", async (c, next) => {
  // Without one, better-auth signs cookies with its public default secret (it only refuses where NODE_ENV says
  // production): a deploy before `wrangler secret put` would take forgeable sessions.
  const secret = c.env.BETTER_AUTH_SECRET ?? "";
  if (
    secret.length < 32 ||
    secret === "better-auth-secret-12345678901234567890"
  ) {
    return c.json({ message: "The account server isn't set up." }, 503);
  }
  const path = new URL(c.req.url).pathname;
  // Every write, and the reads that write a row (a challenge, a passkey's options). Reading a session isn't counted.
  if (
    c.req.method === "GET" &&
    !WRITING_READS.some((prefix) => path.startsWith(prefix))
  ) {
    return next();
  }
  const address = c.req.header("cf-connecting-ip") ?? "unknown";
  const limits: [RateLimit, string][] = [[c.env.LIMIT, `${address} ${path}`]];
  if (c.req.method === "POST" && BY_EMAIL.has(path)) {
    const email = await c.req.raw
      .clone()
      .json<{ email?: unknown }>()
      .then((body) =>
        typeof body.email === "string" ? normalEmail(body.email) : ""
      )
      .catch(() => "");
    if (email) {
      limits.push([c.env.LIMIT, `${email} ${path}`]);
      if (MAILING.has(path)) {
        limits.push([c.env.MAIL_LIMIT, email]);
      }
    }
  }
  // zero login's code: registered per machine key as well, redeemed 5 a minute per address and per session.
  if (c.req.method === "POST" && path === "/api/auth/zero/link/register") {
    const signing = await c.req.raw
      .clone()
      .json<{ signing?: unknown }>()
      .then((body) => (typeof body.signing === "string" ? body.signing : ""))
      .catch(() => "");
    if (signing) {
      limits.push([c.env.LIMIT, `${signing} ${path}`]);
    }
  }
  if (path === "/api/auth/zero/link/redeem") {
    limits.push([c.env.LINK_LIMIT, address]);
    const session = (c.req.header("cookie") ?? "").match(
      /(?:^|;\s*)(?:__Secure-)?better-auth\.session_token=([^;]+)/u
    )?.[1];
    if (session) {
      limits.push([c.env.LINK_LIMIT, `session ${session}`]);
    }
  }
  for (const [limiter, key] of limits) {
    if (!(await limiter.limit({ key })).success) {
      return c.json({ message: "Too many tries. Wait a minute." }, 429);
    }
  }
  await next();
});

app.on(["GET", "POST"], "/api/auth/*", (c) =>
  account(c.env, c.executionCtx).handler(c.req.raw)
);

// A hashed file (/assets/*). One this build doesn't hold (a page of the build before asks for its own) is a 404: the
// files' fallback would answer it with the page's HTML and 200, which a browser refuses as a script or a style and
// then keeps. A file's name changes with its content, so one that is there never has to be asked for again.
app.get("/assets/*", async (c) => {
  const found = await c.env.ASSETS.fetch(c.req.raw);
  const html = found.headers.get("content-type")?.startsWith("text/html");
  if (found.status === 304) {
    return found;
  }
  if (!found.ok || html) {
    return c.text("Not found", 404, { "cache-control": "no-store" });
  }
  const file = new Response(found.body, found);
  file.headers.set("cache-control", "public, max-age=31536000, immutable");
  return file;
});

// The build this deploy serves, for a page to learn it is of an older one: never kept, never the page's HTML.
app.get("/version.json", async (c) => {
  const found = await c.env.ASSETS.fetch(c.req.raw);
  const json = found.headers.get("content-type")?.includes("json");
  if (!(found.ok && json)) {
    return c.json({ build: null }, 200, { "cache-control": "no-store" });
  }
  const file = new Response(found.body, found);
  file.headers.set("cache-control", "no-store");
  return file;
});

// The iPhone app's claim on this site: passkeys for the console in its web view (Apple reads this file).
app.get("/.well-known/apple-app-site-association", (c) =>
  c.json({ webcredentials: { apps: ["K667TL7H29.com.arsen.zero.ios"] } })
);

// The way out of a stale page: the browser drops everything it cached of this site (never its storage or cookies, so a
// pairing and a sign-in stay), then loads the page anew. The guard's Reload and the page's own "Clear cache" go here.
app.get(
  "/refresh",
  () =>
    new Response(null, {
      status: 303,
      headers: {
        location: "/",
        "clear-site-data": '"cache"',
        "cache-control": "no-store",
      },
    })
);

export default app;
