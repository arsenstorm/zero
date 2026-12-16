import { env } from "cloudflare:test";
import { describe, expect, test } from "vitest";
import { account } from "../src/auth";
import { ALLOWED } from "../src/zero";
import {
  addPasskey,
  age,
  Browser,
  backupSignIn,
  email,
  link,
  Mac,
  mail,
  mails,
  NEW,
  PASSWORD,
  passkeyIn,
  passkeySignIn,
  signedIn,
  signedUp,
  verify,
} from "./helpers";
import { registration } from "./webauthn";

const rows = async (table: string) =>
  (
    await env.DB.prepare(`select * from "${table}"`).all<
      Record<string, unknown>
    >()
  ).results;

const BACKUP = /^ZB-[2-9A-HJ-NP-TV-Z]{6}(-[2-9A-HJ-NP-TV-Z]{5}){4}$/u;

/** A signed-up account with a passkey: the passkey's key and id, and the first backup code. */
async function withPasskey() {
  const up = await signedUp();
  const passkey = await addPasskey(up.browser);
  expect(passkey.status, JSON.stringify(passkey.body)).toBe(200);
  return { ...up, ...passkey, code: passkey.body.backupCode as string };
}

async function attach(browser: Browser, address: string, mac: Mac) {
  const challenge = await browser.challenge();
  return browser.json("/zero/devices/attach", {
    body: await mac.statement(address, challenge),
  });
}

/** A wrapped Secret Key's shape (0x01 and 54 bytes): the server can't tell a real one from this. */
const blobOf = (version = 1, length = 55) =>
  btoa(
    String.fromCharCode(
      version,
      ...crypto.getRandomValues(new Uint8Array(length - 1))
    )
  );

function keep(browser: Browser, credentialID: string, mac: Mac, blob: string) {
  return browser.json("/zero/wrap", {
    body: { blob, credentialID, signing: mac.signing },
  });
}

describe("the allow-list", () => {
  test("is exactly the reviewed list", () => {
    expect([...ALLOWED].sort()).toEqual(
      [
        "/sign-up/email",
        "/verify-email",
        "/send-verification-email",
        "/sign-in/email",
        "/sign-out",
        "/get-session",
        "/list-sessions",
        "/revoke-session",
        "/revoke-sessions",
        "/revoke-other-sessions",
        "/change-password",
        "/change-email",
        "/delete-user",
        "/reset-password",
        "/passkey/generate-register-options",
        "/passkey/verify-registration",
        "/passkey/delete-passkey",
        "/passkey/generate-authenticate-options",
        "/passkey/verify-authentication",
        "/passkey/list-user-passkeys",
        "/zero/reset/request",
        "/zero/backup/sign-in",
        "/zero/backup/new",
        "/zero/password",
        "/zero/challenge",
        "/zero/devices",
        "/zero/devices/attach",
        "/zero/devices/remove",
        "/zero/wrap",
        "/zero/wrap/drop",
        "/zero/lease",
        "/ok",
      ].sort()
    );
  });

  test("every endpoint better-auth has outside the allow-list answers 404", async () => {
    const endpoints = Object.values(
      account(env).api as Record<
        string,
        { path?: string; options?: { method?: string | string[] } }
      >
    );
    const closed = endpoints.filter((e) => e.path && !ALLOWED.has(e.path));
    for (const path of [
      "/request-password-reset",
      "/reset-password/:token",
      "/sign-in/social",
      "/link-social",
      "/update-user",
      "/passkey/update-passkey",
    ]) {
      expect(closed.map((e) => e.path)).toContain(path);
    }
    const { browser } = await signedUp();
    for (const endpoint of closed) {
      const method = [endpoint.options?.method].flat()[0] ?? "GET";
      const path = (endpoint.path as string)
        .replace(":token", "x")
        .replace(":id", "x");
      const response = await browser.fetch(
        path,
        method === "GET"
          ? {}
          : { body: { email: "a@b.c", newPassword: PASSWORD, token: "x" } }
      );
      expect(response.status, `${method} ${path}`).toBe(404);
    }
  });
});

