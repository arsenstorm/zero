// Zero's rules over better-auth (build-dev/web/accounts-plan.md, section 0): an allow-list of endpoints, a fresh
// sign-in for sensitive changes (and a passkey or backup-code one once the account has a passkey), reset by e-mail
// only without a passkey, the backup code, the account's machines (public keys and where each is reached), and the
// columns better-auth fills that the server must not keep.

import type { BetterAuthPlugin } from "better-auth";
import {
  APIError,
  createAuthEndpoint,
  createAuthMiddleware,
  getSessionFromCtx,
  sessionMiddleware,
} from "better-auth/api";
import { setSessionCookie } from "better-auth/cookies";
import { z } from "zod";
import { type MailEnv, send, words } from "./mail";
import {
  DEVICE,
  fields,
  LEASE,
  LINK,
  message,
  normalEmail,
  scope,
  toHex,
  verify,
} from "./sig";

const SIGN_UP = "/sign-up/email";
const ATTACH = "/zero/devices/attach";
const BACKUP_SIGN_IN = "/zero/backup/sign-in";
const WRAP = "/zero/wrap";
const PASSKEY_IN = "/passkey/verify-authentication";
const LEASE_PATH = "/zero/lease";
const LINK_REGISTER = "/zero/link/register";
const LINK_REDEEM = "/zero/link/redeem";

/** Every endpoint the server answers. One a later better-auth adds stays closed until it is named here. */
export const ALLOWED = new Set([
  SIGN_UP,
  "/verify-email",
  "/send-verification-email",
  "/sign-in/email",
  "/sign-out",
  "/get-session",
  "/list-sessions",
  "/revoke-session",
  "/revoke-sessions",
  "/revoke-other-sessions",
  "/change-password",
  "/change-email",
  "/delete-user",
  "/reset-password",
  "/passkey/generate-register-options",
  "/passkey/verify-registration",
  "/passkey/delete-passkey",
  "/passkey/generate-authenticate-options",
  "/passkey/verify-authentication",
  "/passkey/list-user-passkeys",
  "/zero/reset/request",
  BACKUP_SIGN_IN,
  "/zero/backup/new",
  "/zero/password",
  "/zero/challenge",
  "/zero/devices",
  ATTACH,
  "/zero/devices/remove",
  WRAP,
  "/zero/wrap/drop",
  LEASE_PATH,
  LINK_REGISTER,
  LINK_REDEEM,
  "/ok",
]);

/** How a session was signed in, by the endpoint that made it. Anything else is never strong. */
const METHODS: Record<string, string> = {
  [PASSKEY_IN]: "passkey",
  "/sign-in/email": "password",
  "/verify-email": "email",
  [BACKUP_SIGN_IN]: "backup",
};
export const methodOf = (path: string | undefined) => METHODS[path ?? ""] ?? "";
/** The credential a passkey sign-in was made with (the plugin found it by this id and verified it), else none. */
export const passkeyOf = (
  context: { path?: string; body?: unknown } | null | undefined
) =>
  context?.path === PASSKEY_IN
    ? text((context.body as { response?: Body } | undefined)?.response?.id)
    : "";
const STRONG_METHODS = new Set(["passkey", "backup"]);

const FRESH_AGE = 10 * 60 * 1000;
/** A fresh sign-in, under 10 minutes old. */
const FRESH = new Set([
  "/change-password",
  "/change-email",
  "/delete-user",
  "/passkey/generate-register-options",
  "/passkey/verify-registration",
  "/passkey/delete-passkey",
  "/zero/backup/new",
  "/zero/password",
  ATTACH,
  WRAP,
]);
/** Once the account has a passkey: a sign-in by passkey or backup code, so a phished password can't lock the owner out. */
const STRONG = new Set([
  "/change-password",
  "/change-email",
  "/delete-user",
  "/passkey/generate-register-options",
  "/passkey/verify-registration",
  "/passkey/delete-passkey",
  "/zero/backup/new",
]);
/** Always a sign-in by passkey or backup code: it sets a password without the old one. */
const ALWAYS_STRONG = new Set(["/zero/password"]);

// Longer than zerod's 5 minutes for an Allow on the Mac (a Mac kept in another account asks one before its
// statement): an Allow near the end still finds the challenge alive.
export const CHALLENGE_LIFE = 10 * 60 * 1000;
const challengeId = (challenge: string) => `zero-challenge:${challenge}`;
const RESET_LIFE = 30 * 60 * 1000;

const key32 = z.string().refine((s) => {
  try {
    return atob(s).length === 32;
  } catch {
    return false;
  }
}, "a 32-byte key, base64");
// A relay the Mac is on: wss anywhere, ws only on this machine (local runs).
const relay = z
  .string()
  .max(256)
  .refine(
    (s) =>
      /^wss:\/\/[^\s/]+(\/[^\s]*)?$/u.test(s) ||
      /^ws:\/\/(127\.0\.0\.1|localhost|\[::1\])(:\d+)?$/u.test(s)
  );
