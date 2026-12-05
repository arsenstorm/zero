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
    linked: true,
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

// J: on a link that dropped, Where you are and Machines say the one thing, from one source.
test("with no machine in the account, both places say the same, linked or not", async () => {
  const { noMachine, standing } = await import("./account");
  const at = {
    email: "a@b.c",
    machines: 0,
    paired: true as boolean | null,
    linked: false,
    mine: false,
    keeps: null as boolean | null,
  };
  // Paired, the link down: not "pair first", and Add to account isn't offered until it is back.
  expect(noMachine(at)).toContain("isn't connected");
  expect(noMachine(at)).not.toContain("Pair this browser");
  expect(standing(at)[1].detail).toBe(`None yet. ${noMachine(at)}`);
  expect(noMachine({ ...at, linked: true })).toContain("add it under Machines");
  expect(noMachine({ ...at, paired: false })).toContain("Pair this browser");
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

// C: a step zerod holds for the Allow says so as it is sent, not only once the Allow's ask reaches this page.
test("a step zerod holds says the machine waits as it is sent; one it doesn't hold says nothing", async () => {
  const { keepSecretKey } = await import("./account");
  const { makeSecretKey, symbolsOf } = await import("./secret-key");
  const { zero } = await import("./zero");
  const network = "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=";
  const symbols = symbolsOf(makeSecretKey()) ?? "";
  let answer: () => void = () => undefined;
  zero.call = () =>
    new Promise((done) => {
      answer = () => done(null);
    });
  const said: (boolean | undefined)[] = [];
  const hold = {
    answered: () => said.push(undefined),
    signal: new AbortController().signal,
    waiting: (_c: boolean, allow?: unknown) => said.push(!!allow),
  };
  Object.assign(zero.state, { relayed: true, asks: [], pairedAt: null });
  // A replacing key through the relay: held, said before any ask.
  const kept = keepSecretKey(symbols, network, "a@b.c", hold, true);
  await new Promise((r) => setTimeout(r, 10));
  expect(said).toEqual([false]);
  answer();
  await kept;
  expect(said).toEqual([false, undefined]);
  // A first key, or one on the machine's own page: kept at once, nothing said.
  said.length = 0;
  const first = keepSecretKey(symbols, network, "a@b.c", hold, false);
  await new Promise((r) => setTimeout(r, 10));
  expect(said).toEqual([]);
  answer();
  await first;
  expect(said).toEqual([undefined]);
  said.length = 0;
  Object.assign(zero.state, { relayed: false });
  const here = keepSecretKey(symbols, network, "a@b.c", hold, true);
  await new Promise((r) => setTimeout(r, 10));
  expect(said).toEqual([]);
  answer();
  await here;
});

// 7: an error the link's drop made is told apart from others, so it can go once the link is back.
test("an error from a dropped link is known as one, in zerod's words or the page's", async () => {
  const { droppedLink, linkWords } = await import("./account");
  expect(droppedLink("Zero closed the connection")).toBe(true);
  expect(droppedLink("Not connected to Zero")).toBe(true);
  expect(droppedLink(linkWords("Zero closed the connection"))).toBe(true);
  expect(droppedLink("That Secret Key isn't endorsed for this Mac")).toBe(
    false
  );
});

// one-step 2: the Mac is handed the key itself with its pair, so a passkey signed in later can seal it (accountKey).
test("keeping a Secret Key hands the Mac its 26 symbols beside the pair they open", async () => {
  const { keepSecretKey, secretKeyLine } = await import("./account");
  const { admitKey, makeSecretKey, symbolsOf } = await import("./secret-key");
  const { zero } = await import("./zero");
  const network = "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=";
  const symbols = symbolsOf(makeSecretKey()) ?? "";
  const sent: [string, Record<string, unknown>][] = [];
  zero.call = (op, fields = {}) => {
    sent.push([op, fields]);
    return Promise.resolve(null);
  };
  Object.assign(zero.state, { relayed: false, asks: [] });
  await keepSecretKey(symbols, network, "A@B.c");
  const { publicKey } = await admitKey(symbols);
  expect(sent).toHaveLength(1);
  expect(sent[0][0]).toBe("accountSecretKey");
  expect(sent[0][1]).toMatchObject({
    admit: publicKey,
    email: "A@B.c",
    secretKey: symbols,
  });
  // After a join by the key, the same line on the joined session: the same pair, so zerod keeps it with no Allow.
  expect(await secretKeyLine(symbols, network, "A@B.c")).toEqual({
    ...(sent[0][1] as {
      admit: string;
      endorsement: string;
      email: string;
      secretKey: string;
    }),
    op: "accountSecretKey",
  });
});

test("a Mac listed with no name is named once its Mac has one; a named row or no name is left", async () => {
  const { needsName } = await import("./account");
  expect(needsName({}, "Studio")).toBe(true);
  expect(needsName({ name: "Studio" }, "Studio")).toBe(false);
  expect(needsName({}, null)).toBe(false);
  expect(needsName(undefined, "Studio")).toBe(false);
});
