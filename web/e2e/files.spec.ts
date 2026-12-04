import { expect, type Page, test } from "@playwright/test";
import { must } from "../src/lib/must";

const STORE_TS = /store\.ts/u;
const CHANGES = /Changes/u;
const LOGO_PNG = /logo\.png/u;
const SEND_LINES_TO_THE = /Send lines? .* to the task/u;
const SRC_LIB_STORE_TS =
  /^`src\/lib\/store\.ts` lines? \d+(?<range>–\d+)?(?<removed> \(removed\))?:\n```\n.*state = reduce/su;
const EDIT = /\(edit \d+\)/u;
const FIXTURES_JSON = /fixtures\.json/u;
const READ_MORE = /Read more/u;
const WORKED_FOR = /^Worked for/u;
const MESSAGE_REPLY = /Message|Reply/u;
const ALLOW = /Allow/u;
const DENY = /Deny/u;

// No CSP violation anywhere (e2e/console.sh runs these on the console's build, its CSP on).
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__csp = [];
    document.addEventListener("securitypolicyviolation", (e) =>
      (window as any).__csp.push(
        `${e.violatedDirective} ${e.blockedURI} ${e.sample}`
      )
    );
  });
});
test.afterEach(async ({ page }) => {
  expect(await page.evaluate(() => (window as any).__csp)).toEqual([]);
});

// Unmounted for now (the user, 2026-12-02: minimal first; the diff goes elsewhere soon). src/files and this spec stay.
test.skip(true, "the task's files pane isn't on the page for now");

// A task's folder beside its conversation, on the mock's repo (mock/repo.ts): its changes, a diff, the tree and a
// file, lines sent to the composer, and the views kept in place while the agent edits. Shots for review:
// build-dev/web/shots/files-<screen>-<project>.png.
const code = process.env.ZERO_CODE ?? "483920";
const dir = process.env.SHOTS ?? "../build-dev/web/shots";
const shot = (page: Page, name: string) =>
  page.screenshot({
    animations: "disabled",
    path: `${dir}/files-${name}-${test.info().project.name}.png`,
  });

// On a phone the files open from the task's ⋯ menu; wider, from the bar's button.
async function filesButton(page: Page) {
  if (!test.info().project.name.endsWith("phone")) {
    return page.getByRole("button", { name: "The task's files" }).click();
  }
  await page.locator("header").getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Changes and files" }).click();
}

async function openFiles(page: Page, task = "s-readme") {
  await page.goto("/");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(
    page
      .getByRole("navigation", { name: "Tasks" })
      .or(page.getByRole("link", { name: "Tasks" }))
      .first()
  ).toBeVisible();
  await page.goto(`/t/${task}`);
  await filesButton(page);
  const panel = page.getByRole("complementary", { name: "The task's files" });
  await expect(panel.getByRole("button", { name: STORE_TS })).toBeVisible();
  return panel;
}

// The diff view's code lines, inside its shadow root (Playwright's locators go through open ones).
const codeLines = (page: Page) => page.locator("diffs-container [data-line]");

test("changes, a diff, lines to the composer, live", async ({ page }) => {
  const panel = await openFiles(page);
  // Every kind: modified, added, deleted, renamed (with where from), binary, and the counts.
  await expect(panel.getByRole("tab", { name: CHANGES })).toContainText("7");
  await expect(panel.getByTitle("src/util.ts → src/lib/util.ts")).toBeVisible();
  await expect(panel.getByRole("button", { name: LOGO_PNG })).toContainText(
    "binary"
  );
  await shot(page, "changes");

  // A long file's diff (a patch, as it's over 48 KB): highlighted, its unchanged lines folded.
  await panel.getByRole("button", { name: STORE_TS }).click();
  await expect(codeLines(page).first()).toBeVisible();
  await expect(
    page.locator("diffs-container [data-line] span[data-ps]").first()
  ).toBeVisible();
  await shot(page, "diff");
  await panel.getByRole("button", { name: "Unified" }).click();
  await expect(
    page.locator("diffs-container [data-additions]").first()
  ).toBeVisible();
  await shot(page, "split");
  await panel.getByRole("button", { name: "Split" }).click();

  // Lines selected by their numbers go to the composer as a quote: the path, the lines, their text.
  const numbers = page.locator("diffs-container [data-column-number]");
  const a = must(await numbers.nth(1).boundingBox(), "Line 1's number box");
  const b = must(await numbers.nth(2).boundingBox(), "Line 2's number box");
  await page.mouse.move(a.x + 4, a.y + 4);
  await page.mouse.down();
  await page.mouse.move(b.x + 4, b.y + 4, { steps: 3 });
  await page.mouse.up();
  const send = panel.getByRole("button", {
    name: SEND_LINES_TO_THE,
  });
  await expect(send).toBeVisible();
  await shot(page, "selected");
  await send.click();
  // On a phone the panel steps aside for the composer, and comes back as it was left.
  const phone = test.info().project.name.endsWith("phone");
  await expect(panel).toBeVisible({ visible: !phone });
  const box = page.getByRole("textbox", { name: "Message" });
  await expect(box).toHaveValue(SRC_LIB_STORE_TS);

  // Live: the agent edits store.ts mid-turn; the open diff reads it again in place, its scroll where the user left it.
  const scroller = panel.locator(".overflow-auto").first();
  if (!phone) {
    await scroller.evaluate((el) => {
      el.scrollTop = 600;
      return el.scrollTop;
    });
  }
  await box.fill("Go on");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  if (phone) {
    await filesButton(page);
  }
  await expect(page.locator("diffs-container").getByText(EDIT)).toBeVisible({
    timeout: 10_000,
  });
  if (!phone) {
    expect(await scroller.evaluate((el) => el.scrollTop)).toBe(600);
  }

  // A binary file and one too large to diff say so; the large one opens as a file.
  await panel.getByRole("button", { name: "All changes" }).click();
  await panel.getByRole("button", { name: LOGO_PNG }).click();
  await expect(panel).toContainText("A binary file");
  await panel.getByRole("button", { name: "All changes" }).click();
  await panel.getByRole("button", { name: FIXTURES_JSON }).click();
  await expect(panel).toContainText("too large to show");
  await panel.getByRole("button", { name: "Read the file" }).click();
  await expect(panel.getByRole("button", { name: READ_MORE })).toBeVisible();
});

test("a secret-looking file shows its name, and its contents only on Show", async ({
  page,
}) => {
  const panel = await openFiles(page);
  await panel.getByRole("tab", { name: "Files" }).click();
  await panel.getByRole("button", { name: ".env", exact: true }).click();
  await expect(panel).toContainText(".env may hold secrets");
  await expect(panel).not.toContainText("STRIPE_KEY");
  await panel.getByRole("button", { name: "Show", exact: true }).click();
  await expect(panel).toContainText("STRIPE_KEY");
});

test("the folder: a tree, a file, ignored files on demand", async ({
  page,
}) => {
  const panel = await openFiles(page);
  await panel.getByRole("tab", { name: "Files" }).click();
  await expect(panel.getByRole("button", { name: "README.md" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "node_modules" })).toHaveCount(
    0
  );
  await panel.getByRole("button", { name: "src" }).click();
  await panel.getByRole("button", { name: "components" }).click();
  await expect(
    panel.getByRole("button", { name: "Widget47.tsx" })
  ).toBeVisible();
  await shot(page, "tree");
  await panel.getByRole("button", { name: "Widget07.tsx" }).click();
  await expect(codeLines(page).first()).toContainText(
    "export function Widget7"
  );
  await shot(page, "file");

  // Live, with nothing moving: the long file read again as the agent edits it, its scroll where the user left it.
  await panel.getByRole("button", { name: "All files" }).click();
  await panel.getByRole("button", { name: "lib" }).click();
  await panel.getByRole("button", { name: "store.ts" }).click();
  await expect(codeLines(page).first()).toBeVisible();
  const scroller = panel.locator(".overflow-auto");
  await scroller.evaluate((el) => {
    el.scrollTop = 3000;
    return el.scrollTop;
  });
  await page.waitForTimeout(300);
  // The turn is sent from the composer under the panel (on a phone, the panel closed and opened again around it).
  const phone = test.info().project.name.endsWith("phone");
  if (phone) {
    await page.getByRole("button", { name: "Close the files" }).click();
  }
  const box = page.getByRole("textbox", { name: "Message" });
  await box.fill("Go on");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await page.waitForTimeout(2500);
  if (phone) {
    await filesButton(page);
    await expect(codeLines(page).first()).toBeVisible();
  } else {
    expect(await scroller.evaluate((el) => el.scrollTop)).toBe(3000);
  }
  await scroller.evaluate((el) => {
    el.scrollTop = 0;
    return el.scrollTop;
  });
  await expect(
    page.locator("diffs-container").getByText("(edit")
  ).toBeVisible();

  await panel.getByRole("button", { name: "All files" }).click();
  await panel.getByLabel("Show ignored files").check();
  await expect(
    panel.getByRole("button", { name: "node_modules" })
  ).toBeVisible();
  // Out of the folder is refused, as zerod refuses it.
  await expect(
    panel.getByRole("button", { name: ".git", exact: true })
  ).toHaveCount(0);
});

test("the conversation's changes, drawn by the same diff view", async ({
  page,
}) => {
  await openFiles(page, "s-dark");
  await page.getByRole("button", { name: "Close the files" }).click();
  // A step's three changes as the CLIs say them (Claude's edit, Codex's hunks, a new file), folded until opened.
  await page.getByRole("button", { name: WORKED_FOR }).first().click();
  await page
    .getByRole("button", {
      name: "Edited Theme.tsx, tokens.css, theme.test.ts",
    })
    .click();
  await expect(
    page.locator("main diffs-container, [data-work] diffs-container")
  ).toHaveCount(3);
  await expect(
    page
      .locator("[data-work] diffs-container")
      .nth(1)
      .locator("[data-line]")
      .first()
  ).toBeVisible();
  // Named from the task's folder, not by the absolute path the CLI gave.
  await expect(
    page
      .locator("[data-work] diffs-container")
      .first()
      .getByText("src/settings/Theme.tsx", { exact: true })
  ).toBeVisible();
  await page
    .locator("[data-work] diffs-container")
    .first()
    .scrollIntoViewIfNeeded();
  await shot(page, "step");
  // An approval's changes: each file's diff in the card, its question and choices still in view.
  const box = page.getByRole("textbox", { name: MESSAGE_REPLY });
  await box.fill("approve my edit");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(page.getByText("Allow these changes?")).toBeVisible();
  await expect(
    page.getByRole("button", { name: ALLOW }).first()
  ).toBeInViewport();
  // Named from the task's folder, as the Changes view names them.
  await expect(
    page
      .locator("diffs-container")
      .getByText("src/settings/Theme.tsx", { exact: true })
      .first()
  ).toBeVisible();
  await shot(page, "approval");
  await page.getByRole("button", { name: DENY }).first().click();
});