export const machineSchema = z.object({
  mac: z.string().regex(/^[0-9a-f]{32}$/u),
  noise: key32,
  relay,
  signing: key32,
});
type Machine = z.infer<typeof machineSchema>;
const statementSchema = machineSchema.extend({
  challenge: z.string().regex(/^[0-9a-f]{64}$/u),
  // The Mac's name (its ComputerName), as it says it: a label, outside what it signs.
  // Up to 64 characters as zerod counts them (code points, not UTF-16 units).
  name: z
    .string()
    .regex(/^[^\p{Cc}]+$/u)
    .refine((s) => [...s].length <= 64)
    .optional(),
  signature: z.string(),
});

// G5's lease on a rotating login: one machine of an account refreshes it at a
// time. No session: the machine's signature is its proof, and its key's device row gives the account.
const LEASE_LIFE = 5 * 60 * 1000;
/** How far a machine's clock may be from the Worker's: a signed ask counts for this long either way. */
const LEASE_SKEW = 5 * 60 * 1000;
const count = z.number().int().nonnegative();
const leaseSchema = z.object({
  at: z.number().int(),
  epoch: count,
  generation: count,
  login: z.string().regex(/^[A-Za-z0-9_-]{1,128}$/u),
  signature: z.string().max(128),
  signing: key32,
  want: z.enum(["read", "take", "renew"]),
});
interface Lease {
  epoch: number;
  generation: number;
  holder: string | null;
  until: number;
}
const NO_LEASE: Lease = { epoch: 0, generation: 0, holder: null, until: 0 };
const LEASE_COLUMNS = `"epoch", "generation", "holder", "until"`;
// Each change is one statement (D1 has no transactions): of two takes at once, the second finds the first's row held.
// The holder's own take keeps its epoch, so a repeated or replayed one never fails its next renew.
const TAKE = `insert into "lease" ("userId", "login", "epoch", "holder", "generation", "until") values (?1, ?2, 1, ?3, ?4, ?5)
  on conflict ("userId", "login") do update set
    "epoch" = case when "lease"."holder" = excluded."holder" then "lease"."epoch" else "lease"."epoch" + 1 end,
    "holder" = excluded."holder",
    "generation" = max("lease"."generation", excluded."generation"), "until" = excluded."until"
  where excluded."generation" >= "lease"."generation" and ("lease"."until" < ?6 or "lease"."holder" = excluded."holder")
  returning ${LEASE_COLUMNS}`;
const RENEW = `update "lease" set "until" = ?5, "generation" = max("generation", ?4)
  where "userId" = ?1 and "login" = ?2 and "holder" = ?3 and "epoch" = ?7 and "until" >= ?6
  returning ${LEASE_COLUMNS}`;

// `zero login`'s code (add-machine PLAN.md 7, one code as gh, the user's choice): the machine registers the code's
// SHA-256 with where it is reached, signed, with no session; a signed-in page redeems the code for that row, one session
// only. The code is also the machine's pair code while its `zero login` waits, so this row with the code joins the
// machine (accounts-plan.md 0.12). Kept as a challenge is: a verification row, here for 5 minutes.
const LINK_LIFE = 5 * 60 * 1000;
const linkId = (hash: string) => `zero-link:${hash}`;
/** A typed code as it is hashed: any case, dashes and spaces dropped; 8 symbols of the Secret Key's alphabet. */
const LINK_CODE = /^[2-9A-HJ-NP-TV-Z]{8}$/u;
const machineName = z
  .string()
  .regex(/^[^\p{Cc}]+$/u)
  .refine((s) => [...s].length <= 64);
const linkSchema = machineSchema.extend({
  at: z.number().int(),
  code: z.string().regex(/^[0-9a-f]{64}$/u),
  kind: z.enum(["mac", "linux", "windows"]),
  name: machineName,
  signature: z.string().max(128),
});
interface Link {
  relay: string;
  mac: string;
  noise: string;
  signing: string;
  name: string;
  kind: string;
  madeAt: number;
  from: Network | null;
  session: string | null;
}
type Network = { country: string; city?: string };
/** Where a request came from, as Cloudflare places it: its country, and its city when known. Never its address. */
function networkOf(request: Request | undefined): Network | null {
  const cf = (
    request as
      | (Request & { cf?: { country?: unknown; city?: unknown } })
      | undefined
  )?.cf;
  const country = text(cf?.country);
  const city = text(cf?.city);
  return country ? { country, ...(city ? { city } : {}) } : null;
}