describe("sign-up", () => {
  test("a new and a taken e-mail get the same answer and no session; the mail differs", async () => {
    const { email: taken } = await signedUp();
    const fresh = email();
    const answers = [];
    for (const address of [fresh, taken]) {
      const browser = new Browser();
      const { status, body } = await browser.json("/sign-up/email", {
        body: { email: address, name: "", password: PASSWORD },
      });
      answers.push({
        cookies: [...browser.cookies.keys()],
        keys: Object.keys(body ?? {}).sort(),
        status,
        token: body?.token,
        userKeys: Object.keys(body?.user ?? {}).sort(),
      });
    }
    expect(answers[0]).toEqual(answers[1]);
    expect(answers[0].status).toBe(200);
    expect(answers[0].token).toBeNull();
    expect(answers[0].cookies).toEqual([]);
    expect((await mail(fresh, "Confirm")).text).toContain(
      "https://localhost/account#verify="
    );
    const already = await mail(taken, "already");
    expect(already.text).not.toContain("token=");
  });

  test("sign-in waits for the e-mail to be verified; the link signs in", async () => {
    const address = email();
    const browser = new Browser();
    await browser.json("/sign-up/email", {
      body: { email: address, name: "", password: PASSWORD },
    });
    const early = await new Browser().json("/sign-in/email", {
      body: { email: address, password: PASSWORD },
    });
    expect(early.status).toBe(403);
    await verify(browser, address);
    const session = await browser.json("/get-session");
    expect(session.body?.session.method).toBe("email");
    expect(session.body?.user.email).toBe(address);
    expect(session.body?.user.emailVerified).toBe(true);
    expect((await signedIn(address)).cookies.size).toBeGreaterThan(0);
  });

  test("the confirm link verifies only with the sign-up's password: a squatter's account stays unverified", async () => {
    const address = email();
    await new Browser().json("/sign-up/email", {
      body: { email: address, name: "", password: "the squatter's password" },
    });
    expect((await mail(address, "Confirm")).text).toContain(
      "If you didn't sign up, ignore this"
    );
    // The owner opens the link and can't give the password: refused, and nothing is verified or signed in.
    for (const password of [null, PASSWORD]) {
      const owner = new Browser();
      const response = await verify(owner, address, "Confirm", password);
      expect(response.status, String(password)).toBe(403);
      expect((await owner.json("/get-session")).body).toBeNull();
    }
    const user = (await rows("user")).find((u) => u.email === address);
    expect(user?.emailVerified).toBe(0);
    // The owner's way in is a reset, which proves the mailbox (below).
  });

  test("a name, an image or another field is refused", async () => {
    for (const extra of [
      { name: "Ann" },
      { image: "https://x.test/a.png" },
      { name: "", role: "admin" },
    ]) {
      const { status } = await new Browser().json("/sign-up/email", {
        body: { email: email(), name: "", password: PASSWORD, ...extra },
      });
      expect(status, JSON.stringify(extra)).toBe(403);
    }
  });
});

describe("fresh sign-in", () => {
  test("a session older than 10 minutes can't change the password", async () => {
    const { browser, userId } = await signedUp();
    await age(userId);
    const { status, body } = await browser.json("/change-password", {
      body: { currentPassword: PASSWORD, newPassword: NEW },
    });
    expect(status).toBe(403);
    expect(body.code).toBe("SESSION_NOT_FRESH");
  });

  test("a fresh password sign-in changes the password of an account with no passkey, and mails it", async () => {
    const { email: address } = await signedUp();
    const browser = await signedIn(address);
    const { status } = await browser.json("/change-password", {
      body: { currentPassword: PASSWORD, newPassword: NEW },
    });
    expect(status).toBe(200);
    expect((await mail(address, "password was changed")).text).toBeTruthy();
    await signedIn(address, NEW);
  });

  test("a changed password signs out every other session, whatever the page asks", async () => {
    const { browser: other, email: address } = await signedUp();
    const browser = await signedIn(address);
    const { status } = await browser.json("/change-password", {
      body: {
        currentPassword: PASSWORD,
        newPassword: NEW,
        revokeOtherSessions: false,
      },
    });
    expect(status).toBe(200);
    expect((await other.json("/get-session")).body).toBeNull();
    expect((await browser.json("/get-session")).body?.user.email).toBe(address);
  });

  test("the sign-in method is the server's: a body can't set it", async () => {
    const { email: address, userId } = await signedUp();
    const browser = new Browser();
    await browser.json("/sign-in/email", {
      body: { email: address, method: "passkey", password: PASSWORD },
    });
    const methods = (await rows("session"))
      .filter((s) => s.userId === userId)
      .map((s) => s.method);
    expect(methods.sort()).toEqual(["email", "password"]);
  });

  test("the first passkey needs only a fresh password sign-in, and answers the first backup code", async () => {
    const { email: address } = await signedUp();
    const browser = await signedIn(address);
    const passkey = await addPasskey(browser);
    expect(passkey.status).toBe(200);
    expect(passkey.body.backupCode).toMatch(BACKUP);
    expect((await mail(address, "passkey was added")).text).toBeTruthy();
  });

  test("with a passkey, a password sign-in can't make a strong change", async () => {
    const { email: address, row } = await withPasskey();
    const browser = await signedIn(address);
    const strong: [string, unknown][] = [
      ["/change-password", { currentPassword: PASSWORD, newPassword: NEW }],
      ["/change-email", { newEmail: email() }],
      ["/delete-user", {}],
      ["/zero/backup/new", {}],
      ["/passkey/delete-passkey", { id: row }],
      ["/zero/password", { newPassword: NEW }],
    ];
    for (const [path, body] of strong) {
      const answer = await browser.json(path, { body });
      expect(answer.status, path).toBe(403);
      expect(answer.body.code, path).toBe("PASSKEY_NEEDED");
    }
    const options = await browser.json("/passkey/generate-register-options");
    expect(options.status).toBe(403);
    expect(options.body.code).toBe("PASSKEY_NEEDED");
  });

  test("with a passkey, a passkey sign-in makes them", async () => {
    const { email: address, key, id } = await withPasskey();
    const browser = await passkeySignIn(key, id);
    expect((await addPasskey(browser)).status).toBe(200);
    const code = await browser.json("/zero/backup/new", { body: {} });
    expect(code.status).toBe(200);
    expect(code.body.code).toMatch(BACKUP);
    const changed = await browser.json("/change-password", {
      body: { currentPassword: PASSWORD, newPassword: NEW },
    });
    expect(changed.status).toBe(200);
    expect((await mail(address, "password was changed")).text).toBeTruthy();
  });

  test("a passkey sign-in older than 10 minutes isn't strong", async () => {
    const { key, id, userId } = await withPasskey();
    const browser = await passkeySignIn(key, id);
    await age(userId);
    const answer = await browser.json("/zero/backup/new", { body: {} });
    expect(answer.status).toBe(403);
    expect(answer.body.code).toBe("SESSION_NOT_FRESH");
  });

  test("change-email: strong, then a link to the old address, then one to the new", async () => {
    const { email: address, key, id } = await withPasskey();
    const browser = await passkeySignIn(key, id);
    const next = email();
    const asked = await browser.json("/change-email", {
      body: { callbackURL: "/", newEmail: next },
    });
    expect(asked.status).toBe(200);
    await verify(browser, address, "Confirm the change", null);
    await verify(browser, next, "Confirm your new e-mail", null);
    const session = await browser.json("/get-session");
    expect(session.body.user.email).toBe(next);
  });

  test("delete-user with a strong sign-in deletes the account and its machines, and mails it", async () => {
    const { email: address, key, id, userId } = await withPasskey();
    const browser = await passkeySignIn(key, id);
    expect((await attach(browser, address, await Mac.make())).status).toBe(200);
    const { status } = await browser.json("/delete-user", { body: {} });
    expect(status).toBe(200);
    expect((await rows("user")).filter((u) => u.id === userId)).toHaveLength(0);
    expect(
      (await rows("device")).filter((d) => d.userId === userId)
    ).toHaveLength(0);
    expect((await mail(address, "deleted")).text).toBeTruthy();
  });
});

