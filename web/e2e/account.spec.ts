import { expect, type Page, test } from "@playwright/test";
import { inTurn } from "../src/lib/in-turn";
import { must } from "../src/lib/must";

const HTTPS = /https?:\/\/\S+/u;
const SETTINGS_ACCOUNT = /\/settings\/account$/u;
const ACCOUNT_VERIFY = /\/account#verify=/u;
const SECRET_KEY =
  /^Z1-[2-9A-HJ-NP-TV-Z]{6}(?<group>-[2-9A-HJ-NP-TV-Z]{5}){4}$/u;
const THIS_PAGE_S_CODE = /This page's code can read your Secret Key/u;
const BACKUP_CODE =
  /^ZB-[2-9A-HJ-NP-TV-Z]{6}(?<group>-[2-9A-HJ-NP-TV-Z]{5}){4}$/u;
const ZB_ID = /^ZB-/u;
const ALLOW_THIS_IN_ZERO = /Allow this in Zero on the machine itself\./u;
const IT_WASNT_ALLOWED = /It wasn't allowed on the machine\./u;
const Z1_ID = /^Z1-/u;
const ZERO_ACCOUNT_NOT_SIGNED = /Zero account|Not signed in/u;

// The Zero account (accounts-plan.md, section 0), run by e2e/account.sh: the console's build under its CSP, the real
// account server (apps/account under wrangler dev, a fresh local D1, its mail recorded at /api/test/mail) at /api, the
// mock as the paired Mac, and Chromium's virtual authenticator for passkeys. Serial: one account, made, used and signed
// into again, and a second one for a reset and another account's attach.
const code = process.env.ZERO_CODE ?? "483920";
const email = `check-${Date.now()}@example.com`;
const other = `other-${email}`;
const password = "a password for the checks";
const newPassword = "a new password for the checks";
// The backup code last shown: the way in without a passkey.
let backupCode = "";

test.describe.configure({ mode: "serial" });
let page: Page;
// The Mac's first answer to accountSecretKey, refused once while this is set (a zerod that couldn't keep it).
let refuseKeep = false;
// The user's answer on the Mac to its oldest open Allow (the mock's accountAllow, sent beside the page's own asks).
let toMac: (frame: string) => void = () => undefined;
const answers = new Map<string, (r: { ok: boolean }) => void>();
let asked = 0;
async function onMac(answer: "allow" | "refuse" | "expire") {
  await expect(async () => {
    asked += 1;
    const id = `check-allow-${asked}`;
    const r = await new Promise<{ ok: boolean }>((done) => {
      answers.set(id, done);
      return toMac(JSON.stringify({ id, op: "accountAllow", answer }));
    });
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
      if (answered) {
        return answered(reply);
      }
      ws.send(frame);
    });
    ws.onMessage((frame) => {
      const ask = parse(frame);
      if (refuseKeep && ask?.op === "accountSecretKey") {
        refuseKeep = false;
        return ws.send(
          JSON.stringify({
            id: ask.id,
            ok: false,
            error: "Zero couldn't keep it",
          })
        );
      }
      mac.send(frame);
    });
  });
  await page.addInitScript(() => {
    (window as any).__csp = [];
    document.addEventListener("securitypolicyviolation", (e) =>
      (window as any).__csp.push(`${e.violatedDirective} ${e.blockedURI}`)
    );
  });
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: {
      protocol: "ctap2",
      transport: "internal",
      hasResidentKey: true,
      hasUserVerification: true,
      isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  });
  await page.goto("/");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(
    page
      .getByRole("navigation", { name: "Tasks" })
      .or(page.getByRole("link", { name: "Tasks" }))
      .first()
  ).toBeVisible();
});
test.afterAll(async () => {
  expect(await page.evaluate(() => (window as any).__csp)).toEqual([]);
});

// The newest mail to `to` whose subject has `subject` (the account server's record, e2e only), and its one link.
async function mailTo(
  to: string,
  subject: string
): Promise<{ subject: string; text: string; link: string }> {
  let found: { subject: string; text: string } | undefined;
  await expect(async () => {
    const all = (await (await page.request.get("/api/test/mail")).json()) as {
      to: string;
      subject: string;
      text: string;
    }[];
    found = all
      .filter((m) => m.to === to && m.subject.includes(subject))
      .at(-1);
    expect(found, `a mail "${subject}" to ${to}`).toBeTruthy();
  }).toPass({ timeout: 5000 });
  const mail = must(found, `A mail "${subject}" to ${to}`);
  return { ...mail, link: mail.text.match(HTTPS)?.[0] ?? "" };
}

