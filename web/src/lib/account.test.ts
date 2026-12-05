import { expect, test } from "bun:test";
import { type Machine, pairScreen, thisMachine } from "./account";

const machine = (mac: string): Machine => ({
  signing: `s-${mac}`,
  noise: "n",
  relay: "wss://relay.example",
  mac,
});

test("this Mac's row: by its id, else the account's only machine", () => {
  const two = [machine("a1"), machine("b2")];
  expect(thisMachine(two, "b2")?.mac).toBe("b2");
  // A code-paired page on a later Mac: no relay id, so only its own accountKept finds it among several.
  expect(thisMachine(two, null)).toBeUndefined();
  expect(thisMachine([machine("a1")], null)?.mac).toBe("a1");
  expect(thisMachine(two, "c3")).toBeUndefined();
  expect(thisMachine(undefined, "a1")).toBeUndefined();
});

test("on a console the Pair screen is never zerod's code: signed in it is Join, signed out Sign in", () => {
  const host = "console.withzero.dev";
  expect(pairScreen(host, { served: true, email: "a@b.c" })).toBe("join");
  expect(pairScreen(host, { served: true })).toBe("signIn");
  // An account server that didn't answer (a weak connection): still Sign in, never the command first.
  expect(pairScreen(host, { served: false })).toBe("signIn");
  // The one console: no other name under it is taken for it.
  expect(pairScreen("local.console.withzero.dev", { served: false })).toBe(
    "link"
  );
  expect(pairScreen("zero.localhost", { served: false })).toBe("code");
  expect(pairScreen("zero.example.com", { served: false })).toBe("link");
});

test("the account page says what this browser has and lacks, from sign-up to joined", async () => {
  const { standing } = await import("./account");
  const at = {
    email: "a@b.c",
    machines: 0,
    paired: false as boolean | null,
    mine: false,
    keeps: null as boolean | null,
  };
  const oks = (x: typeof at) => standing(x).map((r) => r.ok);
  // Just signed up, in a browser paired with nothing: only signed in; no Secret Key exists, and it says when one is made.
  expect(oks(at)).toEqual([true, false, false, false]);
  expect(standing(at)[2].detail).toStartWith("Not made yet");
  expect(standing(at)[1].detail).toContain("Pair this browser");
  // Paired with a machine not added yet: the next step is to add it.
  expect(standing({ ...at, paired: true })[1].detail).toContain(
    "add it under Machines"
  );
  expect(oks({ ...at, paired: true })).toEqual([true, false, false, false]);
  // The first machine added: everything.
  expect(
    oks({ ...at, machines: 1, paired: true, mine: true, keeps: true })
  ).toEqual([true, true, true, true]);
  // A second machine added, keeping no Secret Key yet.
  expect(
    oks({ ...at, machines: 2, paired: true, mine: true, keeps: false })
  ).toEqual([true, true, false, true]);
  // Signed in elsewhere, in a browser not joined: Join is the step.
  expect(oks({ ...at, machines: 1 })).toEqual([true, true, true, false]);
  expect(standing({ ...at, machines: 1 })[3].detail).toContain("Join");
});

test("an account server out of reach is said in the page's words, never the browser's", async () => {
  const { signIn } = await import("./account");
  const real = globalThis.fetch;
  globalThis.fetch = (async () =>
    Promise.reject(
      new TypeError("Failed to fetch")
    )) as unknown as typeof fetch;
  try {
    await expect(signIn("a@b.c", "x")).rejects.toThrow(
      "Zero couldn't reach the account server"
    );
  } finally {
    globalThis.fetch = real;
  }
});

// B-46: an Allow given here that zerod refuses comes back with its words, for the held line; one it takes, null.
test("the Allow from this browser says zerod's refusal, or null once taken", async () => {
  const { allowFrom } = await import("./account");
  const { zero } = await import("./zero");
  const z = zero as unknown as { call?: unknown };
  z.call = (_op: string, fields: Record<string, unknown>) => {
    if (fields.ask === "no") {
      return Promise.reject(
        new Error("Answer it in Zero's page on its own machine")
      );
    }
    return Promise.resolve(null);
  };
  expect(await allowFrom("no")()).toBe(
    "Answer it in Zero's page on its own machine"
  );
  expect(await allowFrom("yes")()).toBeNull();
  z.call = Object.getPrototypeOf(z).call;
});

test("a link dropped while a step waited says nothing changed; any other error is said as it is", async () => {
  const { linkWords } = await import("./account");
  expect(linkWords("Zero closed the connection")).toBe(
    "The link to your machine dropped while it waited. Nothing changed: try again."
  );
  expect(linkWords("Not connected to Zero")).toContain("Nothing changed");
  expect(linkWords("This machine is in another Zero account")).toBe(
    "This machine is in another Zero account"
  );
});