describe("password reset by e-mail", () => {
  async function request(address: string) {
    const before = (await rows("verification")).length;
    const { status, body } = await new Browser().json("/zero/reset/request", {
      body: { email: address },
    });
    return { body, rows: (await rows("verification")).length - before, status };
  }

  test("no account, a password account and a passkey account get the same answer; only the mail differs", async () => {
    const nobody = email();
    const { email: plain } = await signedUp();
    const { email: strong } = await withPasskey();
    const answers = [
      await request(nobody),
      await request(plain),
      await request(strong),
    ];
    expect(answers[1]).toEqual(answers[0]);
    expect(answers[2]).toEqual(answers[0]);
    expect(answers[0].status).toBe(200);
    expect(answers[0].rows).toBe(1);
    expect((await mail(plain, "Reset")).text).toContain(
      "https://localhost/account#reset="
    );
    const off = await mail(strong, "Reset");
    expect(off.text).not.toContain("https://localhost/account#reset=");
    expect(off.text).toContain("passkey");
    expect(off.text).toContain("backup code");
    expect(await mails(nobody)).toEqual([]);
  });

  test("the link resets once, ends every session, and mails a notice", async () => {
    const { browser, email: address } = await signedUp();
    const other = await signedIn(address);
    await request(address);
    const token = link((await mail(address, "Reset")).text).split("#reset=")[1];
    const identifiers = (await rows("verification")).map((r) =>
      String(r.identifier)
    );
    expect(identifiers.some((i) => i.includes(token))).toBe(false);
    const reset = await new Browser().json("/reset-password", {
      body: { newPassword: NEW, token },
    });
    expect(reset.status).toBe(200);
    expect((await browser.json("/get-session")).body).toBeNull();
    expect((await other.json("/get-session")).body).toBeNull();
    expect((await mail(address, "password was reset")).text).toBeTruthy();
    await signedIn(address, NEW);
    const again = await new Browser().json("/reset-password", {
      body: { newPassword: PASSWORD, token },
    });
    expect(again.status).toBe(400);
  });

  test("a token lives 30 minutes", async () => {
    const { email: address } = await signedUp();
    await request(address);
    const token = link((await mail(address, "Reset")).text).split("#reset=")[1];
    const life = (await rows("verification"))
      .map((r) => new Date(String(r.expiresAt)).getTime() - Date.now())
      .sort((a, b) => b - a)[0];
    expect(life).toBeLessThanOrEqual(30 * 60 * 1000);
    expect(life).toBeGreaterThan(29 * 60 * 1000);
    await env.DB.prepare(`update "verification" set "expiresAt" = ?`)
      .bind(new Date(Date.now() - 1000).toISOString())
      .run();
    const late = await new Browser().json("/reset-password", {
      body: { newPassword: NEW, token },
    });
    expect(late.status).toBe(400);
  });

  test("a passkey added after the mail turns the link off", async () => {
    const { browser, email: address } = await signedUp();
    await request(address);
    const token = link((await mail(address, "Reset")).text).split("#reset=")[1];
    expect((await addPasskey(browser)).status).toBe(200);
    const { status } = await new Browser().json("/reset-password", {
      body: { newPassword: NEW, token },
    });
    expect(status).toBe(403);
  });

  test("a reset proves the mailbox: it verifies a squatted sign-up", async () => {
    const address = email();
    await new Browser().json("/sign-up/email", {
      body: { email: address, name: "", password: "the squatter's password" },
    });
    await request(address);
    const token = link((await mail(address, "Reset")).text).split("#reset=")[1];
    await new Browser().json("/reset-password", {
      body: { newPassword: NEW, token },
    });
    const user = (await rows("user")).find((u) => u.email === address);
    expect(user?.emailVerified).toBe(1);
    await signedIn(address, NEW);
  });
});