// Once Skullet has dropped its inert copy of the sample, which carries the same labels.
const account = () =>
  page.getByRole("main").and(page.locator(":not(:has([inert]))"));

// Each state in light, dark and phone, for Web UI design's review (the dev mock has no account server to reach them).
const dir = process.env.SHOTS ?? "../build-dev/web/shots-account";
async function shots(name: string) {
  // One page: each look set, then taken, before the next.
  await inTurn(
    [
      ["light", "light", [1280, 800]],
      ["dark", "dark", [1280, 800]],
      ["phone", "light", [393, 852]],
    ] as const,
    async ([look, scheme, size]) => {
      await page.emulateMedia({ colorScheme: scheme });
      await page.setViewportSize({ width: size[0], height: size[1] });
      await page.screenshot({
        animations: "disabled",
        path: `${dir}/account-${name}-${look}.png`,
      });
    }
  );
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize({ width: 1280, height: 800 });
}

test("New task points to sign-up; Settings lists the page", async () => {
  await page.goto("/new");
  await expect(page.getByRole("link", { name: "Sign up" })).toBeVisible();
  await shots("new-task-card");
  await page.getByRole("link", { name: "Sign up" }).click();
  await expect(page).toHaveURL(SETTINGS_ACCOUNT);
  await expect(
    page
      .getByRole("navigation", { name: "Settings" })
      .getByRole("link", { name: "Not signed in" })
  ).toBeVisible();
});

// Sign-up needs no Mac: the e-mail first, confirmed with the sign-up's password from the mail's link.
test("sign up with an e-mail: check your mail, then confirm with the password", async () => {
  await account().getByRole("button", { name: "Make an account" }).click();
  await expect(account().getByLabel("E-mail")).toBeVisible();
  await shots("signed-out-up");
  await account().getByLabel("E-mail").fill(email);
  await account().getByLabel("Password").fill(password);
  await account().getByRole("button", { name: "Sign up" }).click();
  await expect(
    account().getByRole("heading", { name: "Check your e-mail" })
  ).toBeVisible();
  await shots("check-mail");
  const mail = await mailTo(email, "Confirm your e-mail");
  expect(mail.text).toContain("If you didn't sign up, ignore this e-mail");
  // The link opens the page on its own (any browser, paired or not); the token stays in the fragment.
  expect(mail.link).toMatch(ACCOUNT_VERIFY);
  await page.goto(mail.link);
  await expect(
    page.getByRole("heading", { name: "Confirm your e-mail" })
  ).toBeVisible();
  expect(page.url()).not.toContain("verify=");
  await shots("confirm-email");
  await page.getByLabel("Password").fill("not the sign-up password");
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect(page.getByRole("alert")).toHaveText(
    "That isn't the password you signed up with."
  );
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect(
    page.getByRole("list", { name: "Account", exact: true })
  ).toContainText(email);
});

test("this Mac attaches after sign-in: the first makes the Secret Key, shown once with its kit", async () => {
  const attaches: string[] = [];
  page.on(
    "request",
    (r) =>
      r.url().endsWith("/api/auth/zero/devices/attach") &&
      attaches.push(r.url())
  );
  await page.goto("/settings/account");
  const add = account().getByRole("button", { name: "Add to account" });
  await expect(add).toBeVisible();
  await shots("attach-offer");
  // The Mac refuses to keep the key once: the Mac is attached, so a retry keeps the same key and attaches no more.
  refuseKeep = true;
  await add.click();
  await expect(account().getByRole("alert")).toHaveText(
    "Zero couldn't keep it"
  );
  await add.click();
  const shown = account().getByLabel("Secret Key");
  await expect(shown).toHaveText(SECRET_KEY);
  const key = must(await shown.textContent(), "The Secret Key shown");
  expect(attaches).toHaveLength(1);
  await shots("secret-key");
  // No line about the page reading the key (the user, 2026-12-04).
  await expect(account().getByText(THIS_PAGE_S_CODE)).toHaveCount(0);
  // Nothing to type back: "I kept it" waits until the kit is saved (or printed, or the key copied).
  await expect(
    account().getByRole("button", { name: "I kept it" })
  ).toBeDisabled();
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    account().getByRole("button", { name: "Save Emergency Kit" }).click(),
  ]);
  const kit = await (await download.createReadStream())
    .toArray()
    .then((parts) => Buffer.concat(parts).toString());
  expect(kit).toContain(`Secret Key: ${key}`);
  expect(kit).toContain(`Account: ${email}`);
  await page.emulateMedia({ media: "print" });
  await expect(page.locator("#emergency-kit")).toBeVisible();
  await expect(account()).toBeHidden();
  await page.emulateMedia({ media: "screen" });
  await account().getByRole("button", { name: "I kept it" }).click();
  await expect(account().getByLabel("Secret Key")).toHaveCount(0);
});

