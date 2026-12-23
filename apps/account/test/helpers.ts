// What the tests stand in for: a browser (a cookie jar, the console's Origin), a Mac (an Ed25519 key that states its
// own row as zerod's accountStatement does), a mailbox (the Worker's recorded mail) and a passkey.

import { env, SELF } from "cloudflare:test";
import { DEVICE, fields, message, scope, toBase64 } from "../src/sig";
import { assertion, passkeyKey, registration } from "./webauthn";

export const ORIGIN = "https://localhost";

type Init = {
  method?: string;
  body?: unknown;
  headers?: Record<string, string>;
};

export class Browser {
  cookies = new Map<string, string>();
  address = `10.${Math.floor(Math.random() * 250)}.${Math.floor(Math.random() * 250)}.${Math.floor(Math.random() * 250)}`;

  /** `path` under /api/auth, or a whole URL on the origin (a link from a mail). */
  async fetch(path: string, init: Init = {}) {
    const headers: Record<string, string> = {
      "cf-connecting-ip": this.address,
      origin: ORIGIN,
      ...init.headers,
    };
    if (this.cookies.size) {
      headers.cookie = [...this.cookies]
        .map(([k, v]) => `${k}=${v}`)
        .join("; ");
    }
    if (init.body !== undefined) {
      headers["content-type"] = "application/json";
    }
    const url = path.startsWith("http") ? path : `${ORIGIN}/api/auth${path}`;
    const response = await SELF.fetch(url, {
      body: init.body === undefined ? undefined : JSON.stringify(init.body),
      headers,
      method: init.method ?? (init.body === undefined ? "GET" : "POST"),
      redirect: "manual",
    });
    for (const line of response.headers.getSetCookie()) {
      const [pair] = line.split(";");
      const at = pair.indexOf("=");
      const value = pair.slice(at + 1);
      if (value) {
        this.cookies.set(pair.slice(0, at), value);
      } else {
        this.cookies.delete(pair.slice(0, at));
      }
    }
    return response;
  }

  async json(path: string, init: Init = {}) {
    const response = await this.fetch(path, init);
    return {
      body: (await response.json().catch(() => null)) as any,
      status: response.status,
    };
  }

  async challenge(path = "/zero/devices/attach"): Promise<string> {
    const { status, body } = await this.json(
      `/zero/challenge?${new URLSearchParams({ path })}`
    );
    if (status !== 200) {
      throw new Error(`challenge: ${status} ${JSON.stringify(body)}`);
    }
    return body.challenge;
  }
}

export class Mac {
  constructor(
    readonly keys: CryptoKeyPair,
    readonly signing: string,
    readonly noise = toBase64(crypto.getRandomValues(new Uint8Array(32))),
    readonly relay = "wss://relay.withzero.dev",
    readonly mac = [...crypto.getRandomValues(new Uint8Array(16))]
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("")
  ) {}

  static async make(): Promise<Mac> {
    const keys = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, [
      "sign",
      "verify",
    ])) as CryptoKeyPair;
    return new Mac(
      keys,
      toBase64(
        new Uint8Array(
          (await crypto.subtle.exportKey("raw", keys.publicKey)) as ArrayBuffer
        )
      )
    );
  }

  get row() {
    return {
      mac: this.mac,
      noise: this.noise,
      relay: this.relay,
      signing: this.signing,
    };
  }

  /** Its statement for its own row: the body of /zero/devices/attach. */
  async statement(email: string, challenge: string) {
    const body = fields([
      email.toLowerCase(),
      challenge,
      this.signing,
      this.noise,
      this.relay,
      this.mac,
    ]);
    const signed = message(DEVICE, await scope(ORIGIN), body);
    const signature = toBase64(
      new Uint8Array(
        await crypto.subtle.sign(
          { name: "Ed25519" },
          this.keys.privateKey,
          signed
        )
      )
    );
    return { ...this.row, challenge, signature };
  }
}

export const PASSWORD = "correct horse battery staple";
export const NEW = "a brand new password here";

let count = 0;
export function email() {
  count += 1;
  return `user${count}-${crypto.randomUUID().slice(0, 8)}@example.com`;
}

export type Mail = { to: string; subject: string; text: string };

