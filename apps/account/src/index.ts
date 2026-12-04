// The console's Worker: the account API at /api/auth/*, the console's static files for everything else (wrangler.toml
// runs this first only for /api/*). Cloudflare's rate limiter stands in front, per address and path, and per e-mail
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

export default app;