test("then a passkey; the first shows the backup code once", async () => {
  await expect(
    account().getByRole("button", { name: "Add passkey or security key" })
  ).toBeVisible();
  await shots("passkey-offer");
  await account()
    .getByRole("button", { name: "Add passkey or security key" })
    .click();
  const shown = account().getByLabel("Backup code");
  await expect(shown).toHaveText(BACKUP_CODE);
  backupCode = must(await shown.textContent(), "The backup code shown");
  await shots("backup-code");
  await expect(
    account().getByRole("button", { name: "I kept it" })
  ).toBeDisabled();
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await account().getByRole("button", { name: "Copy" }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
    backupCode
  );
  await account().getByRole("button", { name: "I kept it" }).click();
  await expect(
    account().getByRole("list", { name: "Account", exact: true })
  ).toContainText(email);
  await expect(
    account().getByRole("list", { name: "Account", exact: true })
  ).toContainText("Backup code");
  await expect(
    account().getByRole("list", { name: "Machines" }).getByRole("listitem")
  ).toHaveCount(1);
  await expect(account().getByRole("list", { name: "Machines" })).toContainText(
    "This machine"
  );
  await expect(
    account()
      .getByRole("list", { name: "Passkeys and security keys" })
      .getByRole("listitem")
  ).toHaveCount(1);
  await shots("signed-in-keys");
  await mailTo(email, "A passkey was added");
  await mailTo(email, "A machine was added");
});

test("sign out, then in with the password, then with the passkey", async () => {
  await account().getByRole("button", { name: "Sign out" }).click();
  await account().getByRole("button", { name: "Can't use a passkey?" }).click();
  await shots("signed-out-in");
  await account().getByLabel("E-mail").fill(email);
  await account().getByLabel("Password").fill("not the password at all");
  await account().getByRole("button", { name: "Sign in" }).click();
  await expect(account().getByRole("alert")).toHaveText(
    "That e-mail and password don't match an account."
  );
  await account().getByLabel("Password").fill(password);
  await account().getByRole("button", { name: "Sign in" }).click();
  await expect(
    account().getByRole("list", { name: "Account", exact: true })
  ).toContainText(email);

  await account().getByRole("button", { name: "Sign out" }).click();
  await account()
    .getByRole("button", { name: "Sign in with a passkey" })
    .click();
  await expect(
    account().getByRole("list", { name: "Account", exact: true })
  ).toContainText(email);
});

// With a passkey on the account, a password sign-in makes no strong change: the page asks for the passkey.
test("a strong change after a password sign-in asks for the passkey, then makes it", async () => {
  await account().getByRole("button", { name: "Sign out" }).click();
  await account().getByRole("button", { name: "Can't use a passkey?" }).click();
  await account().getByLabel("E-mail").fill(email);
  await account().getByLabel("Password").fill(password);
  await account().getByRole("button", { name: "Sign in" }).click();
  await account().getByRole("button", { name: "New backup code" }).click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Make new code" })
    .click();
  const again = page.getByRole("dialog", { name: "Confirm it's you" });
  await expect(again).toContainText(
    "Your account has a passkey: confirm with it."
  );
  await expect(again.getByLabel("Password")).toHaveCount(0);
  await shots("confirm-strong");
  await again.getByRole("button", { name: "Use a passkey" }).click();
  const shown = account().getByLabel("Backup code");
  await expect(shown).toHaveText(ZB_ID);
  expect(await shown.textContent()).not.toBe(backupCode);
  backupCode = must(await shown.textContent(), "The backup code shown");
  await account().getByRole("button", { name: "Copy" }).click();
  await account().getByRole("button", { name: "I kept it" }).click();
  await expect(
    account().getByRole("list", { name: "Account", exact: true })
  ).toContainText(email);
});

test("a new Secret Key: the Mac must allow it, and it can't be dropped", async () => {
  await account().getByRole("button", { name: "New Secret Key" }).click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Make new key" })
    .click();
  const line = account().getByRole("status");
  await expect(line).toHaveText(ALLOW_THIS_IN_ZERO);
  // The Mac may still keep it after the page lets go, so the page doesn't.
  await expect(line.getByRole("button", { name: "Cancel" })).toHaveCount(0);
  await shots("new-key-waiting");
  await onMac("refuse");
  await expect(line).toHaveText(IT_WASNT_ALLOWED);
  await shots("allow-refused");
  await line.getByRole("button", { name: "Try again" }).click();
  await onMac("allow");
  const shown = account().getByLabel("Secret Key");
  await expect(shown).toHaveText(Z1_ID);
  await account().getByRole("button", { name: "Copy" }).click();
  await account().getByRole("button", { name: "I kept it" }).click();
  await expect(
    account().getByRole("list", { name: "Account", exact: true })
  ).toContainText(email);
});

