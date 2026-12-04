// Two zerods linked as Macs from their pages (macs.sh): each page on its own machine's loopback, paired by the code
// file's code. A links B by the link A's page copies and B's page takes; both pages show the same check code before
// either says Add. Then A reads and works B's task, sees B away and back, removes it, links it at Watch and is refused,
// and through the relay, A's page offers no Add at all.
import { execFileSync } from "node:child_process";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { type BrowserContext, expect, type Page, test } from "@playwright/test";
import { inTurn } from "../src/lib/in-turn";
import { must } from "../src/lib/must";

const WORK = /Work/u;
const ZERO_PAIR = /^zero:\/\/pair\?/u;
const SPLIT_CODE = /^\d{3} \d{3}$/u;
const HELLO_FROM_B = /Hello from B/u;
const OFFLINE_SINCE = /^Offline since/u;
const WATCH = /Watch/u;
const SEND_ISNT_OPEN = /send isn't open to this device: its level is Watch/u;

test.skip(!process.env.MAC_A, "only with two zerods (macs.sh)");
test.describe.configure({ mode: "serial" });
// From macs.sh, read once the tests run.
let work: string;
let name: string;
let contexts: BrowserContext[] = [];
let a: Page;
let b: Page;

async function paired(context: BrowserContext, url: string, side: "a" | "b") {
  const page = await context.newPage();
  await page.goto(url);
  await page
    .getByLabel("Pairing code")
    .fill(readFileSync(`${work}/${side}/code`, "utf8").trim());
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible();
  return page;
}

test.beforeAll(async ({ browser }) => {
  // Each page on its own zerod's one name (zero.localhost:<port>), where 127.0.0.1 sends it.
  const own = (url: string) =>
    browser.newContext({ baseURL: url.replace("127.0.0.1", "zero.localhost") });
  work = must(process.env.MACS_WORK, "MACS_WORK");
  name = must(process.env.MAC_NAME, "MAC_NAME");
  const macA = must(process.env.MAC_A, "MAC_A");
  const macB = must(process.env.MAC_B, "MAC_B");
  contexts = [await own(macA), await own(macB)];
  await inTurn(contexts, async (c) => {
    await c.grantPermissions(["clipboard-read", "clipboard-write"]);
  });
  a = await paired(contexts[0], macA, "a");
  b = await paired(contexts[1], macB, "b");
});
test.afterAll(() => Promise.all(contexts.map((c) => c.close())));

const rows = (page: Page) =>
  page.locator('ul[aria-label="In this network"] > li');
const theirs = () =>
  a
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("list", { name, exact: true });

// A copies a link at Work; B takes it at `level` (what A may do on B). Both pages show one code; Add on both.
async function link(level: "Work" | "Watch") {
  await inTurn([a, b], async (page) => {
    await page.goto("/settings/devices");
    await page.getByRole("button", { name: "Add device" }).click();
  });
  const mac = (page: Page) =>
    page.getByRole("dialog").getByRole("region", { name: "Add a machine" });
  await expect(mac(a).getByRole("radio", { name: WORK })).toBeChecked();
  await mac(a).getByRole("button", { name: "Copy link" }).click();
  await expect(mac(a).getByRole("button", { name: "Copied" })).toBeVisible();
  const copied = await a.evaluate(() => navigator.clipboard.readText());
  expect(copied).toMatch(ZERO_PAIR);
  await mac(b)
    .getByRole("radio", { name: new RegExp(level, "u") })
    .check();
  await mac(b).getByLabel("Another machine's link").fill(copied);
  await mac(b).getByRole("button", { name: "Next" }).click();
  // The same code on both pages before either says Add: A's opens by itself once its pairing waits.
  const code = (page: Page) => page.getByRole("dialog").getByLabel("The code");
  await expect(code(b)).toHaveText(SPLIT_CODE, { timeout: 20_000 });
  await expect(code(a)).toHaveText(
    must(await code(b).textContent(), "B's code"),
    {
      timeout: 10_000,
    }
  );
  await expect(a.getByRole("dialog")).toContainText(
    `Check that ${name} shows the same code`
  );
  await a
    .getByRole("dialog")
    .getByRole("button", { name: "Add", exact: true })
    .click();
  await b
    .getByRole("dialog")
    .getByRole("button", { name: "Add", exact: true })
    .click();
  await inTurn([a, b], async (page) => {
    await expect(page.getByRole("dialog")).toHaveCount(0, { timeout: 20_000 });
    await expect(
      rows(page)
        .filter({ hasText: name })
        .filter({ hasNotText: "This machine" })
    ).toHaveCount(1);
  });
}

test("A links B: the same code on both pages, then each lists the other by its name", async () => {
  // A task on B for A to find.
  await b
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "New task" })
    .click();
  await b.getByLabel("First message").fill("Hello from B");
  await b.getByLabel("First message").press("Enter");
  await expect(
    b.getByRole("main").getByText("Fake reply to: Hello from B")
  ).toBeVisible();
  // What its agent would leave: a commit and a change in the task's own folder (~/Zero/<its name> on B).
  const git = (...args: string[]) =>
    execFileSync(
      "git",
      [
        "-c",
        "user.name=macs",
        "-c",
        "user.email=macs@example.invalid",
        ...args,
      ],
      { cwd: `${work}/b/Zero/hello-from-b` }
    );
  writeFileSync(`${work}/b/Zero/hello-from-b/README.md`, "B's readme\n");
  git("init", "-q");
  git("add", ".");
  git("commit", "-qm", "readme");
  writeFileSync(
    `${work}/b/Zero/hello-from-b/README.md`,
    "B's readme\nChanged on B\n"
  );
  await link("Work");
  await a.goto("/");
  await expect(theirs().getByRole("link", { name: HELLO_FROM_B })).toBeVisible({
    timeout: 20_000,
  });
});

