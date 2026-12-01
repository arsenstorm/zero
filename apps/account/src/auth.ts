// better-auth as Zero's account server runs it (build-dev/web/accounts-plan.md, section 4). No sendResetPassword, no
// social provider, no account linking, no e-mail of any kind: the server can't hand an account to anyone.

import { passkey } from "@better-auth/passkey";
import { betterAuth } from "better-auth";
import { after, gate, zero } from "./zero";

export type Env = {
  DB: D1Database;
  /** A Worker secret (`wrangler secret put BETTER_AUTH_SECRET`), never in D1 or the repo. */
  BETTER_AUTH_SECRET: string;
  /** The console's origin, as the browser sends it: https://local.console.withzero.dev. */
  ORIGIN: string;
  /** The passkeys' relying party: the console's host. */
  RP_ID: string;
  LIMIT: RateLimit;
};

// biome-ignore lint/suspicious/noExplicitAny: better-auth's database option takes a D1 binding or a node:sqlite one
export function account(env: Omit<Env, "DB" | "LIMIT"> & { DB: any }) {
  return betterAuth({
    account: { accountLinking: { enabled: false } },
    advanced: {
      defaultCookieAttributes: { sameSite: "strict" },
      ipAddress: { disableIpTracking: true },
      useSecureCookies: true,
    },
    appName: "Zero",
    basePath: "/api/auth",
    baseURL: env.ORIGIN,
    database: env.DB,
    databaseHooks: {
      // better-auth always writes the user agent (no switch): a session keeps neither it nor an IP.
      session: {
        create: {
          before: async (session) => ({
            data: { ...session, ipAddress: "", userAgent: "" },
          }),
        },
      },
    },
    emailAndPassword: {
      autoSignIn: true,
      enabled: true,
      minPasswordLength: 12,
    },
    hooks: { after, before: gate(env.ORIGIN) },
    plugins: [
      passkey({
        authenticatorSelection: {
          residentKey: "preferred",
          userVerification: "required",
        },
        origin: env.ORIGIN,
        rpID: env.RP_ID,
        rpName: "Zero",
      }),
      zero(),
    ],
    // Cloudflare's limiter does it in front (index.ts): better-auth's would key a table by IP.
    rateLimit: { enabled: false },
    secret: env.BETTER_AUTH_SECRET,
    session: { freshAge: 600 },
    telemetry: { enabled: false },
    trustedOrigins: [env.ORIGIN],
    user: {
      changeEmail: { enabled: true, updateEmailWithoutVerification: true },
      deleteUser: { enabled: true },
    },
    verification: { storeIdentifier: "hashed" },
  });
}