// No Allow on the Mac for a sign-in method any more: the website asks for a fresh, strong sign-in instead.
test("remove the passkey: no Mac in it", async () => {
  const keys = account().getByRole("list", {
    name: "Passkeys and security keys",
  });
  const removals: string[] = [];
  page.on(
    "request",
    (r) =>
      r.url().endsWith("/api/auth/passkey/delete-passkey") &&
      removals.push(r.method())
  );
  await account().getByRole("button", { name: "Remove" }).click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Remove" })
    .click();
  await expect(keys).toContainText("None yet");
  expect(removals).toEqual(["POST"]);
  await shots("signed-in-no-keys");
  await mailTo(email, "A passkey was removed");
});

// The account server takes a sensitive change only from a sign-in under 10 minutes old: the page asks for the password
// again, then makes it, instead of leaving the server's words on the page.
test("a passkey from an old sign-in: the page asks who it is, then adds it", async () => {
  const keys = account().getByRole("list", {
    name: "Passkeys and security keys",
  });
  // The server's own answer to an old sign-in (the gate's words), once: ten minutes can't pass in a test.
  await page.route(
    "**/api/auth/passkey/generate-register-options",
    (route) =>
      route.fulfill({
        status: 403,
        json: {
          code: "SESSION_NOT_FRESH",
          message: "Sign in again to do this.",
        },
      }),
    { times: 1 }
  );
  await account().getByRole("button", { name: "Add" }).click();
  const again = page.getByRole("dialog", { name: "Confirm it's you" });
  await expect(again).toContainText("You signed in more than 10 minutes ago.");
  await expect(account().getByRole("alert")).toHaveCount(0);
  await shots("confirm-again");
  await again.getByLabel("Password").fill("not the password");
  await again.getByRole("button", { name: "Continue" }).click();
  await expect(again.getByRole("alert")).toHaveText(
    "That e-mail and password don't match an account."
  );
  await again.getByLabel("Password").fill(password);
  await again.getByRole("button", { name: "Continue" }).click();
  await expect(again).toHaveCount(0);
  await expect(keys.getByRole("listitem")).toHaveCount(1);
  await expect(keys).not.toContainText("None yet");
});

// While the browser or a password manager asks in its own window, Zero's dialog says what goes on; Cancel stops the ask.
test("adding a passkey shows Zero's own dialog; Cancel there adds none", async () => {
  const keys = account().getByRole("list", {
    name: "Passkeys and security keys",
  });
  let release: () => void = () => undefined;
  await page.route(
    "**/api/auth/passkey/generate-register-options",
    async (route) => {
      await new Promise<void>((r) => {
        release = r;
        return release;
      });
      return route.continue();
    },
    { times: 1 }
  );
  await account().getByRole("button", { name: "Add" }).click();
  const adding = page.getByRole("dialog", { name: "Adding a passkey" });
  await expect(adding).toContainText(
    "Finish in your browser or your password manager."
  );
  await shots("adding-passkey");
  await adding.getByRole("button", { name: "Cancel" }).click();
  await expect(adding).toHaveCount(0);
  release();
  await expect(account().getByRole("alert")).toHaveCount(0);
  await expect(keys.getByRole("listitem")).toHaveCount(1);
});

test("the backup code signs in once and shows the next", async () => {
  await account().getByRole("button", { name: "Sign out" }).click();
  await account().getByRole("button", { name: "Can't use a passkey?" }).click();
  await account().getByRole("button", { name: "Use a backup code" }).click();
  await shots("backup-sign-in");
  await account().getByLabel("E-mail").fill(email);
  await account().getByLabel("Backup code").fill(backupCode);
  await account().getByRole("button", { name: "Sign in with code" }).click();
  const shown = account().getByLabel("Backup code");
  await expect(shown).toHaveText(ZB_ID);
  expect(await shown.textContent()).not.toBe(backupCode);
  await account().getByRole("button", { name: "Copy" }).click();
  await account().getByRole("button", { name: "I kept it" }).click();
  await expect(
    account().getByRole("list", { name: "Account", exact: true })
  ).toContainText(email);
  await mailTo(email, "backup code was used");
});

