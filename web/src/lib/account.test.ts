import { expect, test } from "bun:test";
import {
  type Machine,
  meshAccount,
  pairScreen,
  stale,
  thisMachine,
  unattached,
  unsealed,
} from "./account";

const machine = (mac: string, noise = "n"): Machine => ({
  signing: `s-${mac}`,
  noise,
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

test("zerod's page served on the tailnet pairs by a code", () => {
  expect(pairScreen("studio.tail1234.ts.net", { served: false })).toBe("code");
  expect(pairScreen("ts.net.example.com", { served: false })).toBe("link");
});

test("the one Secret Key is sealed for every machine of the account the passkey keeps none for", () => {
  const all = [machine("a1"), machine("b2"), machine("c3")];
  expect(unsealed(all, { "s-b2": "blob" }).map((m) => m.mac)).toEqual([
    "a1",
    "c3",
  ]);
  expect(unsealed(all, { "s-a1": "", "s-b2": "x", "s-c3": "y" })).toEqual([
    all[0],
  ]);
});

test("every linked Mac zerod lists and the account hasn't got is attached, by its devices-row key", () => {
  const row = (kind: "mac" | "browser", mac: string | null, key: string) => ({
    addedAt: 0,
    key,
    kind,
    level: "",
    mac,
    name: key,
    state: "online" as const,
    you: false,
  });
  const rows = [
    row("mac", "a1", "ka"),
    row("mac", "b2", "kb"),
    row("browser", "c3", "kc"),
    row("mac", null, "kd"),
  ];
  expect(unattached(rows, [machine("a1", "ka")])).toEqual(["kb"]);
  expect(unattached(rows, [machine("a1", "ka"), machine("b2", "kb")])).toEqual(
    []
  );
  // Listed by its Mac id under a key it no longer has (its zerod made again): attached again, as it is now.
  expect(unattached(rows, [machine("a1", "ka"), machine("b2", "old")])).toEqual(
    ["kb"]
  );
});

test("a page load attaches the linked Macs only to the account this Mac is in, signed in", () => {
  expect(meshAccount("A@b.c", "a@b.c")).toBe("a@b.c");
  expect(meshAccount("a@b.c", "x@y.z")).toBeNull();
  expect(meshAccount("a@b.c", null)).toBeNull();
  expect(meshAccount(undefined, "a@b.c")).toBeNull();
});

test("a sign-in over 10 minutes old asks Confirm it's you first; one with no time said doesn't", () => {
  const at = (createdAt?: string) => ({
    user: { id: "u", email: "a@b.c" },
    session: { createdAt, expiresAt: "" },
  });
  const now = Date.parse("2026-12-23T12:00:00Z");
  expect(stale(at("2026-12-23T11:49:00Z"), now)).toBe(true);
  expect(stale(at("2026-12-23T11:51:00Z"), now)).toBe(false);
  // The server's own refusal (SESSION_NOT_FRESH) still asks then.
  expect(stale(at(), now)).toBe(false);
});
