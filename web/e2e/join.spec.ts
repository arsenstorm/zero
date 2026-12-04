// A signed-in browser joins a machine of its account (join.sh): the console's build with the real account server,
// zerod on a relay on this machine. The first browser pairs by zerod's pair link, signs up, adds the Mac to the
// account and makes the Secret Key; others sign in and join, by the key or by the first one's approval in its inbox.
import { type BrowserContext, expect, type Page, test } from "@playwright/test";
import { browserName } from "../src/lib/browser-name";
import { must } from "../src/lib/must";

const HTTPS = /https?:\/\/\S+/u;
const Z1_ID = /^Z1-/u;
const DIDNT_TAKE_THAT = /didn't take that Secret Key/u;
const SPLIT_CODE = /^\d{3} \d{3}$/u;
const REFUSED_THIS_BROWSER = /refused this browser/u;
const TYPE_THE_CODE_THE = /Type the code the browser's page shows/u;

test.skip(
  !process.env.ZERO_PAIR_LINK,
  "only with the account server and a relay (join.sh)"
);
test.describe.configure({ mode: "serial" });

const email = `join-${Date.now()}@example.com`;
const password = "a password for the join checks";
let member: Page;
let secretKey = "";
const contexts: BrowserContext[] = [];
test.afterAll(() => Promise.all(contexts.map((c) => c.close())));

async function fresh(browser: import("@playwright/test").Browser) {
  const context = await browser.newContext();
  contexts.push(context);
  const page = await context.newPage();
  await page.addInitScript(() => {
    (window as any).__csp = [];
    document.addEventListener("securitypolicyviolation", (e) =>
      (window as any).__csp.push(`${e.violatedDirective} ${e.blockedURI}`)
    );
  });
  return page;
}

const account = (page: Page) =>
  page.getByRole("main").and(page.locator(":not(:has([inert]))"));

// Where the console's pairing page links ("Sign in to join your machines", checked in shots.spec.ts: here the console
// is on localhost, which pairs by a code as zerod's own page, since the account server records mail only there).
async function signIn(page: Page) {
  await page.goto("/account#in");
  await expect(
    account(page).getByRole("button", { name: "Sign in", exact: true })
  ).toBeVisible();
  await account(page).getByLabel("E-mail").fill(email);
  await account(page).getByLabel("Password").fill(password);
  await account(page).getByRole("button", { name: "Sign in" }).click();
}

// The machine's row on a signed-in page paired with none of the account's machines.
const row = (page: Page) =>
  account(page)
    .locator("li")
    .filter({ has: page.getByRole("button", { name: "Join" }) });

test("the first browser pairs by the link, signs up, adds the Mac and makes the Secret Key", async ({
  browser,
}) => {
  member = await fresh(browser);
  const pairLink = must(process.env.ZERO_PAIR_LINK, "ZERO_PAIR_LINK");
  await member.goto(`/#${pairLink.split("?")[1]}`);
  await expect(member.getByRole("navigation", { name: "Tasks" })).toBeVisible({
    timeout: 20_000,
  });
  await member.goto("/settings/account");
  await account(member).getByLabel("E-mail").fill(email);
  await account(member).getByLabel("Password").fill(password);
  await account(member).getByRole("button", { name: "Sign up" }).click();
  let link = "";
  await expect(async () => {
    const all = (await (await member.request.get("/api/test/mail")).json()) as {
      to: string;
      text: string;
    }[];
    link =
      all
        .filter((m) => m.to === email)
        .at(-1)
        ?.text.match(HTTPS)?.[0] ?? "";
    expect(link).not.toBe("");
  }).toPass({ timeout: 5000 });
  await member.goto(link);
  await member.getByLabel("Password").fill(password);
  await member.getByRole("button", { name: "Confirm" }).click();
  await expect(
    member.getByRole("list", { name: "Account", exact: true })
  ).toContainText(email);
  await member.goto("/settings/account");
  await account(member).getByRole("button", { name: "Add to account" }).click();
  const shown = account(member).getByLabel("Secret Key");
  await expect(shown).toHaveText(Z1_ID, { timeout: 20_000 });
  secretKey = must(await shown.textContent(), "The Secret Key shown");
  await Promise.all([
    member.waitForEvent("download"),
    account(member).getByRole("button", { name: "Save Emergency Kit" }).click(),
  ]);
  await account(member).getByRole("button", { name: "I kept it" }).click();
});

