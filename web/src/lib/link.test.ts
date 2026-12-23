import { expect, test } from "bun:test";
import {
  canonical,
  codeProblem,
  forgetHere,
  LIMITED,
  madeWords,
  next,
  once,
  otherNetwork,
  type Redeemed,
  redeem,
  type Step,
  UNKNOWN,
  USED,
  untilPaired,
} from "./link";

test("the code: any case, dashes and spaces dropped, 8 symbols of the alphabet", () => {
  expect(canonical("WDJB-MJHT")).toBe("WDJBMJHT");
  expect(canonical(" wdjb mjht ")).toBe("WDJBMJHT");
  expect(canonical("wd-jb-mj-ht")).toBe("WDJBMJHT");
  // 0, 1, I, O and U aren't in it; nor a code too short or too long.
  expect(canonical("WDJB-MJH0")).toBeNull();
  expect(canonical("WDJB-MJHO")).toBeNull();
  expect(canonical("WDJB-MJH")).toBeNull();
  expect(canonical("WDJB-MJHTX")).toBeNull();
  expect(codeProblem("WDJB-MJHT")).toBeNull();
  expect(codeProblem("WDJB")).toContain("8 letters and digits");
});

const machine: Redeemed = {
  relay: "wss://relay.withzero.dev",
  mac: "a".repeat(32),
  noise: "AAAA",
  signing: "BBBB",
  name: "M1",
  kind: "linux",
  madeAt: 0,
  from: { country: "GB", city: "London" },
  here: { country: "GB", city: "London" },
};

// The account server as the page meets it: one answer, and what it was asked.
const server = (status: number, body: unknown) => {
  const asked: { url: string; body: string }[] = [];
  const post = ((url: string, init: RequestInit) => {
    asked.push({ url, body: String(init.body) });
    return Promise.resolve(Response.json(body, { status }));
  }) as unknown as typeof fetch;
  return { asked, post };
};

test("redeem: the code in the body only, the machine back", async () => {
  const { asked, post } = server(200, machine);
  expect(await redeem("WDJBMJHT", post)).toEqual({ ok: true, machine });
  expect(asked).toEqual([
    {
      url: "/api/auth/zero/link/redeem",
      body: JSON.stringify({ code: "WDJBMJHT" }),
    },
  ]);
});

test("redeem: used, unknown, limited and signed out in the page's words", async () => {
  const said = async (status: number, body: unknown) =>
    await redeem("WDJBMJHT", server(status, body).post);
  expect(await said(403, { code: "LINK_USED", message: "x" })).toMatchObject({
    ok: false,
    signIn: false,
    said: USED,
  });
  expect(await said(403, { code: "LINK_UNKNOWN", message: "x" })).toMatchObject(
    { ok: false, signIn: false, said: UNKNOWN }
  );
  expect(await said(429, { message: "x" })).toMatchObject({
    ok: false,
    said: LIMITED,
  });
  expect(await said(401, null)).toMatchObject({ ok: false, signIn: true });
  const down = (() =>
    Promise.reject(
      new TypeError("Failed to fetch")
    )) as unknown as typeof fetch;
  expect(await redeem("WDJBMJHT", down)).toMatchObject({
    ok: false,
    said: expect.stringContaining("couldn't reach"),
  });
});

test("when and where the code was made", () => {
  const now = 100_000;
  expect(madeWords(now - 40_000, { country: "GB", city: "London" }, now)).toBe(
    "Code made 40 seconds ago from London"
  );
  expect(madeWords(now - 2000, { country: "DE" }, now)).toBe(
    "Code made just now from Germany"
  );
  expect(madeWords(now - 61_000, null, now)).toBe("Code made a minute ago");
  expect(madeWords(now - 180_000, null, now)).toBe("Code made 3 minutes ago");
  // Another clock than this one's (the account server's): still words, never thousands of minutes.
  expect(madeWords(now - 3 * 3_600_000, null, now)).toBe(
    "Code made 3 hours ago"
  );
  expect(madeWords(now - 23 * 86_400_000, null, now)).toBe(
    "Code made 23 days ago"
  );
});