type Body = Record<string, unknown>;
const text = (value: unknown) => (typeof value === "string" ? value : "");

/** A wrapped Secret Key (design-passkey-join.md): 0x01, a 12-byte IV, the 26 symbols and the 16-byte tag, base64. */
const BLOB_LENGTH = 1 + 12 + 26 + 16;
const blob = z.string().refine((s) => {
  try {
    const bytes = atob(s);
    return bytes.length === BLOB_LENGTH && bytes.charCodeAt(0) === 1;
  } catch {
    return false;
  }
}, "a wrapped Secret Key");
interface Wrap {
  blob: string;
  passkeyId: string;
  signing: string;
}
const refuse = (message: string, code?: string) =>
  new APIError("FORBIDDEN", code ? { code, message } : { message });

type Ctx = Parameters<Parameters<typeof createAuthMiddleware>[0]>[0];

// The backup code: ZB- and 26 symbols of the Secret Key's alphabet (130 bits), grouped 6-5-5-5-5. Only its SHA-256 is
// kept: it is random, so a slow hash adds nothing.
const SYMBOLS = "23456789ABCDEFGHJKLMNPQRSTVWXYZ";
function newCode(): string {
  const out: string[] = [];
  while (out.length < 26) {
    for (const byte of crypto.getRandomValues(new Uint8Array(32))) {
      // 248 = 8 * 31: no bias.
      if (byte < 248 && out.length < 26) {
        out.push(SYMBOLS[byte % 31]);
      }
    }
  }
  const s = out.join("");
  return `ZB-${s.slice(0, 6)}-${s.slice(6, 11)}-${s.slice(11, 16)}-${s.slice(16, 21)}-${s.slice(21)}`;
}
async function hashCode(code: string): Promise<string> {
  const canonical = code.toUpperCase().replace(/\s+/gu, "");
  return toHex(
    new Uint8Array(
      await crypto.subtle.digest("SHA-256", new TextEncoder().encode(canonical))
    )
  );
}

async function passkeys(ctx: Ctx, userId: string): Promise<number> {
  return ctx.context.adapter.count({
    model: "passkey",
    where: [{ field: "userId", value: userId }],
  });
}

/** A fresh, and where it must be a strong, sign-in for `path`. */
async function checkFresh(ctx: Ctx, path: string) {
  const found = await getSessionFromCtx(ctx);
  if (!found) {
    return; // The route answers 401 itself.
  }
  const session = found.session as typeof found.session & {
    method?: string | null;
  };
  if (Date.now() - new Date(session.createdAt).getTime() >= FRESH_AGE) {
    throw refuse("Sign in again to do this.", "SESSION_NOT_FRESH");
  }
  const strong = STRONG_METHODS.has(session.method ?? "");
  if (
    ALWAYS_STRONG.has(path) ||
    (STRONG.has(path) && (await passkeys(ctx, found.user.id)) > 0)
  ) {
    if (!strong) {
      throw refuse(
        "Sign in with your passkey or backup code to do this.",
        "PASSKEY_NEEDED"
      );
    }
  }
}

/** A sign-up's confirm link verifies only with the password it was made with (the X-Zero-Password header): an owner
 *  who opens a link for a sign-up someone else made can't give it, so a squatted account is never verified. A link
 *  for an e-mail change (it has `updateTo`) needs none: it was asked for from a strong sign-in. better-auth then checks
 *  the token's signature itself, so a payload read here unchecked can't verify anything. */
async function checkSignUpPassword(ctx: Ctx) {
  let payload: { email?: string; updateTo?: string } = {};
  try {
    const part =
      text((ctx.query as Body | undefined)?.token).split(".")[1] ?? "";
    payload = JSON.parse(atob(part.replace(/-/gu, "+").replace(/_/gu, "/")));
  } catch {
    // Not a token: better-auth refuses it.
  }
  if (payload.updateTo) {
    return;
  }
  const no = () =>
    refuse("Type the password you signed up with.", "PASSWORD_NEEDED");
  const password = ctx.headers?.get("x-zero-password") ?? "";
  const found =
    password &&
    (await ctx.context.internalAdapter.findUserByEmail(
      normalEmail(text(payload.email))
    ));
  if (!found) {
    throw no();
  }
  const hash = (
    await ctx.context.internalAdapter.findAccounts(found.user.id)
  ).find((a) => a.providerId === "credential")?.password;
  if (!(hash && (await ctx.context.password.verify({ hash, password })))) {
    throw no();
  }
}

async function listed(ctx: Ctx, userId: string): Promise<string[]> {
  const rows = await ctx.context.adapter.findMany<{ signing: string }>({
    model: "device",
    where: [{ field: "userId", value: userId }],
  });
  return rows.map((row) => row.signing);
}

