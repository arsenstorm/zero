// Zero's rules over better-auth (build-dev/web/accounts-plan.md, section 4): an allow-list of endpoints, every change
// of a sign-in method signed by a Mac the account lists, the account's machines (public keys and where each is
// reached, nothing else), and the columns better-auth fills that the server must not keep.

import type { BetterAuthPlugin } from "better-auth";
import {
  APIError,
  createAuthEndpoint,
  createAuthMiddleware,
  getSessionFromCtx,
  sessionMiddleware,
} from "better-auth/api";
import { z } from "zod";
import {
  CHANGE,
  DEVICE,
  digest,
  fields,
  message,
  normalEmail,
  scope,
  toHex,
  verify,
} from "./sig";

const SIGN_UP = "/sign-up/email";
const REPLACE = "/zero/replace-password";

/** Every endpoint the server answers. One a later better-auth adds stays closed until it is named here. */
export const ALLOWED = new Set([
  SIGN_UP,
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
  "/passkey/generate-register-options",
  "/passkey/verify-registration",
  "/passkey/delete-passkey",
  "/passkey/generate-authenticate-options",
  "/passkey/verify-authentication",
  "/passkey/list-user-passkeys",
  "/zero/challenge",
  "/zero/devices",
  "/zero/devices/add",
  "/zero/devices/remove",
  REPLACE,
  "/ok",
]);

type Body = Record<string, unknown>;
const text = (value: unknown) => (typeof value === "string" ? value : "");

/** What each signed change covers, in order: its digest is over these. */
export const SIGNED: Record<string, (body: Body) => string[]> = {
  "/change-email": (b) => [normalEmail(text(b.newEmail))],
  "/change-password": (b) => [text(b.newPassword)],
  "/delete-user": () => [],
  "/passkey/delete-passkey": (b) => [text(b.id)],
  "/passkey/verify-registration": (b) => {
    const response = (b.response ?? {}) as Body;
    return [
      text(response.id),
      text((response.response as Body | undefined)?.attestationObject),
    ];
  },
  "/zero/devices/add": (b) => [
    text(b.signing),
    text(b.noise),
    text(b.relay),
    text(b.mac),
  ],
  "/zero/devices/remove": (b) => [text(b.signing)],
  [REPLACE]: (b) => [normalEmail(text(b.email)), text(b.newPassword)],
};

// Longer than zero-beta's 5 minutes for the user's Allow on the Mac, which signs over the challenge: an Allow near the
// end still finds it alive.
export const CHALLENGE_LIFE = 10 * 60 * 1000;
const challengeId = (challenge: string) => `zero-challenge:${challenge}`;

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

const refuse = (message: string) => new APIError("FORBIDDEN", { message });

function header(ctx: { headers?: Headers }, name: string): Body {
  const value = ctx.headers?.get(name);
  if (!value) {
    throw refuse(`${name} is missing`);
  }
  try {
    return JSON.parse(value) as Body;
  } catch {
    throw refuse(`${name} isn't JSON`);
  }
}

type Ctx = Parameters<Parameters<typeof createAuthMiddleware>[0]>[0];
type Challenge = { path: string; userId: string | null; email: string | null };

async function consume(
  ctx: Ctx,
  challenge: string,
  path: string
): Promise<Challenge> {
  if (!/^[0-9a-f]{64}$/u.test(challenge)) {
    throw refuse("that challenge isn't one");
  }
  const row = await ctx.context.internalAdapter.consumeVerificationValue(
    challengeId(challenge)
  );
  if (!row || new Date(row.expiresAt) < new Date()) {
    throw refuse("that challenge was used or has expired");
  }
  const record = JSON.parse(row.value) as Challenge;
  if (record.path !== path) {
    throw refuse("that challenge is for another change");
  }
  return record;
}

async function listed(ctx: Ctx, userId: string): Promise<string[]> {
  const rows = await ctx.context.adapter.findMany<{ signing: string }>({
    model: "device",
    where: [{ field: "userId", value: userId }],
  });
  return rows.map((row) => row.signing);
}

