import { expect, test } from "bun:test";
import { type Machine, pairScreen, thisMachine } from "./account";

const machine = (mac: string): Machine => ({ signing: `s-${mac}`, noise: "n", relay: "wss://relay.example", mac });

test("this Mac's row: by its id, else the account's only machine", () => {
  const two = [machine("a1"), machine("b2")];
  expect(thisMachine(two, "b2")?.mac).toBe("b2");
  // A code-paired page on a later Mac: no relay id, so only its own accountKept finds it among several.
  expect(thisMachine(two, null)).toBeUndefined();
  expect(thisMachine([machine("a1")], null)?.mac).toBe("a1");
  expect(thisMachine(two, "c3")).toBeUndefined();
  expect(thisMachine(undefined, "a1")).toBeUndefined();
});

test("on a console the Pair screen is never zero-beta's code: signed in it is Join, signed out Sign in", () => {
  const host = "console.withzero.dev";
  expect(pairScreen(host, { served: true, email: "a@b.c" })).toBe("join");
  expect(pairScreen(host, { served: true })).toBe("signIn");
  // An account server that didn't answer (a weak connection): still Sign in, never the command first.
  expect(pairScreen(host, { served: false })).toBe("signIn");
  // The one console: no other name under it is taken for it.
  expect(pairScreen("local.console.withzero.dev", { served: false })).toBe("link");
  expect(pairScreen("zero.localhost", { served: false })).toBe("code");
  expect(pairScreen("zero.example.com", { served: false })).toBe("link");
});