/** Whether `signing` is this account's machine already; another account's is refused (one account per machine). */
async function ownListed(ctx: Ctx, userId: string, signing: string) {
  const taken = await ctx.context.adapter.findOne<{ userId: string }>({
    model: "device",
    where: [{ field: "signing", value: signing }],
  });
  if (taken && taken.userId !== userId) {
    throw refuse("that machine is on an account already");
  }
  return !!taken;
}

export function gate() {
  return createAuthMiddleware(async (ctx) => {
    const path = ctx.path as string;
    if (!ALLOWED.has(path)) {
      throw new APIError("NOT_FOUND");
    }
    const body = (ctx.body ?? {}) as Body;
    if (path === SIGN_UP) {
      const extra = Object.keys(body).filter(
        (key) =>
          !["email", "password", "name", "rememberMe", "callbackURL"].includes(
            key
          )
      );
      if (extra.length || body.name !== "") {
        throw refuse(
          "sign-up takes an e-mail and a password, with an empty name"
        );
      }
    }
    if (path === "/passkey/generate-register-options") {
      const query = (ctx.query ?? {}) as Body;
      if (
        "authenticatorAttachment" in query ||
        "name" in query ||
        "context" in query
      ) {
        throw refuse("a passkey takes no attachment, name or context here");
      }
    }
    if (
      path === "/passkey/verify-registration" &&
      ("name" in body || body.createSession)
    ) {
      throw refuse("a passkey takes no name here");
    }
    // A PRF output in the body would hand the server the passkey's wrap key: the page posts none, and a page that
    // does is refused, so the bug shows. Only credProps passes (simplewebauthn asks for it at registration; it holds
    // one boolean); simplewebauthn reads none of these results.
    if (
      (path === PASSKEY_IN || path === "/passkey/verify-registration") &&
      Object.keys(
        ((body.response as Body | undefined)?.clientExtensionResults ??
          {}) as Body
      ).some((name) => name !== "credProps")
    ) {
      throw refuse("a passkey's answer goes with no extension results here");
    }
    if (path === "/verify-email") {
      await checkSignUpPassword(ctx);
    }
    if (path === "/reset-password") {
      // A passkey added after the mail turns its link off too.
      const row = await ctx.context.internalAdapter.findVerificationValue(
        `reset-password:${text(body.token)}`
      );
      if (row && (await passkeys(ctx, row.value)) > 0) {
        throw refuse("reset by e-mail is off for an account with a passkey");
      }
    }
    if (FRESH.has(path)) {
      await checkFresh(ctx, path);
    }
    if (path === "/change-password") {
      // A changed password signs out every other session, whatever the page asked.
      return { context: { body: { ...body, revokeOtherSessions: true } } };
    }
  });
}

export function after(env: MailEnv) {
  return createAuthMiddleware(async (ctx) => {
    const path = ctx.path as string;
    const returned = ctx.context.returned as Body | undefined;
    if (!returned || returned instanceof Error || "statusCode" in returned) {
      return;
    }
    const session = ctx.context.session ?? (await getSessionFromCtx(ctx));
    const to = session?.user.email ?? "";
    const mail = (m: { subject: string; text: string }) =>
      ctx.context.runInBackgroundOrAwait(send(env, { to, ...m }));
    if (
      path === "/passkey/verify-registration" &&
      typeof returned.id === "string"
    ) {
      // The plugin writes its row with the raw adapter, past database hooks: its authenticator model goes here.
      await ctx.context.adapter.update({
        model: "passkey",
        update: { aaguid: null, name: null },
        where: [{ field: "id", value: returned.id }],
      });
      await mail(words.passkeyAdded());
      const userId = text(returned.userId);
      const user = await ctx.context.adapter.findOne<{ backup: string | null }>(
        {
          model: "user",
          where: [{ field: "id", value: userId }],
        }
      );
      if (!user?.backup) {
        // The first passkey turns reset by e-mail off: the backup code is the way back from then on.
        const code = newCode();
        await ctx.context.adapter.update({
          model: "user",
          update: { backup: await hashCode(code) },
          where: [{ field: "id", value: userId }],
        });
        return ctx.json({ ...returned, backupCode: code });
      }
    }
    if (path === PASSKEY_IN) {
      // This passkey's wrapped keys, for the page to open with its PRF output: in this answer only.
      const user = returned.user as { id?: string } | undefined;
      const passkey = await ctx.context.adapter.findOne<{ id: string }>({
        model: "passkey",
        where: [
          { field: "userId", value: text(user?.id) },
          { field: "credentialID", value: passkeyOf(ctx) },
        ],
      });
      const rows = passkey
        ? await ctx.context.adapter.findMany<Wrap>({
            model: "wrap",
            where: [{ field: "passkeyId", value: passkey.id }],
          })
        : [];
      return ctx.json({
        ...returned,
        wraps: Object.fromEntries(rows.map((w) => [w.signing, w.blob])),
      });
    }
    if (path === "/passkey/delete-passkey") {
      // Its blobs go; the keys it opened before stay opened, so the page names the machines to give a new Secret Key.
      const where = [
        { field: "userId", value: text(session?.user.id) },
        { field: "passkeyId", value: text((ctx.body as Body | undefined)?.id) },
      ];
      const rows = await ctx.context.adapter.findMany<Wrap>({
        model: "wrap",
        where,
      });
      await ctx.context.adapter.deleteMany({ model: "wrap", where });
      await mail(words.passkeyRemoved());
      return ctx.json({
        ...returned,
        hadKeysFor: rows.map((w) => w.signing),
      });
    }
    if (path === "/change-password") {
      await mail(words.passwordChanged());
    }
  });
}

