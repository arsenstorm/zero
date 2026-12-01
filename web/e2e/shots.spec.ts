import { expect, type Page, test } from "@playwright/test";

// Each screen, for review: build-dev/web/shots/<screen>-<project>.png.
const code = process.env.ZERO_CODE ?? "483920";
const dir = process.env.SHOTS ?? "../build-dev/web/shots";
const shot = (page: Page, name: string) => page.screenshot({ animations: "disabled", path: `${dir}/${name}-${test.info().project.name}.png` });

test("screens", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByLabel("Pairing code")).toBeVisible();
  await shot(page, "pairing");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible();
  await page.waitForTimeout(300);
  await shot(page, "home");

  await page.goto("/new");
  await expect(page.getByLabel("First message")).toBeVisible();
  await shot(page, "new-task");

  await page.goto("/");
  await page.getByRole("link", { name: /Add dark mode/ }).click();
  await expect(page.getByText("Keep the old toggle in the header?")).toBeVisible();
  await shot(page, "task-ask");

  await page.goto("/");
  await page.getByRole("link", { name: /Add the appearance/ }).click();
  await expect(page.getByText("Allow this command?")).toBeVisible();
  await shot(page, "task-approval");
  // A long command shows 8 lines until opened.
  await page.getByRole("button", { name: "Show all 10 lines" }).click();
  await expect(page.getByText(/echo done/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Show less" })).toBeVisible();

  await page.goto("/");
  await page.getByRole("link", { name: /Fix the flaky/ }).click();
  await expect(page.getByText(/Running the whole suite/)).toBeVisible();
  await shot(page, "task-working");

  await page.goto("/");
  await page.getByRole("link", { name: /Tidy the README/ }).click();
  await expect(page.getByText(/install steps are three lines/)).toBeVisible();
  await shot(page, "task-done");
});
