import { expect, type Page, test } from "@playwright/test";

// The Zero account (slice 1c), run by e2e/account.sh: the console's build under its CSP, the real account server
// (apps/account under wrangler dev, a fresh local D1) at /api, the mock as the paired Mac that signs, and Chromium's
// virtual authenticator for passkeys. Serial: one account, made, used and signed into again.
const code = process.env.ZERO_CODE ?? "483920";
const email = `check-${Date.now()}@example.com`;
const password = "a password for the checks";

test.describe.configure({ mode: "serial" });
let page: Page;
// The Mac's first answer to accountSecretKey, refused once while this is set (a zero-beta that couldn't keep it).
let refuseKeep = false;
// The user's answer on the Mac to its oldest open Allow (the mock's accountAllow, sent beside the page's own asks).
let toMac: (frame: string) => void = () => {};
const answers = new Map<string, (r: { ok: boolean }) => void>();
let asked = 0;
async function onMac(answer: "allow" | "refuse" | "expire") {
  await expect(async () => {
    const id = `check-allow-${++asked}`;
    const r = await new Promise<{ ok: boolean }>((done) => (answers.set(id, done), toMac(JSON.stringify({ id, op: "accountAllow", answer }))));
    expect(r.ok, "an Allow open on the Mac").toBe(true);
  }).toPass({ timeout: 5000 });
}
const parse = (frame: string | Buffer) => {
  try {
    return JSON.parse(String(frame));
  } catch {
    return null;
  }
};
test.beforeAll(async ({ browser }) => {
  page = await browser.newPage();
  await page.routeWebSocket("**/ws", (ws) => {
    const mac = ws.connectToServer();
    toMac = (frame) => mac.send(frame);
    mac.onMessage((frame) => {
      const reply = parse(frame);
      const answered = typeof reply?.id === "string" && answers.get(reply.id);
      if (answered) return answered(reply);
      ws.send(frame);
    });
    ws.onMessage((frame) => {
      const ask = parse(frame);
      if (refuseKeep && ask?.op === "accountSecretKey") {
        refuseKeep = false;
        return ws.send(JSON.stringify({ id: ask.id, ok: false, error: "zero-beta couldn't keep it" }));
      }
      mac.send(frame);
    });
  });
  await page.addInitScript(() => {
    (window as any).__csp = [];
    document.addEventListener("securitypolicyviolation", (e) => (window as any).__csp.push(`${e.violatedDirective} ${e.blockedURI}`));
  });
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: { protocol: "ctap2", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true },
  });
  await page.goto("/");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(page.getByRole("navigation", { name: "Tasks" }).or(page.getByRole("link", { name: "Tasks" })).first()).toBeVisible();
});
test.afterAll(async () => {
  expect(await page.evaluate(() => (window as any).__csp)).toEqual([]);
});

// Once Skullet has dropped its inert copy of the sample, which carries the same labels.
const account = () => page.getByRole("main").and(page.locator(":not(:has([inert]))"));

// Each state in light, dark and phone, for Web UI design's review (the dev mock has no account server to reach them).
const dir = process.env.SHOTS ?? "../build-dev/web/shots-account";
async function shots(name: string) {
  for (const [look, scheme, size] of [["light", "light", [1280, 800]], ["dark", "dark", [1280, 800]], ["phone", "light", [393, 852]]] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.setViewportSize({ width: size[0], height: size[1] });
    await page.screenshot({ animations: "disabled", path: `${dir}/account-${name}-${look}.png` });
  }
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize({ width: 1280, height: 800 });
}

test("New task points to sign-up; Settings lists the page", async () => {
  await page.goto("/new");
  await expect(page.getByRole("link", { name: "Sign up" })).toBeVisible();
  await shots("new-task-card");
  await page.getByRole("link", { name: "Sign up" }).click();
  await expect(page).toHaveURL(/\/settings\/account$/);
  await expect(page.getByRole("navigation", { name: "Settings" }).getByRole("link", { name: "Zero account" })).toBeVisible();
});