test("another network: a country or a city that differ; unknown isn't", () => {
  const london = { country: "GB", city: "London" };
  expect(otherNetwork(london, london)).toBe(false);
  expect(otherNetwork(london, { country: "GB", city: "Leeds" })).toBe(true);
  expect(otherNetwork(london, { country: "DE", city: "Frankfurt" })).toBe(true);
  expect(otherNetwork({ country: "GB" }, london)).toBe(false);
  expect(otherNetwork(null, london)).toBe(false);
  expect(otherNetwork(london, null)).toBe(false);
});

// The page's steps run through, and where each reload goes.
const run = (events: Parameters<typeof next>[1][], from: Step) => {
  const reloads: string[] = [];
  const go = once((to) => reloads.push(to));
  let step = from;
  for (const e of events) {
    const moved = next(step, e);
    ({ step } = moved);
    if (moved.reload) {
      go(moved.reload);
    }
  }
  return { step, reloads };
};

test("the reload: once, after Add is done, into the app", () => {
  const ok = { type: "redeemed", answer: { ok: true, machine } } as const;
  expect(
    run([ok, { type: "paired" }, { type: "done" }, { type: "done" }], {
      kind: "code",
    }).reloads
  ).toEqual(["/"]);
});

test("the reload after a sign-in here: back to the code step", () => {
  expect(run([{ type: "signedIn" }], { kind: "signIn" })).toEqual({
    step: { kind: "code" },
    reloads: ["/link"],
  });
});

test("no reload on a refused code, a refused pairing, a Cancel or a done before Add", () => {
  const ok = { type: "redeemed", answer: { ok: true, machine } } as const;
  const refused = {
    type: "redeemed",
    answer: { ok: false, signIn: false, said: USED },
  } as const;
  expect(run([refused], { kind: "code" })).toEqual({
    step: { kind: "code", said: USED },
    reloads: [],
  });
  expect(
    run([ok, { type: "pairRefused", said: "No" }], { kind: "code" }).reloads
  ).toEqual([]);
  expect(
    run([ok, { type: "paired" }, { type: "cancel" }, { type: "done" }], {
      kind: "code",
    }).reloads
  ).toEqual([]);
  // A session gone at redeem: the sign-in again, no reload yet.
  expect(
    run(
      [{ type: "redeemed", answer: { ok: false, signIn: true, said: "x" } }],
      { kind: "code" }
    )
  ).toEqual({ step: { kind: "signIn" }, reloads: [] });
});

// The page's link as untilPaired sees it: its state, changed by the test.
interface LinkState {
  on?: string;
  refused?: string;
  status: string;
}
const linkStore = () => {
  const listeners = new Set<() => void>();
  const store = {
    state: { status: "connecting" } as LinkState,
    subscribe: (l: () => void) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    set: (s: LinkState) => {
      store.state = s;
      for (const l of listeners) {
        l();
      }
    },
    listeners,
  };
  return store;
};

test("paired once the link is up on that machine, not on the one before", async () => {
  const store = linkStore();
  const paired = untilPaired(store, "abcd", 1000);
  store.set({ status: "ready", on: "ffff" });
  store.set({ status: "ready", on: "abcd" });
  await paired;
  expect(store.listeners.size).toBe(0);
});

test("refused with the link's words, or past the time", async () => {
  const store = linkStore();
  const refused = untilPaired(store, "abcd", 1000);
  store.set({ status: "pairing", refused: "Zero didn't take that pair link" });
  await expect(refused).rejects.toThrow("didn't take");
  await expect(untilPaired(linkStore(), "abcd", 5)).rejects.toThrow(
    "didn't answer"
  );
});

test("a machine not added keeps nothing of this browser: its own row removed there", async () => {
  const asked: unknown[] = [];
  const n = {
    call: (op: string, fields?: Record<string, unknown>) => {
      asked.push([op, fields]);
      return Promise.resolve(
        op === "devices"
          ? [
              { key: "other", you: false },
              { key: "mine", you: true },
            ]
          : null
      );
    },
  };
  await forgetHere(n);
  expect(asked).toEqual([
    ["devices", undefined],
    ["removeDevice", { key: "mine" }],
  ]);
  // A machine that doesn't answer: nothing thrown, the rest of the undo goes on.
  await forgetHere({ call: () => Promise.reject(new Error("gone")) });
});