/** The mail the Worker recorded for `to` (MAIL = "record"), oldest first. Mail goes out in waitUntil: a few tries. */
export async function mails(to: string, least = 0): Promise<Mail[]> {
  for (let i = 0; i < 20; i++) {
    const response = await SELF.fetch(`${ORIGIN}/api/test/mail`);
    const all = (await response.json()) as Mail[];
    const found = all.filter((m) => m.to === to.toLowerCase());
    if (found.length >= least) {
      return found;
    }
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  return mails(to, 0);
}

/** The newest mail to `to` whose subject has `subject`. */
export async function mail(to: string, subject: string): Promise<Mail> {
  for (let i = 0; i < 20; i++) {
    const found = (await mails(to)).filter((m) => m.subject.includes(subject));
    if (found.length) {
      return found[found.length - 1];
    }
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  throw new Error(`no mail "${subject}" to ${to}`);
}

export const link = (text: string) =>
  (text.match(/https?:\/\/\S+/u) ?? [""])[0];

/** Opens the newest confirm link mailed to `address` as the page does: the token from its fragment, then the API. */
export async function verify(
  browser: Browser,
  address: string,
  subject = "Confirm your e-mail",
  password: string | null = PASSWORD
) {
  const token = link((await mail(address, subject)).text).split("#verify=")[1];
  return browser.fetch(`/verify-email?token=${token}`, {
    headers: password === null ? {} : { "x-zero-password": password },
  });
}

/** Signs up with `address` and follows the verify link: the browser is then signed in (method "email"). */
export async function signedUp(address = email()) {
  const browser = new Browser();
  const { status, body } = await browser.json("/sign-up/email", {
    body: { email: address, name: "", password: PASSWORD },
  });
  if (status !== 200) {
    throw new Error(`sign-up: ${status} ${JSON.stringify(body)}`);
  }
  const response = await verify(browser, address);
  if (response.status >= 400) {
    throw new Error(`verify: ${response.status} ${await response.text()}`);
  }
  const user = await env.DB.prepare(`select id from "user" where email = ?`)
    .bind(address)
    .first<{ id: string }>();
  return { browser, email: address, userId: user?.id as string };
}

/** A fresh password sign-in in a new browser. */
export async function signedIn(address: string, password = PASSWORD) {
  const browser = new Browser();
  const { status, body } = await browser.json("/sign-in/email", {
    body: { email: address, password },
  });
  if (status !== 200) {
    throw new Error(`sign-in: ${status} ${JSON.stringify(body)}`);
  }
  return browser;
}

/** Makes every session of `userId` older than the fresh-sign-in window. */
export async function age(userId: string) {
  await env.DB.prepare(
    `update "session" set "createdAt" = ? where "userId" = ?`
  )
    .bind(new Date(Date.now() - 11 * 60 * 1000).toISOString(), userId)
    .run();
}

/** Adds a passkey with `browser`'s session: its credential id (`id`, to sign in), its row id (`row`, to remove it) and
 *  the registration's body (the first carries the backup code). */
export async function addPasskey(browser: Browser) {
  const key = await passkeyKey();
  const options = await browser.json("/passkey/generate-register-options");
  if (options.status !== 200) {
    return { body: options.body, id: "", key, row: "", status: options.status };
  }
  const response = await registration(options.body, key);
  const { status, body } = await browser.json("/passkey/verify-registration", {
    body: { response },
  });
  return { body, id: response.id, key, row: String(body?.id ?? ""), status };
}

/** A passkey sign-in in a new browser, its answer as given; `extensions` stands for the page's clientExtensionResults. */
export async function passkeyIn(
  key: CryptoKeyPair,
  id: string,
  extensions: Record<string, unknown> = {}
) {
  const browser = new Browser();
  const options = await browser.json("/passkey/generate-authenticate-options");
  const response = {
    ...(await assertion(options.body, key, id)),
    clientExtensionResults: extensions,
  };
  return {
    browser,
    ...(await browser.json("/passkey/verify-authentication", {
      body: { response },
    })),
  };
}

/** A passkey sign-in in a new browser. */
export async function passkeySignIn(key: CryptoKeyPair, id: string) {
  const { browser, status, body } = await passkeyIn(key, id);
  if (status !== 200) {
    throw new Error(`passkey sign-in: ${status} ${JSON.stringify(body)}`);
  }
  return browser;
}

/** A backup-code sign-in in a new browser. */
export async function backupSignIn(address: string, code: string) {
  const browser = new Browser();
  const response = await browser.json("/zero/backup/sign-in", {
    body: { code, email: address },
  });
  return { browser, ...response };
}

/**
 * The limiter counts by the clock's minute (a window starts on the minute, as the Workers one's does here), so tries
 * that fall either side of a minute's start are counted apart, and the last of them isn't refused. `tries` is run
 * again, whole and on new keys of its own, until all of it fell in one window: once more at the most, as its few
 * requests take far less than a minute.
 */
export async function inOneWindow<T>(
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