test("sign up: this Mac signs it, the Secret Key shows once with its kit", async () => {
  const signUps: string[] = [];
  page.on("request", (r) => r.url().endsWith("/api/auth/sign-up/email") && signUps.push(r.url()));
  await expect(account().getByLabel("E-mail")).toBeVisible();
  await shots("signed-out-up");
  await account().getByLabel("E-mail").fill(email);
  await account().getByLabel("Password").fill(password);
  // The Mac refuses to keep the key once: the account exists, so a retry keeps the same key and signs up no more.
  refuseKeep = true;
  await account().getByRole("button", { name: "Sign up" }).click();
  await expect(account().getByRole("alert")).toHaveText("zero-beta couldn't keep it");
  await account().getByRole("button", { name: "Sign up" }).click();
  const shown = account().getByLabel("Secret Key");
  await expect(shown).toHaveText(/^Z1-[2-9A-HJ-NP-TV-Z]{6}(-[2-9A-HJ-NP-TV-Z]{5}){4}$/);
  const key = (await shown.textContent())!;
  expect(signUps).toHaveLength(1);
  await shots("secret-key");
  await expect(account().getByText(/This page's code can read your Secret Key/)).toContainText(/build [0-9a-f]{7,}/);

  // Nothing to type back: "I kept it" waits until the kit is saved (or printed, or the key copied).
  await expect(account().getByRole("button", { name: "I kept it" })).toBeDisabled();
  // The kit is made here: a file with the key and the e-mail, never a request.
  const [download] = await Promise.all([page.waitForEvent("download"), account().getByRole("button", { name: "Save Emergency Kit" }).click()]);
  const kit = await (await download.createReadStream()).toArray().then((parts) => Buffer.concat(parts).toString());
  expect(kit).toContain(`Secret Key: ${key}`);
  expect(kit).toContain(`Account: ${email}`);
  // Printed, the kit is all there is.
  await page.emulateMedia({ media: "print" });
  await expect(page.locator("#emergency-kit")).toBeVisible();
  await expect(account()).toBeHidden();
  await page.emulateMedia({ media: "screen" });

  await account().getByRole("button", { name: "I kept it" }).click();
  await expect(account().getByLabel("Secret Key")).toHaveCount(0);
});

test("then a passkey, signed in by this Mac", async () => {
  await expect(account().getByRole("button", { name: "Add passkey or security key" })).toBeVisible();
  await shots("passkey-offer");
  // A sign-up left open past 10 minutes: the same "Confirm it's you" as signed in (the server's answer, once).
  await page.route("**/api/auth/passkey/generate-register-options", (route) => route.fulfill({ status: 403, json: { code: "SESSION_NOT_FRESH", message: "Session is not fresh" } }), { times: 1 });
  await account().getByRole("button", { name: "Add passkey or security key" }).click();
  const again = page.getByRole("dialog", { name: "Confirm it's you" });
  await expect(account().getByRole("alert")).toHaveCount(0);
  await again.getByLabel("Password").fill(password);
  await again.getByRole("button", { name: "Continue" }).click();
  await expect(again).toHaveCount(0);
  await expect(account().getByRole("list", { name: "Account" })).toContainText(email);
  await expect(account().getByRole("list", { name: "Machines" }).getByRole("listitem")).toHaveCount(1);
  await expect(account().getByRole("list", { name: "Passkeys and security keys" }).getByRole("listitem")).toHaveCount(1);
  await shots("signed-in-keys");
});

test("sign out, then in with the password, then with the passkey", async () => {
  await account().getByRole("button", { name: "Sign out" }).click();
  await account().getByRole("button", { name: "I have an account" }).click();
  await shots("signed-out-in");
  await account().getByLabel("E-mail").fill(email);
  await account().getByLabel("Password").fill("not the password at all");
  await account().getByRole("button", { name: "Sign in" }).click();
  await expect(account().getByRole("alert")).toHaveText("That e-mail and password don't match an account.");
  await account().getByLabel("Password").fill(password);
  await account().getByRole("button", { name: "Sign in" }).click();
  await expect(account().getByRole("list", { name: "Account" })).toContainText(email);

  await account().getByRole("button", { name: "Sign out" }).click();
  await account().getByRole("button", { name: "I have an account" }).click();
  await account().getByRole("button", { name: "Use a passkey" }).click();
  await expect(account().getByRole("list", { name: "Account" })).toContainText(email);
});

test("a new Secret Key: the Mac must allow it, and it can't be dropped", async () => {
  await account().getByRole("button", { name: "New Secret Key…" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Make new key" }).click();
  const line = account().getByRole("status");
  await expect(line).toHaveText(/Allow this in Zero on the Mac itself\./);
  // The Mac may still keep it after the page lets go, so the page doesn't.
  await expect(line.getByRole("button", { name: "Cancel" })).toHaveCount(0);
  // Nor does another step the Mac signs take its place meanwhile.
  await expect(account().getByRole("button", { name: "Remove" })).toBeDisabled();
  await shots("new-key-waiting");
  await onMac("allow");
  const shown = account().getByLabel("Secret Key");
  await expect(shown).toHaveText(/^Z1-/);
  // Kept once copied (to a password manager, say), as once saved or printed.
  await expect(account().getByRole("button", { name: "I kept it" })).toBeDisabled();
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await account().getByRole("button", { name: "Copy" }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(await shown.textContent());
  await account().getByRole("button", { name: "I kept it" }).click();
  await expect(account().getByRole("list", { name: "Account" })).toContainText(email);
});

// One account per Mac: zero-beta asks before it signs for another, and the account server keeps one account per Mac.
// Through the relay, removing a way in waits for the user's Allow on the Mac (zero-beta's job 18): refused, run out,
// dropped here (the Mac's Allow then changes nothing), and at last allowed.
test("remove the passkey: it waits for the Mac's Allow", async () => {
  const keys = account().getByRole("list", { name: "Passkeys and security keys" });
  const line = account().getByRole("status");
  const removals: string[] = [];
  page.on("request", (r) => r.url().endsWith("/api/auth/passkey/delete-passkey") && removals.push(r.method()));
  await account().getByRole("button", { name: "Remove" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove" }).click();
  await expect(line).toHaveText(/Allow this in Zero on the Mac itself\./);
  await shots("allow-waiting");
  await onMac("refuse");
  await expect(line).toHaveText(/It wasn't allowed on the Mac\./);
  await shots("allow-refused");
  await line.getByRole("button", { name: "Try again" }).click();
  await expect(line).toHaveText(/Allow this in Zero on the Mac itself\./);
  await onMac("expire");
  await expect(line).toHaveText(/No one allowed it on the Mac within 5 minutes\./);
  await line.getByRole("button", { name: "Try again" }).click();
  await line.getByRole("button", { name: "Cancel" }).click();
  await onMac("allow");
  await expect(line).toHaveCount(0);
  await expect(keys.getByRole("listitem")).toHaveCount(1);

  await account().getByRole("button", { name: "Remove" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove" }).click();
  await onMac("allow");
  await expect(keys).toContainText("None yet");
  // Only the allowed one reached the server: the one dropped here stopped at the Mac's answer.
  expect(removals).toEqual(["POST"]);
  await shots("signed-in-no-keys");
});

// The account server takes a new passkey only from a sign-in under 10 minutes old (its freshAge): the page asks for the
// password again, then adds the passkey, instead of leaving the server's words on the page.
test("a passkey from an old sign-in: the page asks who it is, then adds it", async () => {
  const keys = account().getByRole("list", { name: "Passkeys and security keys" });
  // The server's own answer to an old sign-in, once: ten minutes can't pass in a test.
  await page.route("**/api/auth/passkey/generate-register-options", (route) => route.fulfill({ status: 403, json: { code: "SESSION_NOT_FRESH", message: "Session is not fresh" } }), { times: 1 });
  await account().getByRole("button", { name: "Add…" }).click();
  const again = page.getByRole("dialog", { name: "Confirm it's you" });
  await expect(again).toContainText("Confirm it's you");
  await expect(account().getByRole("alert")).toHaveCount(0);
  await shots("confirm-again");
  await again.getByLabel("Password").fill("not the password");
  await again.getByRole("button", { name: "Continue" }).click();
  await expect(again.getByRole("alert")).toHaveText("That e-mail and password don't match an account.");
  await again.getByLabel("Password").fill(password);
  await again.getByRole("button", { name: "Continue" }).click();
  await expect(again).toHaveCount(0);
  await expect(keys.getByRole("listitem")).toHaveCount(1);
  await expect(keys).not.toContainText("None yet");
});

// While the browser or a password manager asks in its own window, Zero's dialog says what goes on; Cancel stops the ask.
test("adding a passkey shows Zero's own dialog; Cancel there adds none", async () => {
  const keys = account().getByRole("list", { name: "Passkeys and security keys" });
  // Held at the first step, as a password manager's window holds the browser's ask.
  let release = () => {};
  await page.route("**/api/auth/passkey/generate-register-options", async (route) => (await new Promise<void>((r) => (release = r)), route.continue()), { times: 1 });
  await account().getByRole("button", { name: "Add…" }).click();
  const adding = page.getByRole("dialog", { name: "Adding a passkey" });
  await expect(adding).toContainText("Finish in your browser or your password manager.");
  await shots("adding-passkey");
  await adding.getByRole("button", { name: "Cancel" }).click();
  await expect(adding).toHaveCount(0);
  release();
  await expect(account().getByRole("alert")).toHaveCount(0);
  await expect(keys.getByRole("listitem")).toHaveCount(1);
});

test("sign-up on a Mac in another account says so, refused on the Mac or by the server", async () => {
  const other = `other-${email}`;
  await account().getByRole("button", { name: "Sign out" }).click();
  await account().getByLabel("E-mail").fill(other);
  await account().getByLabel("Password").fill(password);
  // Dropped here, the form is the user's again; the Mac's answer then changes nothing.
  await account().getByRole("button", { name: "Sign up" }).click();
  await account().getByRole("status").getByRole("button", { name: "Cancel" }).click();
  await expect(account().getByRole("button", { name: "Sign up" })).toBeEnabled();
  await onMac("allow");
  await account().getByRole("button", { name: "Sign up" }).click();
  await expect(account().getByRole("status")).toHaveText(/Allow this in Zero on the Mac itself\./);
  await onMac("refuse");
  await expect(account().getByRole("alert")).toHaveText("This Mac is in another Zero account. Sign in to that account instead.");
  // The way out is the other account: the form is for signing in now.
  await expect(account().getByRole("button", { name: "Use a passkey" })).toBeVisible();
  await shots("other-account");

  // Allowed on the Mac, the server still keeps one account per Mac, and the Mac's Secret Key stays as it was.
  await account().getByRole("button", { name: "Make an account" }).click();
  await account().getByLabel("E-mail").fill(other);
  await account().getByLabel("Password").fill(password);
  await account().getByRole("button", { name: "Sign up" }).click();
  await onMac("allow");
  await expect(account().getByRole("alert")).toHaveText("This Mac is in another Zero account. Sign in to that account instead.");
  await expect(account().getByLabel("Secret Key")).toHaveCount(0);
});

test("a page without an account server shows none of it", async ({ browser }) => {
  const other = await browser.newPage();
  // As zero-beta's own page answers /api/auth/ok: with its HTML.
  await other.route("**/api/auth/**", (route) => route.fulfill({ status: 200, contentType: "text/html", body: "<!doctype html>" }));
  await other.goto("/");
  await other.getByLabel("Pairing code").fill(code);
  await other.getByRole("button", { name: "Pair" }).click();
  await expect(other.getByRole("navigation", { name: "Tasks" }).or(other.getByRole("link", { name: "Tasks" })).first()).toBeVisible();
  await other.goto("/settings/agents");
  await expect(other.getByRole("navigation", { name: "Settings" }).getByRole("link", { name: "Agents" })).toBeVisible();
  await expect(other.getByRole("link", { name: "Zero account" })).toHaveCount(0);
  await other.goto("/new");
  await expect(other.getByRole("link", { name: "Sign up" })).toHaveCount(0);
  await other.close();
});
