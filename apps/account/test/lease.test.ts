// G5's witness: which of an account's machines may refresh a rotating login.
// No session: a machine signs each request with its device key.

import { env, SELF } from "cloudflare:test";
import { describe, expect, test } from "vitest";
import { fields, LEASE, message, scope, toBase64 } from "../src/sig";
import { Browser, ORIGIN, Mac, signedUp } from "./helpers";

type Want = "read" | "take" | "renew";
type Ask = { want: Want; epoch?: number; generation?: number; at?: number };

/** Signed as zerod signs it; `tamper` changes the body after signing. */
async function signedLease(
  mac: Mac,
  login: string,
  ask: Ask,
  tamper: Record<string, unknown> = {}
) {
  const body = {
    at: ask.at ?? Date.now(),
    epoch: ask.epoch ?? 0,
    generation: ask.generation ?? 0,
    login,
    signing: mac.signing,
    want: ask.want,
  };
  const signed = message(
    LEASE,
    await scope(ORIGIN),
    fields([
      body.signing,
      body.login,
      body.want,
      String(body.epoch),
      String(body.generation),
      String(body.at),
    ])
  );
  const signature = toBase64(
    new Uint8Array(
      await crypto.subtle.sign({ name: "Ed25519" }, mac.keys.privateKey, signed)
    )
  );
  return { ...body, signature, ...tamper };
}

/** As zerod sends it: no cookie, no Origin, from a fresh address each time unless `from` (the limiter's test). */
async function lease(
  mac: Mac,
  login: string,
  ask: Ask,
  tamper: Record<string, unknown> = {},
  from = new Browser().address
) {
  const response = await SELF.fetch(`${ORIGIN}/api/auth/zero/lease`, {
    body: JSON.stringify(await signedLease(mac, login, ask, tamper)),
    headers: { "cf-connecting-ip": from, "content-type": "application/json" },
    method: "POST",
  });
  return {
    body: (await response.json().catch(() => null)) as any,
    status: response.status,
  };
}

/** `count` machines attached to one new account. */
async function machines(count: number) {
  const up = await signedUp();
  const macs: Mac[] = [];
  for (let i = 0; i < count; i++) {
    const mac = await Mac.make();
    const challenge = await up.browser.challenge();
    const added = await up.browser.json("/zero/devices/attach", {
      body: await mac.statement(up.email, challenge),
    });
    expect(added.status, JSON.stringify(added.body)).toBe(200);
    macs.push(mac);
  }
  return { ...up, macs };
}

const login = () => crypto.randomUUID().replaceAll("-", "");

/** Makes the lease look lapsed: its `until` a second in the past. */
async function lapse(name: string) {
  await env.DB.prepare(`update "lease" set "until" = ? where "login" = ?`)
    .bind(Date.now() - 1000, name)
    .run();
}

const FIVE_MINUTES = 5 * 60 * 1000;

