// better-auth as Zero's account server runs it (build-dev/web/accounts-plan.md, section 0): a website account with
// e-mail verification, a fresh sign-in for sensitive changes, reset by e-mail unless the account has a passkey, and a
// backup code. No social provider, no account linking. Nothing here reaches a machine.

import { passkey } from "@better-auth/passkey";
import { betterAuth } from "better-auth";
import { type MailEnv, send, words } from "./mail";
import { after, gate, methodOf, passkeyOf, zero } from "./zero";

export type Env = MailEnv & {
  DB: D1Database;
  /** The console's static files (apps/console/dist). */
  ASSETS: Fetcher;
  /** A Worker secret (`wrangler secret put BETTER_AUTH_SECRET`), never in D1 or the repo. */
  BETTER_AUTH_SECRET: string;
  /** The console's origin, as the browser sends it: https://console.withzero.dev. */
  ORIGIN: string;
  /** The passkeys' relying party: the console's host. */
  RP_ID: string;
  LIMIT: RateLimit;
  /** Mail to one e-mail: a few a minute. */
  MAIL_LIMIT: RateLimit;
  /** zero login's code redeemed: 5 a minute per session and per address. */
  LINK_LIMIT: RateLimit;
};

type Background = { waitUntil(promise: Promise<unknown>): void };

// biome-ignore lint/suspicious/noExplicitAny: better-auth's database option takes a D1 binding or a node:sqlite one
export function account(
  env: Omit<Env, "DB" | "LIMIT" | "MAIL_LIMIT" | "LINK_LIMIT"> & {
    DB: any;
    // zero login's register counts per machine key once the key signed (zero.ts); absent, nothing counts there.
    LIMIT?: RateLimit;
  },
  background?: Background
) {
  const mail = (to: string, m: { subject: string; text: string }) =>
    send(env, { to, ...m });
  const page = (token: string) => `${env.ORIGIN}/account#verify=${token}`;
  const changing = (token: string) => {
    try {
      return Boolean(
        JSON.parse(
          atob(
            (token.split(".")[1] ?? "").replace(/-/gu, "+").replace(/_/gu, "/")
          )
        ).updateTo
      );
    } catch {
      return false;
    }
  };
  return betterAuth({
    account: { accountLinking: { enabled: false } },
    advanced: {
      // Mail goes after the answer, so a route answers in the same time whether or not it mails.
      backgroundTasks: background
        ? { handler: (promise) => background.waitUntil(promise) }
        : undefined,
      defaultCookieAttributes: { sameSite: "strict" },
      ipAddress: { disableIpTracking: true },
      useSecureCookies: true,
    },
    appName: "Zero",
    basePath: "/api/auth",
    baseURL: env.ORIGIN,
    database: env.DB,
    databaseHooks: {
      // better-auth always writes the user agent (no switch): a session keeps neither it nor an IP. It keeps how it was
      // signed in, which the gate reads for the strong changes, and by a passkey, which one (/zero/wrap).
      session: {
        create: {
          before: async (session, context) => ({
            data: {
              ...session,
              ipAddress: "",
              method: methodOf(context?.path),
              passkey: passkeyOf(context),
              userAgent: "",
            },
          }),
        },
      },
    },
    emailAndPassword: {
      autoSignIn: false,
      enabled: true,
      minPasswordLength: 12,
      onExistingUserSignUp: ({ user }) =>
        mail(user.email, words.already(env.ORIGIN)),
      onPasswordReset: async ({ user }) => {
        // The reset link proved the mailbox: it also ends a squatter's unverified sign-up.
        await env.DB.prepare(
          `update "user" set "emailVerified" = 1 where "id" = ?`
        )
          .bind(user.id)
          .run();
        await mail(user.email, words.passwordReset());
      },
      requireEmailVerification: true,
      revokeSessionsOnPasswordReset: true,
    },
    emailVerification: {
      autoSignInAfterVerification: true,
      sendOnSignIn: false,
      sendOnSignUp: true,
      // The links open the page, which then calls the API: a mail scanner that fetches a link verifies nothing.
      // A sign-up's link asks for its password on the page; a new address's link (an e-mail change) doesn't.
      sendVerificationEmail: ({ user, token }) =>
        mail(
          user.email,
          (changing(token) ? words.newEmail : words.verify)(page(token))
        ),
    },
    hooks: { after: after(env), before: gate() },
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
      zero(env),
    ],
    // Cloudflare's limiter does it in front (index.ts): better-auth's would key a table by IP.
    rateLimit: { enabled: false },
    secret: env.BETTER_AUTH_SECRET,
    session: {
      additionalFields: {
        method: { input: false, required: false, type: "string" },
        passkey: { input: false, required: false, type: "string" },
      },
      freshAge: 600,
    },
    telemetry: { enabled: false },
    trustedOrigins: [env.ORIGIN],
    user: {
      additionalFields: {
        backup: {
          input: false,
          required: false,
          returned: false,
          type: "string",
        },
      },
      changeEmail: {
        enabled: true,
        sendChangeEmailConfirmation: ({ user, newEmail, token }) =>
          mail(user.email, words.changeEmail(page(token), newEmail)),
        updateEmailWithoutVerification: false,
      },
      deleteUser: {
        afterDelete: async (user) => {
          await mail(user.email, words.deleted());
        },
        enabled: true,
      },
    },
    verification: { storeIdentifier: "hashed" },
  });
}