describe("the backup code", () => {
  test("signs in once with the e-mail, answers the next code, and mails a notice", async () => {
    const { email: address, code, userId } = await withPasskey();
    const first = await backupSignIn(address, code);
    expect(first.status).toBe(200);
    expect(first.body.code).toMatch(BACKUP);
    expect(first.body.code).not.toBe(code);
    expect((await first.browser.json("/get-session")).body.user.id).toBe(
      userId
    );
    expect((await mail(address, "backup code was used")).text).toBeTruthy();
    expect((await backupSignIn(address, code)).status).toBe(403);
    expect((await backupSignIn(address, first.body.code)).status).toBe(200);
  });

  test("a wrong code and an unknown e-mail get the same refusal", async () => {
    const { email: address, code } = await withPasskey();
    // The last symbol changed to another: one set to a fixed "2" was the right code whenever the code ended in 2.
    const last = code.endsWith("2") ? "3" : "2";
    const wrong = await backupSignIn(address, `${code.slice(0, -1)}${last}`);
    const unknown = await backupSignIn(email(), code);
    expect(wrong.status).toBe(403);
    expect(unknown).toMatchObject({ body: wrong.body, status: wrong.status });
  });

  test("its session sets a new password with no old one and removes passkeys", async () => {
    const { email: address, code, row } = await withPasskey();
    const { browser } = await backupSignIn(address, code);
    expect(
      (await browser.json("/zero/password", { body: { newPassword: NEW } }))
        .status
    ).toBe(200);
    expect(
      (await browser.json("/passkey/delete-passkey", { body: { id: row } }))
        .status
    ).toBe(200);
    expect((await mail(address, "passkey was removed")).text).toBeTruthy();
    await signedIn(address, NEW);
  });

  test("a password session can't set a password without the old one", async () => {
    const { email: address } = await signedUp();
    const browser = await signedIn(address);
    const { status } = await browser.json("/zero/password", {
      body: { newPassword: NEW },
    });
    expect(status).toBe(403);
  });

  test("is kept hashed", async () => {
    const { code, userId } = await withPasskey();
    const user = (await rows("user")).find((u) => u.id === userId);
    expect(user?.backup).toBeTruthy();
    expect(JSON.stringify(await rows("user"))).not.toContain(code.slice(3));
  });
});