async function addDevice(
  ctx: Ctx,
  userId: string,
  machine: Machine & { name?: string }
) {
  await ctx.context.adapter.create({
    data: { userId, ...machine, createdAt: new Date() },
    model: "device",
  });
}

/** zero(): the device and wrap tables, the backup code's column, and the account's own endpoints. */
export function zero(env: MailEnv & { DB: D1Database; LIMIT?: RateLimit }) {
  const mailTo = (ctx: Ctx, to: string, m: { subject: string; text: string }) =>
    ctx.context.runInBackgroundOrAwait(send(env, { to, ...m }));
  return {
    endpoints: {
      zeroAttach: createAuthEndpoint(
        ATTACH,
        { body: statementSchema, method: "POST", use: [sessionMiddleware] },
        async (ctx) => {
          const c = ctx as unknown as Ctx;
          const { user } = ctx.context.session;
          const { challenge, signature, ...machine } = ctx.body;
          const row =
            await ctx.context.internalAdapter.consumeVerificationValue(
              challengeId(challenge)
            );
          if (!row || new Date(row.expiresAt) < new Date()) {
            throw refuse("that challenge was used or has expired");
          }
          if (row.value !== user.id) {
            throw refuse("that challenge is for another account");
          }
          const signed = message(
            DEVICE,
            await scope(env.ORIGIN),
            fields([
              normalEmail(user.email),
              challenge,
              machine.signing,
              machine.noise,
              machine.relay,
              machine.mac,
            ])
          );
          if (!(await verify(machine.signing, signed, signature))) {
            throw refuse("the machine's signature doesn't check");
          }
          // This account's machine already: its row takes what the Mac says now (its name, its relay), no mail.
          if (await ownListed(c, user.id, machine.signing)) {
            const { signing, ...now } = machine;
            await ctx.context.adapter.update({
              model: "device",
              update: { ...now, name: machine.name ?? null },
              where: [{ field: "signing", value: signing }],
            });
            return ctx.json({ first: false });
          }
          const first = (await listed(c, user.id)).length === 0;
          await addDevice(c, user.id, machine);
          await mailTo(c, user.email, words.machine());
          return ctx.json({ first });
        }
      ),
      zeroBackupNew: createAuthEndpoint(
        "/zero/backup/new",
        { method: "POST", use: [sessionMiddleware] },
        async (ctx) => {
          const { user } = ctx.context.session;
          const code = newCode();
          await ctx.context.adapter.update({
            model: "user",
            update: { backup: await hashCode(code) },
            where: [{ field: "id", value: user.id }],
          });
          await mailTo(ctx as unknown as Ctx, user.email, words.backupNew());
          return ctx.json({ code });
        }
      ),
      zeroBackupSignIn: createAuthEndpoint(
        BACKUP_SIGN_IN,
        {
          body: z.object({
            code: z.string().max(64),
            email: z.string().max(254),
          }),
          method: "POST",
        },
        async (ctx) => {
          const next = newCode();
          const [hash, nextHash] = await Promise.all([
            hashCode(ctx.body.code),
            hashCode(next),
          ]);
          // One statement, so two tries can't both use the code: D1 has no transactions.
          const user = await ctx.context.adapter.update<{
            id: string;
            email: string;
          }>({
            model: "user",
            update: { backup: nextHash },
            where: [
              { field: "email", value: normalEmail(ctx.body.email) },
              { field: "backup", value: hash },
            ],
          });
          if (!user) {
            throw refuse("That e-mail and backup code don't match an account.");
          }
          const session = await ctx.context.internalAdapter.createSession(
            user.id
          );
          const found = await ctx.context.internalAdapter.findUserById(user.id);
          if (!(session && found)) {
            throw new APIError("INTERNAL_SERVER_ERROR");
          }
          await setSessionCookie(ctx, { session, user: found });
          await mailTo(ctx as unknown as Ctx, found.email, words.backupUsed());
          return ctx.json({ code: next });
        }
      ),
      zeroChallenge: createAuthEndpoint(
        "/zero/challenge",
        {
          method: "GET",
          query: z.object({ path: z.literal(ATTACH) }),
          use: [sessionMiddleware],
        },
        async (ctx) => {
          const challenge = toHex(crypto.getRandomValues(new Uint8Array(32)));
          await ctx.context.internalAdapter.createVerificationValue({
            expiresAt: new Date(Date.now() + CHALLENGE_LIFE),
            identifier: challengeId(challenge),
            value: ctx.context.session.user.id,
          });
          return ctx.json({ challenge });
        }
      ),
      zeroDevices: createAuthEndpoint(
        "/zero/devices",
        { method: "GET", use: [sessionMiddleware] },
        async (ctx) => {
          const rows = await ctx.context.adapter.findMany<
            Machine & { name?: string | null }
          >({
            model: "device",
            where: [{ field: "userId", value: ctx.context.session.user.id }],
          });
          return ctx.json(
            rows.map(({ signing, noise, relay: at, mac, name }) => ({
              mac,
              noise,
              relay: at,
              signing,
              ...(name ? { name } : {}),
            }))
          );
        }
      ),
      zeroLease: createAuthEndpoint(
        LEASE_PATH,
        { body: leaseSchema, method: "POST" },
        async (ctx) => {
          const { signature, ...ask } = ctx.body;
          const now = Date.now();
          if (Math.abs(now - ask.at) > LEASE_SKEW) {
            throw new APIError("BAD_REQUEST", {
              message: "that machine's clock is over 5 minutes off",
            });
          }
          const signed = message(
            LEASE,
            await scope(env.ORIGIN),
            fields([
              ask.signing,
              ask.login,
              ask.want,
              String(ask.epoch),
              String(ask.generation),
              String(ask.at),
            ])
          );
          if (!(await verify(ask.signing, signed, signature))) {
            throw new APIError("BAD_REQUEST", {
              message: "the machine's signature doesn't check",
            });
          }
          const device = await env.DB.prepare(
            `select "userId" from "device" where "signing" = ?`
          )
            .bind(ask.signing)
            .first<{ userId: string }>();
          if (!device) {
            throw refuse("that machine is on no account");
          }
          const change = { renew: RENEW, take: TAKE }[
            ask.want as "renew" | "take"
          ];
          const changed = change
            ? await env.DB.prepare(change)
                .bind(
                  device.userId,
                  ask.login,
                  ask.signing,
                  ask.generation,
                  now + LEASE_LIFE,
                  now,
                  ...(ask.want === "renew" ? [ask.epoch] : [])
                )
                .first<Lease>()
            : null;
          const row =
            changed ??
            (await env.DB.prepare(
              `select ${LEASE_COLUMNS} from "lease" where "userId" = ? and "login" = ?`
            )
              .bind(device.userId, ask.login)
              .first<Lease>());
          return ctx.json({ held: Boolean(changed), ...(row ?? NO_LEASE) });
        }
      ),
      zeroLinkRegister: createAuthEndpoint(
        LINK_REGISTER,
        { body: linkSchema, method: "POST" },
        async (ctx) => {
          const { signature, ...ask } = ctx.body;
          const now = Date.now();
          if (Math.abs(now - ask.at) > LEASE_SKEW) {
            throw new APIError("BAD_REQUEST", {
              message: "that machine's clock is over 5 minutes off",
            });
          }
          const signed = message(
            LINK,
            await scope(env.ORIGIN),
            fields([
              ask.code,
              ask.relay,
              ask.mac,
              ask.noise,
              ask.signing,
              ask.name,
              ask.kind,
              String(ask.at),
            ])
          );
          if (!(await verify(ask.signing, signed, signature))) {
            throw new APIError("BAD_REQUEST", {
              message: "the machine's signature doesn't check",
            });
          }
          // Per machine key, counted once its key signed: a stranger with the public key can't spend its tries.
          const counted = await env.LIMIT?.limit({
            key: `${ask.signing} ${LINK_REGISTER}`,
          });
          if (counted && !counted.success) {
            throw new APIError("TOO_MANY_REQUESTS", {
              message: "Too many tries. Wait a minute.",
            });
          }
          const identifier = linkId(ask.code);
          const live =
            await ctx.context.internalAdapter.findVerificationValue(identifier);
          if (live && new Date(live.expiresAt).getTime() > now) {
            // The same machine again (a retry) keeps its row; another machine never takes a live code.
            if ((JSON.parse(live.value) as Link).signing !== ask.signing) {
              throw refuse("that code is taken");
            }
            return ctx.json({ status: true });
          }
          const link: Link = {
            from: networkOf(ctx.request),
            kind: ask.kind,
            mac: ask.mac,
            madeAt: now,
            name: ask.name,
            noise: ask.noise,
            relay: ask.relay,
            session: null,
            signing: ask.signing,
          };
          await ctx.context.internalAdapter.createVerificationValue({
            expiresAt: new Date(now + LINK_LIFE),
            identifier,
            value: JSON.stringify(link),
          });
          return ctx.json({ status: true });
        }
      ),
      zeroLinkRedeem: createAuthEndpoint(
        LINK_REDEEM,
        {
          body: z.object({ code: z.string().max(64) }),
          method: "POST",
          use: [sessionMiddleware],
        },
        async (ctx) => {
          const unknown = () =>
            refuse(
              "No machine has that code. Run zero login again.",
              "LINK_UNKNOWN"
            );
          const code = ctx.body.code.toUpperCase().replace(/[\s-]+/gu, "");
          if (!LINK_CODE.test(code)) {
            throw unknown();
          }
          const hash = toHex(
            new Uint8Array(
              await crypto.subtle.digest(
                "SHA-256",
                new TextEncoder().encode(code)
              )
            )
          );
          const row = await ctx.context.internalAdapter.findVerificationValue(
            linkId(hash)
          );
          if (!row || new Date(row.expiresAt).getTime() <= Date.now()) {
            throw unknown();
          }
          const link = JSON.parse(row.value) as Link;
          const session = ctx.context.session.session.id;
          if (!link.session) {
            // Taken by one statement on the value read: of two sessions at once, the second finds it changed.
            const taken = JSON.stringify({ ...link, session });
            const changed = await env.DB.prepare(
              `update "verification" set "value" = ? where "id" = ? and "value" = ?`
            )
              .bind(taken, row.id, row.value)
              .run();
            if (!changed.meta.changes) {
              throw refuse(
                "That code was used. Run zero login again.",
                "LINK_USED"
              );
            }
          } else if (link.session !== session) {
            throw refuse(
              "That code was used. Run zero login again.",
              "LINK_USED"
            );
          }
          const { session: _taken, ...machine } = link;
          return ctx.json({ ...machine, here: networkOf(ctx.request) });
        }
      ),
      zeroPassword: createAuthEndpoint(
        "/zero/password",
        {
          body: z.object({ newPassword: z.string() }),
          method: "POST",
          use: [sessionMiddleware],
        },
        async (ctx) => {
          const { user, session } = ctx.context.session;
          const { minPasswordLength, maxPasswordLength } =
            ctx.context.password.config;
          const length = ctx.body.newPassword.length;
          if (length < minPasswordLength || length > maxPasswordLength) {
            throw new APIError("BAD_REQUEST", {
              message: "that password's length isn't allowed",
            });
          }
          const hash = await ctx.context.password.hash(ctx.body.newPassword);
          const accounts = await ctx.context.internalAdapter.findAccounts(
            user.id
          );
          if (accounts.some((a) => a.providerId === "credential")) {
            await ctx.context.internalAdapter.updatePassword(user.id, hash);
          } else {
            await ctx.context.internalAdapter.linkAccount({
              accountId: user.id,
              password: hash,
              providerId: "credential",
              userId: user.id,
            });
          }
          // A way back after a lost or stolen password: every other session goes.
          for (const other of await ctx.context.internalAdapter.listSessions(
            user.id
          )) {
            if (other.token !== session.token) {
              await ctx.context.internalAdapter.deleteSession(other.token);
            }
          }
          await mailTo(
            ctx as unknown as Ctx,
            user.email,
            words.passwordChanged()
          );
          return ctx.json({ status: true });
        }
      ),
      zeroRemoveDevice: createAuthEndpoint(
        "/zero/devices/remove",
        {
          body: z.object({ signing: key32 }),
          method: "POST",
          use: [sessionMiddleware],
        },
        async (ctx) => {
          const userId = ctx.context.session.user.id;
          if (
            !(await listed(ctx as unknown as Ctx, userId)).includes(
              ctx.body.signing
            )
          ) {
            throw new APIError("NOT_FOUND");
          }
          const where = [
            { field: "userId", value: userId },
            { field: "signing", value: ctx.body.signing },
          ];
          await ctx.context.adapter.delete({ model: "device", where });
          await ctx.context.adapter.deleteMany({ model: "wrap", where });
          return ctx.json({ removed: true });
        }
      ),
      zeroResetRequest: createAuthEndpoint(
        "/zero/reset/request",
        { body: z.object({ email: z.string().max(254) }), method: "POST" },
        async (ctx) => {
          // The same work, words and status for no account, a password account and a passkey account: one lookup,
          // one row, and the mail (if any) after the answer.
          const email = normalEmail(ctx.body.email);
          const found =
            await ctx.context.internalAdapter.findUserByEmail(email);
          const keys = found
            ? await passkeys(ctx as unknown as Ctx, found.user.id)
            : 0;
          const token = toHex(crypto.getRandomValues(new Uint8Array(32)));
          const usable = Boolean(found) && keys === 0;
          await ctx.context.internalAdapter.createVerificationValue({
            expiresAt: new Date(Date.now() + RESET_LIFE),
            identifier: usable
              ? `reset-password:${token}`
              : `reset-decoy:${token}`,
            value: usable ? (found?.user.id ?? "") : "",
          });
          if (found) {
            const m = usable
              ? words.reset(`${env.ORIGIN}/account#reset=${token}`)
              : words.resetOff(env.ORIGIN);
            await mailTo(ctx as unknown as Ctx, email, m);
          }
          return ctx.json({
            message: "If this e-mail has an account, we've sent a link to it.",
            status: true,
          });
        }
      ),
      zeroWrap: createAuthEndpoint(
        WRAP,
        {
          body: z.object({
            blob,
            credentialID: z.string().min(1).max(1024),
            signing: key32,
          }),
          method: "POST",
          use: [sessionMiddleware],
        },
        async (ctx) => {
          const c = ctx as unknown as Ctx;
          const { user, session } = ctx.context.session;
          const { credentialID, signing, blob: wrapped } = ctx.body;
          // Only the passkey this session was signed in with: a cookie from another passkey's session can't
          // overwrite this one's blobs.
          if (
            (session as { passkey?: string | null }).passkey !== credentialID
          ) {
            throw refuse(
              "Sign in with that passkey to keep your Secret Key with it.",
              "PASSKEY_NEEDED"
            );
          }
          const passkey = await ctx.context.adapter.findOne<{ id: string }>({
            model: "passkey",
            where: [
              { field: "userId", value: user.id },
              { field: "credentialID", value: credentialID },
            ],
          });
          if (!(passkey && (await listed(c, user.id)).includes(signing))) {
            throw new APIError("NOT_FOUND");
          }
          const where = [
            { field: "passkeyId", value: passkey.id },
            { field: "signing", value: signing },
          ];
          // Delete, then write: D1 has no transactions; the unique index refuses a second row from a race.
          await ctx.context.adapter.deleteMany({ model: "wrap", where });
          await ctx.context.adapter.create({
            data: {
              blob: wrapped,
              createdAt: new Date(),
              passkeyId: passkey.id,
              signing,
              userId: user.id,
            },
            model: "wrap",
          });
          return ctx.json({ kept: true });
        }
      ),
      zeroWrapDrop: createAuthEndpoint(
        "/zero/wrap/drop",
        {
          body: z.object({
            credentialID: z.string().min(1).max(1024).optional(),
            signing: key32,
          }),
          method: "POST",
          use: [sessionMiddleware],
        },
        async (ctx) => {
          // Any session: dropping only ever costs a typed key once more. One passkey's blob, or every passkey's (a
          // new Secret Key on that machine).
          const userId = ctx.context.session.user.id;
          const where = [
            { field: "userId", value: userId },
            { field: "signing", value: ctx.body.signing },
          ];
          if (ctx.body.credentialID) {
            const passkey = await ctx.context.adapter.findOne<{ id: string }>({
              model: "passkey",
              where: [
                { field: "userId", value: userId },
                { field: "credentialID", value: ctx.body.credentialID },
              ],
            });
            if (!passkey) {
              return ctx.json({ dropped: true });
            }
            where.push({ field: "passkeyId", value: passkey.id });
          }
          await ctx.context.adapter.deleteMany({ model: "wrap", where });
          return ctx.json({ dropped: true });
        }
      ),
    },
    id: "zero",
    schema: {
      device: {
        fields: {
          createdAt: { required: true, type: "date" },
          mac: { required: true, type: "string" },
          name: { required: false, type: "string" },
          noise: { required: true, type: "string" },
          relay: { required: true, type: "string" },
          signing: { required: true, type: "string", unique: true },
          userId: {
            index: true,
            references: { field: "id", model: "user", onDelete: "cascade" },
            required: true,
            type: "string",
          },
        },
      },
      wrap: {
        fields: {
          blob: { required: true, type: "string" },
          createdAt: { required: true, type: "date" },
          passkeyId: { required: true, type: "string" },
          signing: { required: true, type: "string" },
          userId: {
            index: true,
            references: { field: "id", model: "user", onDelete: "cascade" },
            required: true,
            type: "string",
          },
        },
      },
    },
  } satisfies BetterAuthPlugin;
}
