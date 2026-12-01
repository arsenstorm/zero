import { expect, test } from "bun:test";
import { ALPHABET, admitKey, endorsement, lastGroup, makeSecretKey, symbolsOf } from "./secret-key";
import { digest } from "./signing";

test("a key is Z1 and 26 symbols of the alphabet, in groups of 6 and 5", () => {
  const key = makeSecretKey();
  expect(key).toMatch(/^Z1-[2-9A-HJ-NP-TV-Z]{6}(-[2-9A-HJ-NP-TV-Z]{5}){4}$/);
  expect(ALPHABET).toHaveLength(31);
  expect(lastGroup(key)).toHaveLength(5);
});

test("bytes of 248 and over are drawn again, so every symbol is as likely", () => {
  let call = 0;
  // First draw: all 255 (thrown away), then all 247 (247 % 31 = 30, the last symbol).
  const key = makeSecretKey((bytes) => bytes.fill(call++ === 0 ? 255 : 247));
  expect(symbolsOf(key)).toBe("Z".repeat(26));
  const counts = new Map<string, number>();
  for (let i = 0; i < 400; i++) for (const s of symbolsOf(makeSecretKey()) ?? "") counts.set(s, (counts.get(s) ?? 0) + 1);
  expect(counts.size).toBe(31);
});

test("a key typed back is read in any case, with or without dashes, and nothing else is", () => {
  expect(symbolsOf("z1-23456a-bcdef-ghjkl-mnpqr-stvwx")).toBe("23456ABCDEFGHJKLMNPQRSTVWX");
  expect(symbolsOf("Z1 23456A BCDEF GHJKL MNPQR STVWX")).toBe("23456ABCDEFGHJKLMNPQRSTVWX");
  expect(symbolsOf("Z1-23456A-BCDEF-GHJKL-MNPQR-STVW")).toBeNull();
  expect(symbolsOf("Z1-03456A-BCDEF-GHJKL-MNPQR-STVWX")).toBeNull();
  expect(symbolsOf("A3-23456A-BCDEF-GHJKL-MNPQR-STVWX")).toBeNull();
});

// accounts-1b.md's vector, which Node's crypto and zerod's tests check too.
test("the admit key and its endorsement match the vector", async () => {
  const symbols = symbolsOf("Z1-23456A-BCDEF-GHJKL-MNPQR-STVWX") as string;
  expect((await admitKey(symbols)).publicKey).toBe("otlCGjU9TFhrZbmLBFBnysTLQeK1Vnhw2eorBtSQrcg=");
  expect(await endorsement(symbols, "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=")).toEqual({
    admit: "otlCGjU9TFhrZbmLBFBnysTLQeK1Vnhw2eorBtSQrcg=",
    endorsement: "STqvBGZCwz2E+Nhdvp+u0eidD5CTGLtOle1G5SafMAsd8MIl52c7lvkN+2YFagQPtcsmkFNseBTslN3SG6MeAw==",
  });
});

test("a change's digest matches the Worker's vector", async () => {
  expect(await digest(`${"00".repeat(31)}2a`, ["a brand new password here"])).toBe("2a8dbbeddc03b2394ddc2b97601952e89248bdc0fd10a088dd0e1f2c8c780ca3");
});