describe("machines", () => {
  test("attach after sign-in: the first says so, the next doesn't, both are listed", async () => {
    const { browser, email: address } = await signedUp();
    const one = await Mac.make();
    const two = await Mac.make();
    const first = await attach(browser, address, one);
    expect(first.status, JSON.stringify(first.body)).toBe(200);
    expect(first.body.first).toBe(true);
    expect((await attach(browser, address, two)).body.first).toBe(false);
    const listed = await browser.json("/zero/devices");
    expect(listed.body).toEqual(expect.arrayContaining([one.row, two.row]));
    expect((await mail(address, "machine was added")).text).toBeTruthy();
  });

  test("a machine's name, as its Mac says it, is kept at attach and listed: a label, plain text up to 64", async () => {
    const { browser, email: address } = await signedUp();
    const named = await Mac.make();
    const statement = await named.statement(address, await browser.challenge());
    const added = await browser.json("/zero/devices/attach", {
      body: { ...statement, name: "Studio" },
    });
    expect(added.status, JSON.stringify(added.body)).toBe(200);
    // 64 characters as zerod counts them, though 128 UTF-16 units.
    const wide = await Mac.make();
    const emoji = await browser.json("/zero/devices/attach", {
      body: {
        ...(await wide.statement(address, await browser.challenge())),
        name: "🖥".repeat(64),
      },
    });
    expect(emoji.status, JSON.stringify(emoji.body)).toBe(200);
    for (const name of ["x".repeat(65), "two\nlines", ""]) {
      const other = await Mac.make();
      const said = await other.statement(address, await browser.challenge());
      const refused = await browser.json("/zero/devices/attach", {
        body: { ...said, name },
      });
      expect(refused.status, name).toBe(400);
    }
    const unnamed = await Mac.make();
    expect((await attach(browser, address, unnamed)).status).toBe(200);
    const listed = (await browser.json("/zero/devices")).body;
    expect(listed).toEqual(
      expect.arrayContaining([{ ...named.row, name: "Studio" }, unnamed.row])
    );
  });

  test("a bad signature, another e-mail, a used challenge or another account's machine is refused", async () => {
    const { browser, email: address } = await signedUp();
    const mac = await Mac.make();
    const statement = await mac.statement(address, await browser.challenge());
    const forged = {
      ...(await mac.statement(address, await browser.challenge())),
      noise: (await Mac.make()).noise,
    };
    expect(
      (await browser.json("/zero/devices/attach", { body: forged })).status
    ).toBe(403);
    const other = await mac.statement(email(), await browser.challenge());
    expect(
      (await browser.json("/zero/devices/attach", { body: other })).status
    ).toBe(403);
    expect(
      (await browser.json("/zero/devices/attach", { body: statement })).status
    ).toBe(200);
    expect(
      (await browser.json("/zero/devices/attach", { body: statement })).status
    ).toBe(403);
    const stranger = await signedUp();
    const taken = await attach(stranger.browser, stranger.email, mac);
    expect(taken.status).toBe(403);
    expect(taken.body.message).toBe("that machine is on an account already");
  });

  test("a machine already in the account attaches again: its row takes the new name and relay, one row, no mail", async () => {
    const { browser, email: address } = await signedUp();
    const mac = await Mac.make();
    expect((await attach(browser, address, mac)).status).toBe(200);
    const mailed = (await mails(address)).length;
    const moved = new Mac(
      mac.keys,
      mac.signing,
      mac.noise,
      "wss://other.example",
      mac.mac
    );
    const again = await browser.json("/zero/devices/attach", {
      body: {
        ...(await moved.statement(address, await browser.challenge())),
        name: "Studio",
      },
    });
    expect(again.status, JSON.stringify(again.body)).toBe(200);
    expect(again.body.first).toBe(false);
    const listed = (await browser.json("/zero/devices")).body;
    expect(listed).toEqual([{ ...moved.row, name: "Studio" }]);
    expect((await mails(address)).length).toBe(mailed);
    // Another account's attach of it stays refused.
    const stranger = await signedUp();
    const taken = await attach(stranger.browser, stranger.email, mac);
    expect(taken.status).toBe(403);
  });

  test("attach needs a fresh sign-in", async () => {
    const { browser, email: address, userId } = await signedUp();
    const challenge = await browser.challenge();
    await age(userId);
    const { status } = await browser.json("/zero/devices/attach", {
      body: await (await Mac.make()).statement(address, challenge),
    });
    expect(status).toBe(403);
  });

  test("the last machine can be removed", async () => {
    const { browser, email: address } = await signedUp();
    const mac = await Mac.make();
    await attach(browser, address, mac);
    const { status } = await browser.json("/zero/devices/remove", {
      body: { signing: mac.signing },
    });
    expect(status).toBe(200);
    expect((await browser.json("/zero/devices")).body).toEqual([]);
  });
});

describe("the wall: a session, a reset or a backup code alone admits no device", () => {
  test("no answer to any of them holds anything a machine admits by", async () => {
    const { email: address, key, id, code } = await withPasskey();
    const mac = await Mac.make();
    const owner = await passkeySignIn(key, id);
    expect((await attach(owner, address, mac)).status).toBe(200);
    const wrapped = blobOf();
    expect((await keep(owner, id, mac, wrapped)).status).toBe(200);
    // Three ways in: a password sign-in after a reset, and a backup code (the passkey account can't reset by
    // e-mail, so the reset runs on a second, password-only account with the same Mac's listing in view).
    const backup = (await backupSignIn(address, code)).browser;
    const password = await signedIn(address);
    const plain = await signedUp();
    await new Browser().json("/zero/reset/request", {
      body: { email: plain.email },
    });
    const token = link((await mail(plain.email, "Reset")).text).split(
      "#reset="
    )[1];
    await new Browser().json("/reset-password", {
      body: { newPassword: NEW, token },
    });
    const reset = await signedIn(plain.email, NEW);
    // Every route on the list, with an empty body, from each of the three. Only the ones that take away (sign out,
    // revoke, delete) are left out: they end the session the next call needs, and give nothing.
    const takeAway = new Set([
      "/sign-out",
      "/revoke-session",
      "/revoke-sessions",
      "/revoke-other-sessions",
      "/delete-user",
    ]);
    const seen: string[] = [];
    for (const browser of [backup, password, reset]) {
      for (const path of [...ALLOWED].filter((p) => !takeAway.has(p))) {
        const get = await browser.fetch(path);
        seen.push(await get.text());
        if (get.status === 404 || get.status === 405) {
          seen.push(await (await browser.fetch(path, { body: {} })).text());
        }
      }
    }
    const everything = seen.join("\n");
    expect(everything).not.toMatch(/Z1-|admit|endorsement|secret/iu);
    // The wrapped key reaches only a sign-in with its own passkey.
    expect(everything).not.toContain(wrapped);
    const devices = await rows("device");
    for (const row of devices) {
      expect(Object.keys(row).sort()).toEqual(
        [
          "createdAt",
          "id",
          "mac",
          "name",
          "noise",
          "relay",
          "signing",
          "userId",
        ].sort()
      );
    }
    const dump = JSON.stringify(
      await Promise.all(
        [
          "user",
          "session",
          "account",
          "verification",
          "passkey",
          "device",
          "wrap",
        ].map(rows)
      )
    );
    expect(dump).not.toMatch(/Z1-|endorsement/u);
  });
});