describe("the lease", () => {
  test("a read with no row: none held, epoch 0", async () => {
    const { macs } = await machines(1);
    const { status, body } = await lease(macs[0], login(), { want: "read" });
    expect(status).toBe(200);
    expect(body).toEqual({
      epoch: 0,
      generation: 0,
      held: false,
      holder: null,
      until: 0,
    });
  });

  test("a take with no row holds epoch 1 for 5 minutes", async () => {
    const { macs } = await machines(1);
    const name = login();
    const before = Date.now();
    const { status, body } = await lease(macs[0], name, {
      generation: 4,
      want: "take",
    });
    expect(status).toBe(200);
    expect(body).toMatchObject({
      epoch: 1,
      generation: 4,
      held: true,
      holder: macs[0].signing,
    });
    expect(body.until).toBeGreaterThanOrEqual(before + FIVE_MINUTES);
    expect(body.until).toBeLessThanOrEqual(Date.now() + FIVE_MINUTES);
    const read = await lease(macs[0], name, { want: "read" });
    expect(read.body).toEqual({ ...body, held: false });
  });

  test("another machine's take is refused while held, and holds once lapsed", async () => {
    const { macs } = await machines(2);
    const [a, b] = macs;
    const name = login();
    expect((await lease(a, name, { want: "take" })).body.held).toBe(true);
    const refused = await lease(b, name, { want: "take" });
    expect(refused.status).toBe(200);
    expect(refused.body).toMatchObject({
      epoch: 1,
      held: false,
      holder: a.signing,
    });
    await lapse(name);
    const taken = await lease(b, name, { want: "take" });
    expect(taken.body).toMatchObject({
      epoch: 2,
      held: true,
      holder: b.signing,
    });
  });

  test("the holder's own take keeps its epoch, held or lapsed, and its renew still holds", async () => {
    const { macs } = await machines(2);
    const [a, b] = macs;
    const name = login();
    await lease(a, name, { want: "take" });
    // A repeated (or replayed) take while held.
    expect((await lease(a, name, { want: "take" })).body).toMatchObject({
      epoch: 1,
      held: true,
      holder: a.signing,
    });
    expect(
      (await lease(a, name, { epoch: 1, want: "renew" })).body
    ).toMatchObject({ epoch: 1, held: true });
    // Its take once lapsed.
    await lapse(name);
    expect((await lease(a, name, { want: "take" })).body).toMatchObject({
      epoch: 1,
      held: true,
    });
    expect(
      (await lease(a, name, { epoch: 1, want: "renew" })).body
    ).toMatchObject({ epoch: 1, held: true });
    // Another machine's take after the lapse raises it.
    await lapse(name);
    expect((await lease(b, name, { want: "take" })).body).toMatchObject({
      epoch: 2,
      held: true,
      holder: b.signing,
    });
  });

  test("a renew holds for the holder with its epoch only, and keeps the higher generation", async () => {
    const { macs } = await machines(2);
    const [a, b] = macs;
    const name = login();
    await lease(a, name, { generation: 3, want: "take" });
    await env.DB.prepare(`update "lease" set "until" = ? where "login" = ?`)
      .bind(Date.now() + 1000, name)
      .run();
    const renewed = await lease(a, name, {
      epoch: 1,
      generation: 5,
      want: "renew",
    });
    expect(renewed.body).toMatchObject({
      epoch: 1,
      generation: 5,
      held: true,
      holder: a.signing,
    });
    expect(renewed.body.until).toBeGreaterThan(
      Date.now() + FIVE_MINUTES - 5000
    );
    // An older generation never lowers it.
    const older = await lease(a, name, {
      epoch: 1,
      generation: 2,
      want: "renew",
    });
    expect(older.body).toMatchObject({ generation: 5, held: true });
    // Another machine, even with the right epoch.
    expect(
      (await lease(b, name, { epoch: 1, generation: 5, want: "renew" })).body
    ).toMatchObject({ held: false, holder: a.signing });
    // The holder with a stale epoch.
    expect(
      (await lease(a, name, { epoch: 0, generation: 5, want: "renew" })).body
    ).toMatchObject({ epoch: 1, held: false });
    // A lapsed lease isn't renewed: it is taken.
    await lapse(name);
    expect(
      (await lease(a, name, { epoch: 1, generation: 5, want: "renew" })).body
    ).toMatchObject({ held: false });
  });

  test("a renew with no row holds nothing and makes none", async () => {
    const { macs } = await machines(1);
    const name = login();
    const { body } = await lease(macs[0], name, { epoch: 1, want: "renew" });
    expect(body).toEqual({
      epoch: 0,
      generation: 0,
      held: false,
      holder: null,
      until: 0,
    });
    const row = await env.DB.prepare(`select * from "lease" where "login" = ?`)
      .bind(name)
      .first();
    expect(row).toBeNull();
  });

  test("a take with an older generation is refused, even lapsed", async () => {
    const { macs } = await machines(2);
    const [a, b] = macs;
    const name = login();
    await lease(a, name, { generation: 7, want: "take" });
    await lapse(name);
    const refused = await lease(b, name, { generation: 6, want: "take" });
    expect(refused.body).toMatchObject({
      generation: 7,
      held: false,
      holder: a.signing,
    });
    const taken = await lease(b, name, { generation: 7, want: "take" });
    expect(taken.body).toMatchObject({ epoch: 2, held: true });
  });

  test("two takes at once leave exactly one holder", async () => {
    const { macs } = await machines(4);
    const name = login();
    const answers = await Promise.all(
      macs.map((mac) => lease(mac, name, { want: "take" }))
    );
    const held = answers.filter((a) => a.body.held);
    expect(held).toHaveLength(1);
    const row = await env.DB.prepare(`select * from "lease" where "login" = ?`)
      .bind(name)
      .first<{ holder: string; epoch: number }>();
    expect(row).toMatchObject({ epoch: 1, holder: held[0].body.holder });
  });

  test("one account's lease is apart from another's with the same login id", async () => {
    const one = await machines(1);
    const two = await machines(1);
    const name = login();
    expect((await lease(one.macs[0], name, { want: "take" })).body.held).toBe(
      true
    );
    expect(
      (await lease(two.macs[0], name, { want: "take" })).body
    ).toMatchObject({ epoch: 1, held: true, holder: two.macs[0].signing });
  });

  test("a signing key in no account is 403", async () => {
    const stranger = await Mac.make();
    const { status } = await lease(stranger, login(), { want: "take" });
    expect(status).toBe(403);
  });

  test("a removed machine is 403", async () => {
    const { browser, macs } = await machines(1);
    const removed = await browser.json("/zero/devices/remove", {
      body: { signing: macs[0].signing },
    });
    expect(removed.status).toBe(200);
    expect((await lease(macs[0], login(), { want: "read" })).status).toBe(403);
  });

  test("a bad signature is 400", async () => {
    const { macs } = await machines(2);
    const name = login();
    // Signed for take, sent as renew.
    expect(
      (await lease(macs[0], name, { want: "take" }, { want: "renew" })).status
    ).toBe(400);
    // Signed by one machine, sent as the other.
    expect(
      (
        await lease(
          macs[0],
          name,
          { want: "take" },
          { signing: macs[1].signing }
        )
      ).status
    ).toBe(400);
    // Not a signature at all.
    expect(
      (await lease(macs[0], name, { want: "take" }, { signature: "AAAA" }))
        .status
    ).toBe(400);
    const row = await env.DB.prepare(`select * from "lease" where "login" = ?`)
      .bind(name)
      .first();
    expect(row).toBeNull();
  });

  test("an `at` over 5 minutes from the Worker's clock is 400", async () => {
    const { macs } = await machines(1);
    for (const off of [FIVE_MINUTES + 10_000, -(FIVE_MINUTES + 10_000)]) {
      const { status } = await lease(macs[0], login(), {
        at: Date.now() + off,
        want: "take",
      });
      expect(status, `off by ${off}`).toBe(400);
    }
    const near = await lease(macs[0], login(), {
      at: Date.now() - FIVE_MINUTES + 10_000,
      want: "take",
    });
    expect(near.status).toBe(200);
  });

  test("a bad body is 400", async () => {
    const { macs } = await machines(1);
    for (const tamper of [
      { want: "steal" },
      { login: "has a space" },
      { login: "x".repeat(129) },
      { login: "" },
      { epoch: -1 },
      { epoch: 1.5 },
      { generation: "3" },
      { at: undefined },
    ]) {
      const { status } = await lease(
        macs[0],
        login(),
        { want: "read" },
        tamper
      );
      expect(status, JSON.stringify(tamper)).toBe(400);
    }
  });

  test("the 11th request a minute from one address is 429", async () => {
    const { macs } = await machines(1);
    for (;;) {
      const minute = Math.floor(Date.now() / 60_000);
      const from = new Browser().address;
      const statuses: number[] = [];
      for (let i = 0; i < 11; i++) {
        statuses.push(
          (await lease(macs[0], login(), { want: "read" }, {}, from)).status
        );
      }
      if (Math.floor(Date.now() / 60_000) !== minute) {
        continue;
      }
      expect(statuses.slice(0, 10)).not.toContain(429);
      expect(statuses[10]).toBe(429);
      return;
    }
  });
});