/** A change signed by a Mac the account lists, over this path, a challenge made for it, and what it sets. */
async function checkSigned(ctx: Ctx, origin: string) {
  const path = ctx.path as string;
  const body = (ctx.body ?? {}) as Body;
  const { signer, challenge, signature } = header(ctx, "x-zero-signature");
  const record = await consume(ctx, text(challenge), path);
  const userId = record.userId;
  if (path === REPLACE) {
    if (record.email !== normalEmail(text(body.email))) {
      throw refuse("that challenge is for another e-mail");
    }
  } else {
    const session = await getSessionFromCtx(ctx);
    if (!session || session.user.id !== userId) {
      throw refuse("that challenge is for another session");
    }
  }
  if (!(userId && (await listed(ctx, userId)).includes(text(signer)))) {
    throw refuse("no machine of this account signed it");
  }
  const values = SIGNED[path]?.(body) ?? [];
  const signed = message(
    CHANGE,
    await scope(origin),
    fields([path, text(challenge), await digest(text(challenge), values)])
  );
  if (!(await verify(text(signer), signed, text(signature)))) {
    throw refuse("the signature doesn't check");
  }
}

/** The first machine, with sign-up: a Mac's statement for itself over the e-mail and a challenge made for it. */
async function checkMachine(ctx: Ctx, origin: string) {
  const body = (ctx.body ?? {}) as Body;
  const extra = Object.keys(body).filter(
    (key) => !["email", "password", "name", "rememberMe"].includes(key)
  );
  if (extra.length || body.name !== "") {
    throw refuse("sign-up takes an e-mail and a password, with an empty name");
  }
  const statement = header(ctx, "x-zero-machine");
  const machine = machineSchema.safeParse(statement);
  if (!machine.success) {
    throw refuse("that machine statement isn't one");
  }
  const email = normalEmail(text(body.email));
  const record = await consume(ctx, text(statement.challenge), SIGN_UP);
  if (record.email !== email) {
    throw refuse("that challenge is for another e-mail");
  }
  const { signing, noise, relay: at, mac } = machine.data;
  const signed = message(
    DEVICE,
    await scope(origin),
    fields([email, text(statement.challenge), signing, noise, at, mac])
  );
  if (!(await verify(signing, signed, text(statement.signature)))) {
    throw refuse("the machine's signature doesn't check");
  }
  await ensureUnlisted(ctx, signing);
}

async function ensureUnlisted(ctx: Ctx, signing: string) {
  const taken = await ctx.context.adapter.findOne({
    model: "device",
    where: [{ field: "signing", value: signing }],
  });
  if (taken) {
    throw refuse("that machine is on an account already");
  }
}

export function gate(origin: string) {
  return createAuthMiddleware(async (ctx) => {
    const path = ctx.path as string;
    if (!ALLOWED.has(path)) {
      throw new APIError("NOT_FOUND");
    }
    if (path === SIGN_UP) {
      return checkMachine(ctx, origin);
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
    if (path === "/passkey/verify-registration") {
      const body = (ctx.body ?? {}) as Body;
      if ("name" in body || body.createSession) {
        throw refuse("a passkey takes no name here");
      }
    }
    if (path in SIGNED) {
      await checkSigned(ctx, origin);
    }
  });
}

export const after = createAuthMiddleware(async (ctx) => {
  const path = ctx.path as string;
  const returned = ctx.context.returned as Body | undefined;
  if (!returned || returned instanceof Error) {
    return;
  }
  if (path === SIGN_UP) {
    const userId = ctx.context.newSession?.user.id;
    if (!userId) {
      // No session to read the new user from: it can't be given its machine, so it goes.
      const email = normalEmail(text((ctx.body as Body | undefined)?.email));
      const found = await ctx.context.internalAdapter.findUserByEmail(email);
      if (found) {
        await ctx.context.internalAdapter.deleteUser(found.user.id);
      }
      throw new APIError("INTERNAL_SERVER_ERROR", {
        message: "sign-up made no session",
      });
    }
    const machine = machineSchema.parse(header(ctx, "x-zero-machine"));
    try {
      await addDevice(ctx, userId, machine);
    } catch (error) {
      // D1 has no interactive transactions: with no row written, the user goes too, so no account has no machine.
      await ctx.context.internalAdapter.deleteUser(userId);
      throw error;
    }
  }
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
  }
});

async function addDevice(ctx: Ctx, userId: string, machine: Machine) {
  await ctx.context.adapter.create({
    data: { userId, ...machine, createdAt: new Date() },
    model: "device",
  });
}