describe("what the server keeps", () => {
  test("rows hold no name, image, IP or user agent", async () => {
    const { email: address } = await signedUp();
    const browser = new Browser();
    const signIn = await browser.json("/sign-in/email", {
      body: { email: address, password: PASSWORD },
      headers: {
        "user-agent": "Mozilla/5.0 Secret Agent",
        "x-forwarded-for": "203.0.113.9",
        "x-real-ip": "203.0.113.9",
      },
    });
    expect(signIn.status).toBe(200);
    const user = (await rows("user")).find((u) => u.email === address);
    expect(user?.name).toBe("");
    expect(user?.image).toBeNull();
    const sessions = (await rows("session")).filter(
      (s) => s.userId === user?.id
    );
    expect(sessions.length).toBe(2);
    for (const session of sessions) {
      expect(session.ipAddress).toBe("");
      expect(session.userAgent).toBe("");
    }
    const accounts = (await rows("account")).filter(
      (a) => a.userId === user?.id
    );
    expect(
      accounts.map((a) => [
        a.providerId,
        a.accessToken,
        a.refreshToken,
        a.idToken,
        a.scope,
      ])
    ).toEqual([["credential", null, null, null, null]]);
    const tables = (
      await env.DB.prepare(
        "select name from sqlite_master where type = 'table'"
      ).all<{ name: string }>()
    ).results.map((t) => t.name);
    expect(tables).not.toContain("rateLimit");
  });

  test("a passkey keeps no name or authenticator model", async () => {
    const { userId, id } = await withPasskey();
    const kept = (await rows("passkey")).filter((p) => p.userId === userId);
    expect(kept).toHaveLength(1);
    expect(kept[0].name).toBeNull();
    expect(kept[0].aaguid).toBeNull();
    expect(kept[0].credentialID).toBe(id);
  });

  test("the user's own answers never carry the backup code's hash", async () => {
    const { browser } = await withPasskey();
    const session = await browser.json("/get-session");
    expect(Object.keys(session.body.user)).not.toContain("backup");
  });

  test("challenges are kept hashed", async () => {
    const { browser } = await signedUp();
    const challenge = await browser.challenge();
    const identifiers = (await rows("verification")).map((r) =>
      String(r.identifier)
    );
    expect(identifiers.some((i) => i.includes(challenge))).toBe(false);
  });
});

describe("passkeys", () => {
  test("options offer any authenticator, ask for user verification, and take no attachment", async () => {
    const { browser } = await signedUp();
    const { status, body } = await browser.json(
      "/passkey/generate-register-options"
    );
    expect(status).toBe(200);
    expect(body.authenticatorSelection.authenticatorAttachment).toBeUndefined();
    expect(body.authenticatorSelection.userVerification).toBe("required");
    for (const query of [
      "?authenticatorAttachment=platform",
      "?name=MacBook",
      "?context=x",
    ]) {
      expect(
        (await browser.json(`/passkey/generate-register-options${query}`))
          .status,
        query
      ).toBe(403);
    }
  });
});

/**
 * The limiter counts by the clock's minute (a window starts on the minute, as the Workers one's does here), so tries
 * that fall either side of a minute's start are counted apart, and the last of them isn't refused. `tries` is run
 * again, whole and on new keys of its own, until all of it fell in one window: once more at the most, as its few
 * requests take far less than a minute.
 */
async function inOneWindow<T>(
  tries: () => Promise<T>,
  now: () => number = Date.now
): Promise<T> {
  for (;;) {
    const minute = Math.floor(now() / 60_000);
    const result = await tries();
    if (Math.floor(now() / 60_000) === minute) {
      return result;
    }
  }
}