test("A opens B's task: a message answered", async () => {
  await theirs().getByRole("link", { name: HELLO_FROM_B }).click();
  const main = a.getByRole("main");
  await expect(main.getByText("Fake reply to: Hello from B")).toBeVisible();
  await a.getByLabel("Message").fill("Hello from A");
  await a.getByLabel("Message").press("Enter");
  await expect(main.getByText("Fake reply to: Hello from A")).toBeVisible({
    timeout: 20_000,
  });
});

test("B stopped: A shows its tasks away; B back: open again", async () => {
  const url = a.url();
  writeFileSync(`${work}/b/hold`, "");
  process.kill(Number(readFileSync(`${work}/b/pid`, "utf8")));
  const tasks = a.getByRole("navigation", { name: "Tasks" });
  await expect(tasks.getByText(OFFLINE_SINCE)).toBeVisible({
    timeout: 30_000,
  });
  // Its conversation stays to read, the composer off in place with zerod's words; opened anew, an empty state.
  await expect(a.getByLabel("Message")).toBeDisabled();
  await expect(a.getByLabel("Message")).toHaveAttribute(
    "placeholder",
    new RegExp(
      `^${name.replace(/[()]/gu, "\\$&")} is offline since \\d\\d:\\d\\d$`,
      "u"
    )
  );
  await a.reload();
  await expect(
    a.getByRole("main").getByRole("heading", { name: `${name} is offline` })
  ).toBeVisible({ timeout: 20_000 });
  rmSync(`${work}/b/hold`);
  await expect(tasks.getByText(OFFLINE_SINCE)).toHaveCount(0, {
    timeout: 40_000,
  });
  await a.goto(url);
  await expect(
    a.getByRole("main").getByText("Fake reply to: Hello from A")
  ).toBeVisible({ timeout: 20_000 });
  await expect(a.getByLabel("Message")).toBeEnabled();
});

test("A removes B: both forget each other, and B's tasks leave A's list", async () => {
  await a.goto("/settings/devices");
  const row = rows(a)
    .filter({ hasText: name })
    .filter({ hasNotText: "This machine" });
  await row.getByRole("button", { name: `More for ${name}` }).click();
  await expect(a.getByRole("menuitem", { name: "Rename" })).toHaveCount(0);
  await a.getByRole("menuitem", { name: "Remove" }).click();
  await a.getByRole("dialog").getByRole("button", { name: "Remove" }).click();
  await expect(row).toHaveCount(0);
  await b.goto("/settings/devices");
  await expect(rows(b).filter({ hasText: name })).toHaveCount(0, {
    timeout: 20_000,
  });
  await a.goto("/");
  await expect(theirs()).toHaveCount(0);
});

test("a link copied, then another level picked: the first is withdrawn, and B is refused it", async () => {
  await inTurn([a, b], async (page) => {
    await page.goto("/settings/devices");
    await page.getByRole("button", { name: "Add device" }).click();
  });
  const mac = (page: Page) =>
    page.getByRole("dialog").getByRole("region", { name: "Add a machine" });
  await mac(a).getByRole("button", { name: "Copy link" }).click();
  const first = await a.evaluate(() => navigator.clipboard.readText());
  await mac(a).getByRole("radio", { name: WATCH }).check();
  await expect(mac(a).getByRole("button", { name: "Copy link" })).toBeVisible();
  await a.waitForTimeout(1000);
  await mac(b).getByLabel("Another machine's link").fill(first);
  await mac(b).getByRole("button", { name: "Next" }).click();
  await expect(mac(b).getByRole("alert")).toContainText(
    "The other Mac refused the code",
    { timeout: 20_000 }
  );
  await inTurn([a, b], async (page) => {
    await page.keyboard.press("Escape");
  });
});

test("B links A at Watch: A reads B's task; its message is refused with zerod's words", async () => {
  await link("Watch");
  await a.goto("/");
  await theirs()
    .getByRole("link", { name: HELLO_FROM_B })
    .click({ timeout: 20_000 });
  await expect(
    a.getByRole("main").getByText("Fake reply to: Hello from A")
  ).toBeVisible();
  await a.getByLabel("Message").fill("Not at Watch");
  await a.getByLabel("Message").press("Enter");
  await expect(a.getByText(SEND_ISNT_OPEN)).toBeVisible({ timeout: 20_000 });
});

test("through the relay, A's page adds no Mac, and says why", async ({
  browser,
}) => {
  const context = await browser.newContext();
  const page = await context.newPage();
  const at = new URL(a.url()).origin;
  const pairLink = must(process.env.MAC_A_PAIR_LINK, "MAC_A_PAIR_LINK");
  await page.goto(`${at}/#${pairLink.split("?")[1]}`);
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible({
    timeout: 20_000,
  });
  await page.goto(`${at}/settings/devices`);
  const add = page.getByRole("button", { name: "Add device" });
  await expect(add).toBeDisabled();
  await expect(add).toHaveAttribute(
    "title",
    "Add a device in Zero on the machine itself: not through the relay"
  );
  await expect(rows(page).filter({ hasText: name })).toHaveCount(0);
  await context.close();
});
