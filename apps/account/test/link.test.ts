// `zero login` as a device flow (add-machine PLAN.md 7, one code as gh): the machine registers its code's hash with
// where it is reached, signed by its key, with no session; a signed-in page redeems the code for that row, one session
// only. The code itself is the machine's pair code, so the row is what a racer needs besides it.

import { env, SELF } from "cloudflare:test";
import { describe, expect, test } from "vitest";
import { fields, LINK, message, scope, toBase64, toHex } from "../src/sig";
import { Browser, inOneWindow, Mac, ORIGIN, signedUp } from "./helpers";

const SYMBOLS = "23456789ABCDEFGHJKLMNPQRSTVWXYZ";

/** A code as zerod makes one: 8 symbols of the Secret Key's alphabet. */
function newCode(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(8));
  return [...bytes].map((b) => SYMBOLS[b % 31]).join("");
}

async function hashOf(code: string): Promise<string> {
  return toHex(
    new Uint8Array(
      await crypto.subtle.digest("SHA-256", new TextEncoder().encode(code))
    )
  );
}

type Register = { name?: string; kind?: string; at?: number };

/** The register's body, signed as zerod signs it; `tamper` changes it after signing. */
async function signedRegister(
  mac: Mac,
  code: string,
  extra: Register = {},
  tamper: Record<string, unknown> = {}
) {
  const body = {
    at: extra.at ?? Date.now(),
    code: await hashOf(code),
    kind: extra.kind ?? "linux",
    mac: mac.mac,
    name: extra.name ?? "compute",
    noise: mac.noise,
    relay: mac.relay,
    signing: mac.signing,
  };
  const signed = message(
    LINK,
    await scope(ORIGIN),
    fields([
      body.code,
      body.relay,
      body.mac,
      body.noise,
      body.signing,
      body.name,
      body.kind,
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

/** As zerod sends it: no cookie, no Origin, from `from` (a fresh address unless given), in London. */
async function register(
  mac: Mac,
  code: string,
  extra: Register = {},
  tamper = {},
  from = new Browser().address
) {
  const response = await SELF.fetch(`${ORIGIN}/api/auth/zero/link/register`, {
    body: JSON.stringify(await signedRegister(mac, code, extra, tamper)),
    cf: { city: "London", country: "GB" },
    headers: { "cf-connecting-ip": from, "content-type": "application/json" },
    method: "POST",
  } as RequestInit);
  return {
    body: (await response.json().catch(() => null)) as any,
    status: response.status,
  };
}

async function redeem(browser: Browser, code: string) {
  return browser.json("/zero/link/redeem", { body: { code } });
}

describe("zero login's code", () => {
  test("registered by the machine, redeemed by one session for the machine's row", async () => {
    const mac = await Mac.make();
    const code = newCode();
    const made = await register(mac, code, { kind: "linux", name: "compute" });
    expect(made.status, JSON.stringify(made.body)).toBe(200);
    expect(made.body).toEqual({ status: true });

    const { browser } = await signedUp();
    // Any case, with a dash and spaces, as a person types it.
    const typed = `${code.slice(0, 4).toLowerCase()}- ${code.slice(4)}`;
    const got = await redeem(browser, typed);
    expect(got.status, JSON.stringify(got.body)).toBe(200);
    expect(got.body).toMatchObject({
      kind: "linux",
      mac: mac.mac,
      name: "compute",
      noise: mac.noise,
      relay: mac.relay,
      signing: mac.signing,
    });
    expect(Math.abs(got.body.madeAt - Date.now())).toBeLessThan(60_000);
    expect(got.body.from).toEqual({ city: "London", country: "GB" });
    expect(Object.keys(got.body).sort()).toEqual(
      [
        "from",
        "here",
        "kind",
        "mac",
        "madeAt",
        "name",
        "noise",
        "relay",
        "signing",
      ].sort()
    );
    // A reload: the same session gets it again.
    expect((await redeem(browser, code)).status).toBe(200);
    // Another session: used.
    const other = await signedUp();
    const taken = await redeem(other.browser, code);
    expect(taken.status).toBe(403);
    expect(taken.body).toMatchObject({
      code: "LINK_USED",
      message: "That code was used. Run zero login again.",
    });
  });

  test("an unknown code, an expired one, and no session", async () => {
    const { browser } = await signedUp();
    const unknown = await redeem(browser, newCode());
    expect(unknown.status).toBe(403);
    expect(unknown.body).toMatchObject({
      code: "LINK_UNKNOWN",
      message: "No machine has that code. Run zero login again.",
    });

    const mac = await Mac.make();
    const code = newCode();
    expect((await register(mac, code)).status).toBe(200);
    expect(
      (await new Browser().json("/zero/link/redeem", { body: { code } })).status
    ).toBe(401);
    // Five minutes on: gone.
    await env.DB.prepare(
      `update "verification" set "expiresAt" = ? where "value" like ?`
    )
      .bind(new Date(Date.now() - 1000).toISOString(), `%${mac.mac}%`)
      .run();
    expect((await redeem(browser, code)).body).toMatchObject({
      code: "LINK_UNKNOWN",
    });
  });

  test("a register that isn't the machine's own is refused", async () => {
    const mac = await Mac.make();
    const other = await Mac.make();
    const code = newCode();
    // Signed by one key, naming another.
    expect(
      (await register(mac, code, {}, { signing: other.signing })).status
    ).toBe(400);
    // Changed after signing: another relay.
    expect(
      (await register(mac, code, {}, { relay: "wss://elsewhere.example" }))
        .status
    ).toBe(400);
    // A clock over 5 minutes off.
    expect(
      (await register(mac, code, { at: Date.now() - 6 * 60_000 })).status
    ).toBe(400);
    // Not a code's hash, and a name with control characters.
    expect((await register(mac, code, {}, { code: "x" })).status).toBe(400);
    expect((await register(mac, code, { name: "a\nb" })).status).toBe(400);
    // One code is one machine's: a second register of the same hash by another machine is refused.
    expect((await register(mac, code)).status).toBe(200);
    expect((await register(other, code)).status).toBe(403);
    const { browser } = await signedUp();
    expect((await redeem(browser, code)).body.signing).toBe(mac.signing);
  });

  test("the 11th register a minute from one address, or by one key, is 429", async () => {
    const statuses = await inOneWindow(async () => {
      const address = new Browser().address;
      const tries: number[] = [];
      for (let i = 0; i < 11; i++) {
        tries.push(
          (await register(await Mac.make(), newCode(), {}, {}, address)).status
        );
      }
      return tries;
    });
    expect(statuses.slice(0, 10)).not.toContain(429);
    expect(statuses[10]).toBe(429);
    const byKey = await inOneWindow(async () => {
      const one = await Mac.make();
      const tries: number[] = [];
      for (let i = 0; i < 11; i++) {
        tries.push((await register(one, newCode())).status);
      }
      return tries;
    });
    expect(byKey.slice(0, 10)).not.toContain(429);
    expect(byKey[10]).toBe(429);
  });

  test("registers the machine didn't sign don't spend its key's limit", async () => {
    const [mac, other] = [await Mac.make(), await Mac.make()];
    const [forged, own] = await inOneWindow(async () => {
      const tries: number[] = [];
      // Eleven from as many addresses, each in the machine's key but signed by another: refused, never counted.
      for (let i = 0; i < 11; i++) {
        tries.push(
          (await register(other, newCode(), {}, { signing: mac.signing }))
            .status
        );
      }
      return [tries, (await register(mac, newCode())).status] as const;
    });
    expect(forged).toEqual(Array(11).fill(400));
    expect(own).toBe(200);
  });

  test("the 6th redeem a minute by one session, or from one address, is 429", async () => {
    const statuses = await inOneWindow(async () => {
      const { browser } = await signedUp();
      const tries: number[] = [];
      for (let i = 0; i < 6; i++) {
        tries.push((await redeem(browser, newCode())).status);
      }
      return tries;
    });
    expect(statuses.slice(0, 5)).not.toContain(429);
    expect(statuses[5]).toBe(429);
    // Six sessions from one address: the address counts too. Each session redeems once a run, under its own limit.
    const sessions: Browser[] = [];
    for (let i = 0; i < 6; i++) {
      sessions.push((await signedUp()).browser);
    }
    const byAddress = await inOneWindow(async () => {
      const address = new Browser().address;
      const tries: number[] = [];
      for (const browser of sessions) {
        browser.address = address;
        tries.push((await redeem(browser, newCode())).status);
      }
      return tries;
    });
    expect(byAddress.slice(0, 5)).not.toContain(429);
    expect(byAddress[5]).toBe(429);
  });

  test("what the server keeps of a code: neither the code nor its bare hash", async () => {
    const mac = await Mac.make();
    const code = newCode();
    expect((await register(mac, code)).status).toBe(200);
    const { browser } = await signedUp();
    expect((await redeem(browser, code)).status).toBe(200);
    const dump = JSON.stringify(
      (await env.DB.prepare(`select * from "verification"`).all()).results
    );
    expect(dump).toContain(mac.mac);
    expect(dump).not.toContain(code);
    expect(dump).not.toContain(await hashOf(code));
  });
});