describe("the rate limiter", () => {
  // Eleven sign-ins each hash a password: seconds of work where the machine gives tests little (a build at low
  // priority), and twice that when a minute starts in between.
  const MANY_TRIES = 120_000;

  test("tries either side of a minute's start are made again, in one window", async () => {
    // A clock that passes a minute's start during the first run, and stays within the next one after.
    const clock = [59_000, 61_000, 61_000, 62_000];
    let runs = 0;
    const result = await inOneWindow(
      () => Promise.resolve(++runs),
      () => clock.shift() ?? 62_000
    );
    expect([result, runs]).toEqual([2, 2]);
    expect(
      await inOneWindow(
        () => Promise.resolve("once"),
        () => 5000
      )
    ).toBe("once");
  });

  test(
    "the 11th sign-in a minute from one address is 429",
    async () => {
      const statuses = await inOneWindow(async () => {
        const { email: address } = await signedUp();
        const browser = new Browser();
        const tried: number[] = [];
        for (let i = 0; i < 11; i++) {
          tried.push(
            (
              await browser.json("/sign-in/email", {
                body: { email: address, password: "wrong password!" },
              })
            ).status
          );
        }
        return tried;
      });
      expect(statuses.slice(0, 10)).not.toContain(429);
      expect(statuses[10]).toBe(429);
    },
    MANY_TRIES
  );

  test(
    "the 11th sign-in a minute for one e-mail is 429, whatever the address",
    async () => {
      const statuses = await inOneWindow(async () => {
        const { email: address } = await signedUp();
        const tried: number[] = [];
        for (let i = 0; i < 11; i++) {
          tried.push(
            (
              await new Browser().json("/sign-in/email", {
                body: { email: address, password: "wrong password!" },
              })
            ).status
          );
        }
        return tried;
      });
      expect(statuses[10]).toBe(429);
    },
    MANY_TRIES
  );

  test(
    "the 11th backup-code try a minute for one e-mail is 429",
    async () => {
      const statuses = await inOneWindow(async () => {
        const { email: address } = await withPasskey();
        const tried: number[] = [];
        for (let i = 0; i < 11; i++) {
          tried.push((await backupSignIn(address, "ZB-WRONG")).status);
        }
        return tried;
      });
      expect(statuses[10]).toBe(429);
    },
    MANY_TRIES
  );

  test(
    "mail to one e-mail: the 4th a minute is 429",
    async () => {
      const statuses = await inOneWindow(async () => {
        const { email: address } = await signedUp();
        const tried: number[] = [];
        for (let i = 0; i < 4; i++) {
          tried.push(
            (
              await new Browser().json("/zero/reset/request", {
                body: { email: address },
              })
            ).status
          );
        }
        return tried;
      });
      expect(statuses.slice(0, 2)).not.toContain(429);
      expect(statuses[3]).toBe(429);
    },
    MANY_TRIES
  );

  test("reading the session isn't limited", async () => {
    const { browser } = await signedUp();
    const statuses: number[] = [];
    for (let i = 0; i < 15; i++) {
      statuses.push((await browser.fetch("/get-session")).status);
    }
    expect(statuses).not.toContain(429);
  });

  test(
    "making passkey options is",
    async () => {
      const statuses = await inOneWindow(async () => {
        const browser = new Browser();
        const tried: number[] = [];
        for (let i = 0; i < 11; i++) {
          tried.push(
            (await browser.fetch("/passkey/generate-authenticate-options"))
              .status
          );
        }
        return tried;
      });
      expect(statuses[10]).toBe(429);
    },
    MANY_TRIES
  );
});

describe("the secret", () => {
  test("without a real BETTER_AUTH_SECRET the API answers 503 and makes nothing", async () => {
    const { default: app } = await import("../src/index");
    for (const secret of [
      undefined,
      "",
      "short",
      "better-auth-secret-12345678901234567890",
    ]) {
      const response = await app.fetch(
        new Request("https://localhost/api/auth/ok", {
          headers: { origin: "https://localhost" },
        }),
        { ...env, BETTER_AUTH_SECRET: secret as string }
      );
      expect(response.status, String(secret)).toBe(503);
    }
  });
});

describe("the recorded mail", () => {
  test("is read only where ORIGIN is localhost and MAIL is record", async () => {
    const { default: app } = await import("../src/index");
    for (const changed of [
      { ORIGIN: "https://console.withzero.dev" },
      { MAIL: undefined },
    ]) {
      const response = await app.fetch(
        new Request("https://localhost/api/test/mail"),
        { ...env, ...changed }
      );
      expect(response.status, JSON.stringify(changed)).toBe(404);
    }
  });
});