/** zero(): the device table and the account's own endpoints. */
export function zero() {
  return {
    endpoints: {
      zeroAddDevice: createAuthEndpoint(
        "/zero/devices/add",
        { body: machineSchema, method: "POST", use: [sessionMiddleware] },
        async (ctx) => {
          await ensureUnlisted(ctx as unknown as Ctx, ctx.body.signing);
          await addDevice(
            ctx as unknown as Ctx,
            ctx.context.session.user.id,
            ctx.body
          );
          return ctx.json({ added: true });
        }
      ),
      zeroChallenge: createAuthEndpoint(
        "/zero/challenge",
        {
          method: "GET",
          query: z.object({ email: z.string().optional(), path: z.string() }),
        },
        async (ctx) => {
          const { path } = ctx.query;
          if (!(path in SIGNED) && path !== SIGN_UP) {
            throw new APIError("BAD_REQUEST", {
              message: "nothing to sign there",
            });
          }
          let userId: string | null = null;
          let email: string | null = null;
          if (path === SIGN_UP || path === REPLACE) {
            email = normalEmail(ctx.query.email ?? "");
            if (!email) {
              throw new APIError("BAD_REQUEST", {
                message: "an e-mail is needed",
              });
            }
            // The same answer for an e-mail no account has: a challenge that will never check.
            if (path === REPLACE) {
              userId =
                (await ctx.context.internalAdapter.findUserByEmail(email))?.user
                  .id ?? null;
            }
          } else {
            const session = await getSessionFromCtx(ctx);
            if (!session) {
              throw new APIError("UNAUTHORIZED");
            }
            userId = session.user.id;
          }
          const challenge = toHex(crypto.getRandomValues(new Uint8Array(32)));
          await ctx.context.internalAdapter.createVerificationValue({
            expiresAt: new Date(Date.now() + CHALLENGE_LIFE),
            identifier: challengeId(challenge),
            value: JSON.stringify({ email, path, userId } satisfies Challenge),
          });
          return ctx.json({ challenge });
        }
      ),
      zeroDevices: createAuthEndpoint(
        "/zero/devices",
        { method: "GET", use: [sessionMiddleware] },
        async (ctx) => {
          const rows = await ctx.context.adapter.findMany<Machine>({
            model: "device",
            where: [{ field: "userId", value: ctx.context.session.user.id }],
          });
          return ctx.json(
            rows.map(({ signing, noise, relay: at, mac }) => ({
              mac,
              noise,
              relay: at,
              signing,
            }))
          );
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
          const keys = await listed(ctx as unknown as Ctx, userId);
          if (!keys.includes(ctx.body.signing)) {
            throw new APIError("NOT_FOUND");
          }
          // The last one stays: with none, nothing could sign a change again.
          if (keys.length === 1) {
            throw new APIError("BAD_REQUEST", {
              message: "an account keeps one machine at least",
            });
          }
          await ctx.context.adapter.delete({
            model: "device",
            where: [
              { field: "userId", value: userId },
              { field: "signing", value: ctx.body.signing },
            ],
          });
          return ctx.json({ removed: true });
        }
      ),
      zeroReplacePassword: createAuthEndpoint(
        REPLACE,
        {
          body: z.object({ email: z.string(), newPassword: z.string() }),
          method: "POST",
        },
        async (ctx) => {
          const found = await ctx.context.internalAdapter.findUserByEmail(
            normalEmail(ctx.body.email)
          );
          if (!found) {
            throw new APIError("FORBIDDEN");
          }
          const { minPasswordLength, maxPasswordLength } =
            ctx.context.password.config;
          const length = ctx.body.newPassword.length;
          if (length < minPasswordLength || length > maxPasswordLength) {
            throw new APIError("BAD_REQUEST", {
              message: "that password's length isn't allowed",
            });
          }
          await ctx.context.internalAdapter.updatePassword(
            found.user.id,
            await ctx.context.password.hash(ctx.body.newPassword)
          );
          await ctx.context.internalAdapter.deleteUserSessions(found.user.id);
          return ctx.json({ replaced: true });
        }
      ),
    },
    id: "zero",
    schema: {
      device: {
        fields: {
          createdAt: { required: true, type: "date" },
          mac: { required: true, type: "string" },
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
    },
  } satisfies BetterAuthPlugin;
}
