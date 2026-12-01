// The vector zerod's side checks too (build-dev/web/accounts-1b.md): the Ed25519 key from seed 01..20, signing a
// machine statement and a change for https://local.console.withzero.dev. Either side changing its bytes fails here.

import { expect, test } from "vitest";
import { CHALLENGE_LIFE } from "../src/zero";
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
} from "../src/sig";

const signing = "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=";
const origin = "https://local.console.withzero.dev";
const challenge = `${"00".repeat(31)}2a`;
const noise = "//79/Pv6+fj39vX08/Lx8O/u7ezr6uno5+bl5OPi4eA=";

test("the machine statement's bytes and signature", async () => {
  const signed = message(
    DEVICE,
    await scope(origin),
    fields([
      "user@example.com",
      challenge,
      signing,
      noise,
      "wss://beta-relay.withzero.dev",
      "0123456789abcdef0123456789abcdef",
    ])
  );
  expect(toHex(signed).slice(0, 104)).toBe(
    "137a65726f206163636f756e7420646576696365a61ec84b88eeb4e50329829e3156a415cdc43fe4e9b4b5c5a103d349f75e3353"
  );
  const signature =
    "35eH5qS8dJXZgP9nzdy1unC8knB/lVykvtxmQ+w0uU8TfBfDHxAAuyQ8erKXP4LLHHMfx5I7K57zAwQQhQvHDQ==";
  expect(await verify(signing, signed, signature)).toBe(true);
});

test("the change's digest and signature", async () => {
  const sum = await digest(challenge, ["a brand new password here"]);
  expect(sum).toBe(
    "2a8dbbeddc03b2394ddc2b97601952e89248bdc0fd10a088dd0e1f2c8c780ca3"
  );
  const signed = message(
    CHANGE,
    await scope(origin),
    fields(["/change-password", challenge, sum])
  );
  const signature =
    "tiCz/KyZXUnSJpXy9Hse2ZZVr722ELpZMtttwhAPN1y7yWIUevQkh5YJwmX0C1opBFCMLqKQicEM3wDA8s3SBQ==";
  expect(await verify(signing, signed, signature)).toBe(true);
  expect(await verify(signing, signed, signature.replace("tiCz", "tiCy"))).toBe(
    false
  );
});

// One e-mail form on both sides (zero-beta's account.rs pins the same): Unicode's default lowercase, final sigma
// included, and nothing more.
test("the e-mail's one form, and a statement for it", async () => {
  const email = normalEmail("Ünïcödé.ΟΔΥΣΣΕΑΣ@Example.COM");
  expect(toHex(new TextEncoder().encode(email))).toBe(
    "c3bc6ec3af63c3b664c3a92ecebfceb4cf85cf83cf83ceb5ceb1cf82406578616d706c652e636f6d"
  );
  const signed = message(
    DEVICE,
    await scope(origin),
    fields([email, challenge, signing, noise, "wss://beta-relay.withzero.dev", "0123456789abcdef0123456789abcdef"])
  );
  const signature =
    "WBvHNmXglmHv8lcbbB09qYJDuX3wZQfdV4LHfnXxg/pnCGcqyDzc0n4IzAQDJyWxwDGPj/o7cKAATcuFSHXfDA==";
  expect(await verify(signing, signed, signature)).toBe(true);
});

test("a challenge outlives the Mac's 5 minutes for an Allow, with time to send", () => {
  expect(CHALLENGE_LIFE).toBeGreaterThanOrEqual(5 * 60 * 1000 + 2 * 60 * 1000);
});
