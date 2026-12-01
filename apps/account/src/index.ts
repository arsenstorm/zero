// The console's Worker: the account API at /api/auth/*, the console's static files for everything else (wrangler.toml
// runs this first only for /api/*). Cloudflare's rate limiter stands in front, per address and path, and per e-mail
// for the two that take a password with no session.

import { Hono } from "hono";
import { account, type Env } from "./auth";

const BY_EMAIL = new Set([
  "/api/auth/sign-in/email",
  "/api/auth/zero/replace-password",
]);

const app = new Hono<{ Bindings: Env }>();

app.use("/api/auth/*", async (c, next) => {
  const path = new URL(c.req.url).pathname;
  const address = c.req.header("cf-connecting-ip") ?? "unknown";
  const keys = [`${address} ${path}`];
  if (c.req.method === "POST" && BY_EMAIL.has(path)) {
    const email = await c.req.raw
      .clone()
      .json<{ email?: unknown }>()
      .then((body) =>
        typeof body.email === "string" ? body.email.toLowerCase() : ""
      )
      .catch(() => "");
    if (email) {
      keys.push(`${email} ${path}`);
    }
  }
  for (const key of keys) {
    if (!(await c.env.LIMIT.limit({ key })).success) {
      return c.json({ message: "Too many tries. Wait a minute." }, 429);
    }
  }
  await next();
});

app.on(["GET", "POST"], "/api/auth/*", (c) =>
  account(c.env).handler(c.req.raw)
);

export default app;
