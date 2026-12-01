// What the tests stand in for: a browser (a cookie jar, the console's Origin) and a member Mac (an Ed25519 key that
// signs as zerod will, build-dev/web/accounts-1b.md).

import { SELF } from "cloudflare:test";
import {
  CHANGE,
  DEVICE,
  digest,
  fields,
  message,
  scope,
  toBase64,
} from "../src/sig";

export const ORIGIN = "https://localhost";

export class Browser {
  cookies = new Map<string, string>();
  address = `10.0.${Math.floor(Math.random() * 250)}.${Math.floor(Math.random() * 250)}`;

  async fetch(
    path: string,
    init: {
      method?: string;
      body?: unknown;
      headers?: Record<string, string>;
    } = {}
  ) {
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
    const response = await SELF.fetch(`${ORIGIN}/api/auth${path}`, {
      body: init.body === undefined ? undefined : JSON.stringify(init.body),
      headers,
      method: init.method ?? (init.body === undefined ? "GET" : "POST"),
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

  async json(path: string, init: Parameters<Browser["fetch"]>[1] = {}) {
    const response = await this.fetch(path, init);
    return {
      body: (await response.json().catch(() => null)) as any,
      status: response.status,
    };
  }

  async challenge(path: string, email?: string): Promise<string> {
    const query = new URLSearchParams({ path, ...(email ? { email } : {}) });
    const { status, body } = await this.json(`/zero/challenge?${query}`);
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
    readonly relay = "wss://beta-relay.withzero.dev",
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
  /** Its row's fields in the order a signature on it covers them. */
  get values() {
    return [this.signing, this.noise, this.relay, this.mac];
  }

  async sign(context: string, body: Uint8Array): Promise<string> {
    const signed = message(context, await scope(ORIGIN), body);
    return toBase64(
      new Uint8Array(
        await crypto.subtle.sign(
          { name: "Ed25519" },
          this.keys.privateKey,
          signed
        )
      )
    );
  }

  /** Its statement for its own row, for sign-up: the X-Zero-Machine header. */
  async statement(email: string, challenge: string) {
    const body = fields([
      email.toLowerCase(),
      challenge,
      this.signing,
      this.noise,
      this.relay,
      this.mac,
    ]);
    return JSON.stringify({
      ...this.row,
      challenge,
      signature: await this.sign(DEVICE, body),
    });
  }

  /** Its signature on a change: the X-Zero-Signature header. */
  async change(path: string, challenge: string, values: string[]) {
    const body = fields([path, challenge, await digest(challenge, values)]);
    return JSON.stringify({
      challenge,
      signature: await this.sign(CHANGE, body),
      signer: this.signing,
    });
  }
}

export const PASSWORD = "correct horse battery staple";

let count = 0;
export function email() {
  count += 1;
  return `user${count}-${crypto.randomUUID().slice(0, 8)}@example.com`;
}

/** A browser signed up with a Mac as its first machine. */
export async function signedUp() {
  const browser = new Browser();
  const mac = await Mac.make();
  const address = email();
  const challenge = await browser.challenge("/sign-up/email", address);
  const response = await browser.json("/sign-up/email", {
    body: { email: address, name: "", password: PASSWORD },
    headers: { "x-zero-machine": await mac.statement(address, challenge) },
  });
  if (response.status !== 200) {
    throw new Error(
      `sign-up: ${response.status} ${JSON.stringify(response.body)}`
    );
  }
  return {
    browser,
    email: address,
    mac,
    userId: response.body.user.id as string,
  };
}

/** A change signed by `mac`: the header for `path` over `values`. */
export async function signed(
  browser: Browser,
  mac: Mac,
  path: string,
  values: string[],
  email?: string
) {
  const challenge = await browser.challenge(path, email);
  return { "x-zero-signature": await mac.change(path, challenge, values) };
}