test("forgot password: a passkey account gets no link, a password account resets by mail", async () => {
  // This account has a passkey: the same words on the page, a mail with no link.
  await account().getByRole("button", { name: "Sign out" }).click();
  await account().getByRole("button", { name: "Can't use a passkey?" }).click();
  await account().getByRole("button", { name: "Forgot password" }).click();
  await account().getByLabel("E-mail").fill(email);
  await account().getByRole("button", { name: "Send link" }).click();
  await expect(account()).toContainText(
    `If ${email} has an account, we've sent a link to it.`
  );
  await shots("reset-asked");
  const off = await mailTo(email, "Reset your Zero password");
  expect(off.text).toContain("Reset by e-mail is off for your account");
  expect(off.text).not.toContain("#reset=");

  // A second account, password only: sign-up, confirm, then a reset from its link.
  await account().getByRole("button", { name: "Make an account" }).click();
  await account().getByLabel("E-mail").fill(other);
  await account().getByLabel("Password").fill(password);
  await account().getByRole("button", { name: "Sign up" }).click();
  await expect(
    account().getByRole("heading", { name: "Check your e-mail" })
  ).toBeVisible();
  await page.goto((await mailTo(other, "Confirm your e-mail")).link);
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect(
    page.getByRole("list", { name: "Account", exact: true })
  ).toContainText(other);
  await page.getByRole("button", { name: "Sign out" }).click();
  await page.getByRole("button", { name: "Can't use a passkey?" }).click();
  await page.getByRole("button", { name: "Forgot password" }).click();
  await page.getByLabel("E-mail").fill(other);
  await page.getByRole("button", { name: "Send link" }).click();
  await expect(page.getByText(`If ${other} has an account`)).toBeVisible();
  await page.goto((await mailTo(other, "Reset your Zero password")).link);
  await expect(
    page.getByRole("heading", { name: "Set a new password" })
  ).toBeVisible();
  await shots("reset-password");
  await page.getByLabel("New password").fill(newPassword);
  await page.getByRole("button", { name: "Set password" }).click();
  await expect(page.getByText("Your password is set")).toBeVisible();
  await page.getByLabel("E-mail").fill(other);
  await page.getByLabel("Password").fill(newPassword);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(
    page.getByRole("list", { name: "Account", exact: true })
  ).toContainText(other);
});

// One account per Mac: zerod asks before it states itself for another account, and the server keeps one account
// per Mac either way.
test("attaching a Mac in another account says so, refused on the Mac or by the server", async () => {
  await page.goto("/settings/account");
  await expect(
    account().getByRole("list", { name: "Account", exact: true })
  ).toContainText(other);
  await account().getByRole("button", { name: "Add to account" }).click();
  await expect(account().getByRole("status")).toHaveText(ALLOW_THIS_IN_ZERO);
  await onMac("refuse");
  await expect(account().getByRole("alert")).toHaveText(
    "This machine is in another Zero account. Sign in to that account to add it."
  );
  await shots("other-account");
  await account().getByRole("button", { name: "Add to account" }).click();
  await onMac("allow");
  await expect(account().getByRole("alert")).toHaveText(
    "This machine is in another Zero account. Sign in to that account to add it."
  );
  await expect(account().getByLabel("Secret Key")).toHaveCount(0);
});

test("a page without an account server shows none of it", async ({
  browser,
}) => {
  const otherPage = await browser.newPage();
  // As zerod's own page answers /api/auth/ok: with its HTML.
  await otherPage.route("**/api/auth/**", (route) =>
    route.fulfill({
      status: 200,
      contentType: "text/html",
      body: "<!doctype html>",
    })
  );
  await otherPage.goto("/");
  await otherPage.getByLabel("Pairing code").fill(code);
  await otherPage.getByRole("button", { name: "Pair" }).click();
  await expect(
    otherPage
      .getByRole("navigation", { name: "Tasks" })
      .or(otherPage.getByRole("link", { name: "Tasks" }))
      .first()
  ).toBeVisible();
  await otherPage.goto("/settings/general");
  await expect(
    otherPage
      .getByRole("navigation", { name: "Settings" })
      .getByRole("link", { name: "General" })
  ).toBeVisible();
  await expect(
    otherPage.getByRole("link", { name: ZERO_ACCOUNT_NOT_SIGNED })
  ).toHaveCount(0);
  await otherPage.goto("/new");
  await expect(otherPage.getByRole("link", { name: "Sign up" })).toHaveCount(0);
  await otherPage.close();
});
