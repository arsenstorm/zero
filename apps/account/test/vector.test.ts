// The vector zerod's side checks too (build-dev/web/accounts-1b.md): the Ed25519 key from seed 01..20, signing a
// machine statement for https://console.withzero.dev. Either side changing its bytes fails here.

import { expect, test } from "vitest";
import { CHALLENGE_LIFE } from "../src/zero";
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
} from "../src/sig";

const signing = "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=";
const origin = "https://console.withzero.dev";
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
      "wss://relay.withzero.dev",
      "0123456789abcdef0123456789abcdef",
    ])
  );
  expect(toHex(signed).slice(0, 104)).toBe(
    "137a65726f206163636f756e74206465766963652622cd9495cf0161841955c4d8f04f5ab11351196c27dab0c0869a51804f8a58"
  );
  const signature =
    "g6xEku3gohI1ZnsPLcEUXFGxB+o9wzEvCl6hnH/BxZR4DuCjYYzsH4JaVCiA1QcKqqX9119R8kWPyHGpiDdlBg==";
  expect(await verify(signing, signed, signature)).toBe(true);
});

// One e-mail form on both sides (zerod's account.rs pins the same): Unicode's default lowercase, final sigma
// included, and nothing more.
test("the e-mail's one form, and a statement for it", async () => {
  const email = normalEmail("Ünïcödé.ΟΔΥΣΣΕΑΣ@Example.COM");
  expect(toHex(new TextEncoder().encode(email))).toBe(
    "c3bc6ec3af63c3b664c3a92ecebfceb4cf85cf83cf83ceb5ceb1cf82406578616d706c652e636f6d"
  );
  const signed = message(
    DEVICE,
    await scope(origin),
    fields([
      email,
      challenge,
      signing,
      noise,
      "wss://relay.withzero.dev",
      "0123456789abcdef0123456789abcdef",
    ])
  );
  const signature =
    "DQsgH2gOVzNo0Np6Q8o8cRo+fjLSBAFBOdAKkU/S0zXG1cg/7L7klLlHagA7y2yrTOQ1mG0GKiN7K+z7LY0ADQ==";
  expect(await verify(signing, signed, signature)).toBe(true);
});

// G5's lease ask: the same key, a take for login ab..ab at epoch 3, generation 7. zerod pins the
// same message bytes and signature.
test("the lease ask's bytes and signature", async () => {
  const signed = message(
    LEASE,
    await scope(origin),
    fields([signing, "ab".repeat(32), "take", "3", "7", "1765900000000"])
  );
  expect(toHex(signed)).toBe(
    "0d7a65726f206c656173652076312622cd9495cf0161841955c4d8f04f5ab11351196c27dab0c0869a51804f8a580000002c656256574c6f2f6d56506c41654c4553364b6d4c703541666854726d6c623758344f4f52433630456c6d513d00000040616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261620000000474616b65000000013300000001370000000d31373635393030303030303030"
  );
  const signature =
    "/9kX9x69NeUc8HsoTtj03LtPbBjSU2ITGW6mbhP7yY1ldiZ+/w+eqQd/xcMtSofiIeQw2Vs7LQt/P9QJaetpBw==";
  expect(await verify(signing, signed, signature)).toBe(true);
});

test("a challenge outlives the Mac's 5 minutes for an Allow, with time to send", () => {
  expect(CHALLENGE_LIFE).toBeGreaterThanOrEqual(5 * 60 * 1000 + 2 * 60 * 1000);
});

// zero login's register (zerod's tunnel.rs pins the same): SHA-256 of the code "ABCD2345", then the machine's row.
test("the link register's signature", async () => {
  const signed = message(
    LINK,
    await scope(origin),
    fields([
      "a00d76646eba91b057841554d5c8334f498dc592ed744bce404f21fe271cd36e",
      "wss://relay.withzero.dev",
      "0123456789abcdef0123456789abcdef",
      noise,
      signing,
      "Studio",
      "mac",
      "1765900000000",
    ])
  );
  const signature =
    "0wRTIX3wCvx4XRAfOdwCr8cfHQGYjjS5Q/waJXMGUjnzY7mzsTRtvGUn9Z2nTw0ZfhG81xV7ZB+vG/S5yW2uDw==";
  expect(await verify(signing, signed, signature)).toBe(true);
});