test("by the Secret Key: a wrong one is refused, the right one joins, and nothing of it reaches the server", async ({
  browser,
}) => {
  const page = await fresh(browser);
  const sent: string[] = [];
  page.on(
    "request",
    (r) =>
      r.url().includes("/api/") && sent.push(`${r.url()} ${r.postData() ?? ""}`)
  );
  await signIn(page);
  await expect(row(page)).toBeVisible({ timeout: 20_000 });
  await row(page).getByRole("button", { name: "Join" }).click();
  const key = page.getByRole("textbox", { name: "Secret Key" });
  await key.fill("Z1-222222-22222-22222-22222-22222");
  await page.getByRole("button", { name: "Join", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText(DIDNT_TAKE_THAT, {
    timeout: 20_000,
  });
  await key.fill(secretKey);
  await page.getByRole("button", { name: "Join", exact: true }).click();
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible({
    timeout: 20_000,
  });
  const symbols = secretKey.replace(Z1_ID, "").replace(/-/gu, "");
  expect(
    sent.filter((s) => s.includes(symbols) || s.includes(secretKey))
  ).toEqual([]);
  // Joined, it lists in the member's Devices by its name, as a paired browser does.
  await member.goto("/settings/devices");
  await expect(member.getByRole("main").locator("li")).toHaveCount(2, {
    timeout: 20_000,
  });
  await expect(member.getByRole("main").locator("li").last()).toContainText(
    browserName(await page.evaluate(() => navigator.userAgent))
  );
  expect(await page.evaluate(() => (window as any).__csp)).toEqual([]);
});

test("by approval: refused, then admitted with the code the page shows", async ({
  browser,
}) => {
  const page = await fresh(browser);
  await signIn(page);
  await row(page).getByRole("button", { name: "Join" }).click();
  const ask = member
    .getByRole("main")
    .getByRole("listitem")
    .filter({
      has: member.getByRole("heading", { name: "A browser asks to join" }),
    });
  // Cancelled, the request leaves the member's inbox, and the next one isn't refused as one already open.
  await page.getByRole("button", { name: "Ask" }).click();
  await expect(page.getByLabel("The code")).toHaveText(SPLIT_CODE, {
    timeout: 20_000,
  });
  await member.goto("/inbox");
  await expect(ask).toBeVisible({ timeout: 20_000 });
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByLabel("The code")).toHaveCount(0);
  await expect(ask).toHaveCount(0, { timeout: 20_000 });

  await page.getByRole("button", { name: "Ask" }).click();
  await expect(page.getByLabel("The code")).toHaveText(SPLIT_CODE, {
    timeout: 20_000,
  });
  await expect(ask).toBeVisible({ timeout: 20_000 });
  await ask.getByRole("button", { name: "Refuse" }).click();
  await expect(page.getByRole("alert")).toHaveText(REFUSED_THIS_BROWSER, {
    timeout: 20_000,
  });

  await page.getByRole("button", { name: "Ask" }).click();
  const code = page.getByLabel("The code");
  await expect(code).toHaveText(SPLIT_CODE, { timeout: 20_000 });
  await member.goto("/inbox");
  await expect(ask).toBeVisible({ timeout: 20_000 });
  await ask.getByRole("button", { name: "Admit…" }).click();
  // Another code is refused there, and the request stays open.
  const typed = ask.getByRole("textbox", { name: "Admit" });
  await typed.fill(
    must(await code.textContent(), "The code shown").replace(" ", "") ===
      "000000"
      ? "111111"
      : "000000"
  );
  await typed.press("Enter");
  await expect(member.getByText(TYPE_THE_CODE_THE)).toBeVisible({
    timeout: 10_000,
  });
  await typed.fill(must(await code.textContent(), "The code shown"));
  await typed.press("Enter");
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible({
    timeout: 20_000,
  });
  await member.goto("/settings/devices");
  await expect(member.getByRole("main").locator("li")).toHaveCount(3, {
    timeout: 20_000,
  });
  expect(await page.evaluate(() => (window as any).__csp)).toEqual([]);
});