describe("the Secret Key kept with a passkey", () => {
  /** An account with passkeys A and B, a machine attached, and a fresh sign-in with A. */
  async function twoPasskeys() {
    const a = await withPasskey();
    const mac = await Mac.make();
    const inA = await passkeySignIn(a.key, a.id);
    expect((await attach(inA, a.email, mac)).status).toBe(200);
    const b = await addPasskey(inA);
    expect(b.status, JSON.stringify(b.body)).toBe(200);
    return { ...a, b, inA, mac };
  }

  test("a sign-in with that passkey answers its blobs; another passkey's sign-in doesn't", async () => {
    const { key, id, b, inA, mac } = await twoPasskeys();
    const wrapped = blobOf();
    expect((await keep(inA, id, mac, wrapped)).body).toEqual({ kept: true });
    expect((await passkeyIn(key, id)).body.wraps).toEqual({
      [mac.signing]: wrapped,
    });
    expect((await passkeyIn(b.key, b.id)).body.wraps).toEqual({});
    // Kept again: the one before is replaced.
    const again = blobOf();
    expect((await keep(inA, id, mac, again)).status).toBe(200);
    expect((await passkeyIn(key, id)).body.wraps).toEqual({
      [mac.signing]: again,
    });
  });

  test("refused: a password session, another passkey's id, an unlisted machine, a bad blob, a stale session", async () => {
    const { email: address, userId, id, b, inA, mac } = await twoPasskeys();
    const password = await signedIn(address);
    expect((await keep(password, id, mac, blobOf())).status).toBe(403);
    expect((await keep(inA, b.id, mac, blobOf())).status).toBe(403);
    expect((await keep(inA, id, await Mac.make(), blobOf())).status).toBe(404);
    expect((await keep(inA, id, mac, blobOf(2))).status).toBe(400);
    expect((await keep(inA, id, mac, blobOf(1, 54))).status).toBe(400);
    expect((await keep(inA, id, mac, "not base64!")).status).toBe(400);
    await age(userId);
    expect((await keep(inA, id, mac, blobOf())).status).toBe(403);
    expect(await rows("wrap")).not.toContainEqual(
      expect.objectContaining({ userId })
    );
  });

  test("a passkey's answer that carries extension results other than credProps is refused, at sign-in and at registration", async () => {
    const { key, id } = await withPasskey();
    const prf = { prf: { results: { first: "AAAA" } } };
    expect((await passkeyIn(key, id, prf)).status).toBe(403);
    expect((await passkeyIn(key, id, { prf: { enabled: true } })).status).toBe(
      403
    );
    // What today's page posts (toJSON() after simplewebauthn's credProps) still goes through.
    expect((await passkeyIn(key, id, { credProps: { rk: true } })).status).toBe(
      200
    );
    // A second passkey needs a passkey sign-in.
    const browser = await passkeySignIn(key, id);
    const options = await browser.json("/passkey/generate-register-options");
    const response = {
      ...(await registration(options.body)),
      clientExtensionResults: prf,
    };
    expect(
      (
        await browser.json("/passkey/verify-registration", {
          body: { response },
        })
      ).status
    ).toBe(403);
    const today = {
      ...(await registration(options.body)),
      clientExtensionResults: { credProps: { rk: true } },
    };
    expect(
      (
        await browser.json("/passkey/verify-registration", {
          body: { response: today },
        })
      ).status
    ).toBe(200);
  });

  test("removing a passkey drops its blobs and names their machines; the other passkey's stay", async () => {
    const { key, id, b, inA, mac, row } = await twoPasskeys();
    await keep(inA, id, mac, blobOf());
    const inB = await passkeySignIn(b.key, b.id);
    await keep(inB, b.id, mac, blobOf());
    const removed = await inB.json("/passkey/delete-passkey", {
      body: { id: row },
    });
    expect(removed.status, JSON.stringify(removed.body)).toBe(200);
    expect(removed.body.hadKeysFor).toEqual([mac.signing]);
    expect((await rows("wrap")).filter((w) => w.passkeyId === row)).toEqual([]);
    expect((await passkeyIn(b.key, b.id)).body.wraps).toHaveProperty(
      mac.signing
    );
    expect((await passkeyIn(key, id)).status).not.toBe(200);
  });

  test("dropping by machine: one passkey's blob, or every passkey's; removing the machine drops them", async () => {
    const { key, id, b, inA, mac, email: address } = await twoPasskeys();
    const other = await Mac.make();
    expect((await attach(inA, address, other)).status).toBe(200);
    await keep(inA, id, mac, blobOf());
    await keep(inA, id, other, blobOf());
    const inB = await passkeySignIn(b.key, b.id);
    await keep(inB, b.id, mac, blobOf());
    // One passkey's, from any session.
    const password = await signedIn(address);
    await password.json("/zero/wrap/drop", {
      body: { credentialID: b.id, signing: mac.signing },
    });
    expect(Object.keys((await passkeyIn(b.key, b.id)).body.wraps)).toEqual([]);
    expect(Object.keys((await passkeyIn(key, id)).body.wraps).sort()).toEqual(
      [mac.signing, other.signing].sort()
    );
    // Every passkey's, for a new Secret Key on that machine.
    await password.json("/zero/wrap/drop", { body: { signing: mac.signing } });
    expect(Object.keys((await passkeyIn(key, id)).body.wraps)).toEqual([
      other.signing,
    ]);
    await password.json("/zero/devices/remove", {
      body: { signing: other.signing },
    });
    expect((await passkeyIn(key, id)).body.wraps).toEqual({});
  });
});

// Signing out and in again always works, from any sign-in and whatever the server already did with the session: the
// page ends signed out either way (the user, 2026-12-04: "I can't log out and sign back in").
describe("sign out", () => {
  test("ends every kind of sign-in, and signing in again works", async () => {
    const { browser, email: address } = await signedUp();
    const added = await addPasskey(browser);
    expect(added.status).toBe(200);
    const byPasskey = await passkeySignIn(added.key, added.id);
    const byPassword = await signedIn(address);
    for (const signedInBrowser of [browser, byPasskey, byPassword]) {
      expect(
        (await signedInBrowser.json("/sign-out", { body: {} })).status
      ).toBe(200);
      expect((await signedInBrowser.json("/get-session")).body).toBeNull();
    }
    expect(
      (await (await signedIn(address)).json("/get-session")).body.user.email
    ).toBe(address);
  });

  test("a session the server already ended still signs out", async () => {
    const { email: address } = await signedUp();
    const ended = await signedIn(address);
    const other = await signedIn(address);
    expect(
      (await other.json("/revoke-other-sessions", { body: {} })).status
    ).toBe(200);
    expect((await ended.json("/get-session")).body).toBeNull();
    const out = await ended.json("/sign-out", { body: {} });
    expect(out.status).toBe(200);
  });
});
