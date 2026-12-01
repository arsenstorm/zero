import { env } from "cloudflare:test";
import { describe, expect, test } from "vitest";
import { account } from "../src/auth";
import { ALLOWED } from "../src/zero";
import { Browser, email, Mac, PASSWORD, signed, signedUp } from "./helpers";
import { registration } from "./webauthn";

const rows = async (table: string) =>
  (
    await env.DB.prepare(`select * from "${table}"`).all<
      Record<string, unknown>
    >()
  ).results;

describe("the allow-list", () => {
  test("every endpoint better-auth has outside the allow-list answers 404", async () => {
    const endpoints = Object.values(
      account(env).api as Record<
        string,
        { path?: string; options?: { method?: string | string[] } }
      >
    );
    const closed = endpoints.filter((e) => e.path && !ALLOWED.has(e.path));
    // The ones the decisions name, so a rename in better-auth can't quietly drop them from this test.
    for (const path of [
      "/request-password-reset",
      "/reset-password",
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

  test("no reset: a reset request answers 404 and sends nothing", async () => {
    const { browser, email: address } = await signedUp();
    expect(
      (
        await browser.fetch("/request-password-reset", {
          body: { email: address },
        })
      ).status
    ).toBe(404);
    expect(
      (await rows("verification")).filter((r) =>
        String(r.value).includes("reset")
      )
    ).toHaveLength(0);
  });
});

describe("sign-up", () => {
  test("without a machine statement is refused, and makes no user", async () => {
    const browser = new Browser();
    const address = email();
    const { status } = await browser.json("/sign-up/email", {
      body: { email: address, name: "", password: PASSWORD },
    });
    expect(status).toBe(403);
    expect(
      (await rows("user")).filter((u) => u.email === address)
    ).toHaveLength(0);
  });

  test("a statement for another e-mail is refused", async () => {
    const browser = new Browser();
    const mac = await Mac.make();
    const [mine, theirs] = [email(), email()];
    const challenge = await browser.challenge("/sign-up/email", mine);
    const { status } = await browser.json("/sign-up/email", {
      body: { email: mine, name: "", password: PASSWORD },
      headers: { "x-zero-machine": await mac.statement(theirs, challenge) },
    });
    expect(status).toBe(403);
  });

  test("a statement's challenge works once", async () => {
    const browser = new Browser();
    const mac = await Mac.make();
    const address = email();
    const challenge = await browser.challenge("/sign-up/email", address);
    const headers = {
      "x-zero-machine": await mac.statement(address, challenge),
    };
    const body = { email: address, name: "", password: PASSWORD };
    expect(
      (await browser.json("/sign-up/email", { body, headers })).status
    ).toBe(200);
    expect(
      (
        await new Browser().json("/sign-up/email", {
          body: { ...body, email: email() },
          headers,
        })
      ).status
    ).toBe(403);
  });

  test("a machine on an account already is refused", async () => {
    const { mac } = await signedUp();
    const browser = new Browser();
    const address = email();
    const challenge = await browser.challenge("/sign-up/email", address);
    const { status } = await browser.json("/sign-up/email", {
      body: { email: address, name: "", password: PASSWORD },
      headers: { "x-zero-machine": await mac.statement(address, challenge) },
    });
    expect(status).toBe(403);
    expect(
      (await rows("user")).filter((u) => u.email === address)
    ).toHaveLength(0);
  });

  test("a name, an image or another field is refused", async () => {
    for (const extra of [
      { name: "Arsen" },
      { image: "https://x", name: "" },
      { callbackURL: "/", name: "" },
    ]) {
      const browser = new Browser();
      const mac = await Mac.make();
      const address = email();
      const challenge = await browser.challenge("/sign-up/email", address);
      const { status } = await browser.json("/sign-up/email", {
        body: { email: address, password: PASSWORD, ...extra },
        headers: { "x-zero-machine": await mac.statement(address, challenge) },
      });
      expect(status, JSON.stringify(extra)).toBe(403);
    }
  });

  test("lists the Mac, its keys and relay only", async () => {
    const { browser, mac } = await signedUp();
    const { status, body } = await browser.json("/zero/devices");
    expect(status).toBe(200);
    expect(body).toEqual([mac.row]);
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

  test("challenges are kept hashed", async () => {
    const browser = new Browser();
    const challenge = await browser.challenge("/sign-up/email", email());
    const identifiers = (await rows("verification")).map((r) =>
      String(r.identifier)
    );
    expect(identifiers.some((i) => i.includes(challenge))).toBe(false);
  });
});

async function passkeyOptions(browser: Browser, query = "") {
  return browser.json(`/passkey/generate-register-options${query}`);
}

describe("passkeys", () => {
  test("options offer any authenticator, ask for user verification, and take no attachment", async () => {
    const { browser } = await signedUp();
    const { status, body } = await passkeyOptions(browser);
    expect(status).toBe(200);
    expect(body.authenticatorSelection.authenticatorAttachment).toBeUndefined();
    expect(body.authenticatorSelection.userVerification).toBe("required");
    for (const query of [
      "?authenticatorAttachment=platform",
      "?name=MacBook",
      "?context=x",
    ]) {
      expect((await passkeyOptions(browser, query)).status, query).toBe(403);
    }
  });

  test("a passkey without a member's signature is refused", async () => {
    const { browser } = await signedUp();
    const response = await registration((await passkeyOptions(browser)).body);
    expect(
      (
        await browser.json("/passkey/verify-registration", {
          body: { response },
        })
      ).status
    ).toBe(403);
    expect(await rows("passkey")).toHaveLength(0);
  });

  test("a passkey signed by another account's Mac is refused", async () => {
    const { browser } = await signedUp();
    const { mac: stranger } = await signedUp();
    const response = await registration((await passkeyOptions(browser)).body);
    const headers = await signed(
      browser,
      stranger,
      "/passkey/verify-registration",
      [response.id, response.response.attestationObject]
    );
    expect(
      (
        await browser.json("/passkey/verify-registration", {
          body: { response },
          headers,
        })
      ).status
    ).toBe(403);
  });

  test("a passkey signed by the account's Mac is kept, with no name or authenticator model", async () => {
    const { browser, mac, userId } = await signedUp();
    const response = await registration((await passkeyOptions(browser)).body);
    const headers = await signed(browser, mac, "/passkey/verify-registration", [
      response.id,
      response.response.attestationObject,
    ]);
    const { status, body } = await browser.json(
      "/passkey/verify-registration",
      { body: { response }, headers }
    );
    expect(status, JSON.stringify(body)).toBe(200);
    const kept = (await rows("passkey")).filter((p) => p.userId === userId);
    expect(kept).toHaveLength(1);
    expect(kept[0].name).toBeNull();
    expect(kept[0].aaguid).toBeNull();
    expect(kept[0].credentialID).toBe(response.id);
  });

  test("a signature over another credential is refused", async () => {
    const { browser, mac } = await signedUp();
    const response = await registration((await passkeyOptions(browser)).body);
    const headers = await signed(browser, mac, "/passkey/verify-registration", [
      "another",
      response.response.attestationObject,
    ]);
    expect(
      (
        await browser.json("/passkey/verify-registration", {
          body: { response },
          headers,
        })
      ).status
    ).toBe(403);
  });

  test("a name is refused", async () => {
    const { browser, mac } = await signedUp();
    const response = await registration((await passkeyOptions(browser)).body);
    const headers = await signed(browser, mac, "/passkey/verify-registration", [
      response.id,
      response.response.attestationObject,
    ]);
    expect(
      (
        await browser.json("/passkey/verify-registration", {
          body: { name: "YubiKey", response },
          headers,
        })
      ).status
    ).toBe(403);
  });
});

const NEW = "a brand new password here";

describe("signed changes", () => {
  test("change-password unsigned is 403", async () => {
    const { browser } = await signedUp();
    const { status } = await browser.json("/change-password", {
      body: { currentPassword: PASSWORD, newPassword: NEW },
    });
    expect(status).toBe(403);
  });

  test("a signature by a key the account doesn't list is 403", async () => {
    const { browser } = await signedUp();
    const headers = await signed(
      browser,
      await Mac.make(),
      "/change-password",
      [NEW]
    );
    expect(
      (
        await browser.json("/change-password", {
          body: { currentPassword: PASSWORD, newPassword: NEW },
          headers,
        })
      ).status
    ).toBe(403);
  });

  test("a signature over another new password is 403", async () => {
    const { browser, mac } = await signedUp();
    const headers = await signed(browser, mac, "/change-password", [
      "some other password",
    ]);
    expect(
      (
        await browser.json("/change-password", {
          body: { currentPassword: PASSWORD, newPassword: NEW },
          headers,
        })
      ).status
    ).toBe(403);
  });

  test("a challenge for another path is 403", async () => {
    const { browser, mac } = await signedUp();
    const challenge = await browser.challenge("/change-email");
    const headers = {
      "x-zero-signature": await mac.change("/change-password", challenge, [
        NEW,
      ]),
    };
    expect(
      (
        await browser.json("/change-password", {
          body: { currentPassword: PASSWORD, newPassword: NEW },
          headers,
        })
      ).status
    ).toBe(403);
  });

  test("a change signed for one account doesn't apply to another's session", async () => {
    const mine = await signedUp();
    const theirs = await signedUp();
    // My own Mac signs, over my own challenge: sent with their session, it must not change their password.
    const headers = await signed(mine.browser, mine.mac, "/change-password", [
      NEW,
    ]);
    const { status } = await theirs.browser.json("/change-password", {
      body: { currentPassword: PASSWORD, newPassword: NEW },
      headers,
    });
    expect(status).toBe(403);
  });

  test("a signed change-password works once", async () => {
    const { browser, mac, email: address } = await signedUp();
    const headers = await signed(browser, mac, "/change-password", [NEW]);
    expect(
      (
        await browser.json("/change-password", {
          body: { currentPassword: PASSWORD, newPassword: NEW },
          headers,
        })
      ).status
    ).toBe(200);
    expect(
      (
        await browser.json("/change-password", {
          body: { currentPassword: NEW, newPassword: NEW },
          headers,
        })
      ).status
    ).toBe(403);
    expect(
      (
        await new Browser().json("/sign-in/email", {
          body: { email: address, password: NEW },
        })
      ).status
    ).toBe(200);
  });

  test("change-email: unsigned 403, signed changes it", async () => {
    const { browser, mac, userId } = await signedUp();
    const newEmail = email();
    expect(
      (await browser.json("/change-email", { body: { newEmail } })).status
    ).toBe(403);
    const headers = await signed(browser, mac, "/change-email", [newEmail]);
    expect(
      (await browser.json("/change-email", { body: { newEmail }, headers }))
        .status
    ).toBe(200);
    expect((await rows("user")).find((u) => u.id === userId)?.email).toBe(
      newEmail
    );
  });

  test("delete-user: unsigned 403, signed deletes the account and its machines", async () => {
    const { browser, mac, userId } = await signedUp();
    expect(
      (await browser.json("/delete-user", { body: { password: PASSWORD } }))
        .status
    ).toBe(403);
    const headers = await signed(browser, mac, "/delete-user", []);
    expect(
      (
        await browser.json("/delete-user", {
          body: { password: PASSWORD },
          headers,
        })
      ).status
    ).toBe(200);
    expect((await rows("user")).filter((u) => u.id === userId)).toHaveLength(0);
    expect(
      (await rows("device")).filter((d) => d.userId === userId)
    ).toHaveLength(0);
  });
});

describe("machines", () => {
  test("a second machine needs a listed one's signature; the last one stays", async () => {
    const { browser, mac } = await signedUp();
    const second = await Mac.make();
    expect(
      (await browser.json("/zero/devices/add", { body: second.row })).status
    ).toBe(403);
    const selfSigned = await signed(
      browser,
      second,
      "/zero/devices/add",
      second.values
    );
    expect(
      (
        await browser.json("/zero/devices/add", {
          body: second.row,
          headers: selfSigned,
        })
      ).status
    ).toBe(403);
    const headers = await signed(
      browser,
      mac,
      "/zero/devices/add",
      second.values
    );
    expect(
      (await browser.json("/zero/devices/add", { body: second.row, headers }))
        .status
    ).toBe(200);
    expect((await browser.json("/zero/devices")).body).toHaveLength(2);

    const remove = await signed(browser, second, "/zero/devices/remove", [
      mac.signing,
    ]);
    expect(
      (
        await browser.json("/zero/devices/remove", {
          body: { signing: mac.signing },
          headers: remove,
        })
      ).status
    ).toBe(200);
    const last = await signed(browser, second, "/zero/devices/remove", [
      second.signing,
    ]);
    expect(
      (
        await browser.json("/zero/devices/remove", {
          body: { signing: second.signing },
          headers: last,
        })
      ).status
    ).toBe(400);
    expect((await browser.json("/zero/devices")).body).toEqual([second.row]);
  });
});

describe("replacing a lost password", () => {
  test("works with no session, signed by the account's Mac, and ends every session", async () => {
    const { browser, mac, email: address, userId } = await signedUp();
    const stranger = new Browser();
    const headers = await signed(
      stranger,
      mac,
      "/zero/replace-password",
      [address, NEW],
      address
    );
    expect(
      (
        await stranger.json("/zero/replace-password", {
          body: { email: address, newPassword: NEW },
          headers,
        })
      ).status
    ).toBe(200);
    expect(
      (await rows("session")).filter((s) => s.userId === userId)
    ).toHaveLength(0);
    expect((await browser.json("/zero/devices")).status).toBe(401);
    expect(
      (
        await new Browser().json("/sign-in/email", {
          body: { email: address, password: NEW },
        })
      ).status
    ).toBe(200);
  });

  test("unsigned, or signed by another account's Mac, is 403", async () => {
    const { email: address } = await signedUp();
    const { mac: stranger } = await signedUp();
    const browser = new Browser();
    expect(
      (
        await browser.json("/zero/replace-password", {
          body: { email: address, newPassword: NEW },
        })
      ).status
    ).toBe(403);
    const headers = await signed(
      browser,
      stranger,
      "/zero/replace-password",
      [address, NEW],
      address
    );
    expect(
      (
        await browser.json("/zero/replace-password", {
          body: { email: address, newPassword: NEW },
          headers,
        })
      ).status
    ).toBe(403);
  });

  test("a challenge for my e-mail can't replace another account's password", async () => {
    const mine = await signedUp();
    const theirs = await signedUp();
    const browser = new Browser();
    const challenge = await browser.challenge(
      "/zero/replace-password",
      mine.email
    );
    const headers = {
      "x-zero-signature": await mine.mac.change(
        "/zero/replace-password",
        challenge,
        [theirs.email, NEW]
      ),
    };
    expect(
      (
        await browser.json("/zero/replace-password", {
          body: { email: theirs.email, newPassword: NEW },
          headers,
        })
      ).status
    ).toBe(403);
    expect(
      (
        await new Browser().json("/sign-in/email", {
          body: { email: theirs.email, password: PASSWORD },
        })
      ).status
    ).toBe(200);
  });

  test("the challenge for an unknown e-mail looks the same, and never checks", async () => {
    const browser = new Browser();
    const unknown = email();
    const challenge = await browser.challenge(
      "/zero/replace-password",
      unknown
    );
    expect(challenge).toMatch(/^[0-9a-f]{64}$/u);
    const mac = await Mac.make();
    const headers = {
      "x-zero-signature": await mac.change(
        "/zero/replace-password",
        challenge,
        [unknown, NEW]
      ),
    };
    expect(
      (
        await browser.json("/zero/replace-password", {
          body: { email: unknown, newPassword: NEW },
          headers,
        })
      ).status
    ).toBe(403);
  });
});

describe("the rate limiter", () => {
  test("the 11th sign-in a minute from one address is 429", async () => {
    const { email: address } = await signedUp();
    const browser = new Browser();
    const statuses: number[] = [];
    for (let i = 0; i < 11; i++) {
      statuses.push(
        (
          await browser.json("/sign-in/email", {
            body: { email: address, password: "wrong password!" },
          })
        ).status
      );
    }
    expect(statuses.slice(0, 10)).not.toContain(429);
    expect(statuses[10]).toBe(429);
  });

  test("the 11th sign-in a minute for one e-mail is 429, whatever the address", async () => {
    const { email: address } = await signedUp();
    const statuses: number[] = [];
    for (let i = 0; i < 11; i++) {
      statuses.push(
        (
          await new Browser().json("/sign-in/email", {
            body: { email: address, password: "wrong password!" },
          })
        ).status
      );
    }
    expect(statuses[10]).toBe(429);
  });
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

describe("no account without a machine", () => {
  test("a machine row that can't be written takes the new user with it", async () => {
    const failing = await Mac.make();
    const doomed = new Mac(
      failing.keys,
      failing.signing,
      failing.noise,
      failing.relay,
      "f".repeat(32)
    );
    await env.DB.exec(
      `CREATE TRIGGER no_device BEFORE INSERT ON device WHEN NEW.mac = '${"f".repeat(32)}' BEGIN SELECT RAISE(ABORT, 'refused'); END;`
    );
    try {
      const browser = new Browser();
      const address = email();
      const challenge = await browser.challenge("/sign-up/email", address);
      const { status } = await browser.json("/sign-up/email", {
        body: { email: address, password: PASSWORD, name: "" },
        headers: {
          "x-zero-machine": await doomed.statement(address, challenge),
        },
      });
      expect(status).not.toBe(200);
      expect(
        (await rows("user")).filter((u) => u.email === address)
      ).toHaveLength(0);
    } finally {
      await env.DB.exec("DROP TRIGGER no_device;");
    }
  });
});

describe("what the limiter counts", () => {
  test("reading the session isn't limited", async () => {
    const { browser } = await signedUp();
    const statuses: number[] = [];
    for (let i = 0; i < 15; i++) {
      statuses.push((await browser.fetch("/get-session")).status);
    }
    expect(statuses).not.toContain(429);
  });

  test("making challenges is", async () => {
    const browser = new Browser();
    const statuses: number[] = [];
    for (let i = 0; i < 11; i++) {
      statuses.push(
        (
          await browser.fetch(
            `/zero/challenge?path=%2Fsign-up%2Femail&email=${email()}`
          )
        ).status
      );
    }
    expect(statuses[10]).toBe(429);
  });
});
