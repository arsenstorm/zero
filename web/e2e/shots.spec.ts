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
  // Every choice in view as the card opens, whatever the command's length: only the command folds or scrolls.
  await choicesSeen(page);
  // A long command shows its first lines until opened; opened, its lines scroll in their box, the choices stay.
  const fold = page.getByRole("button", { name: "Show all 10 lines" });
  // On touch, a finger's 44 px to hit it by, around the same small words.
  if (test.info().project.name === "phone") {
    const hit = await fold.evaluate((el) => parseFloat(getComputedStyle(el, "::before").height));
    expect(hit, "the tap area").toBeGreaterThanOrEqual(44);
  }
  await fold.click();
  await expect(page.getByText(/echo done/)).toBeAttached();
  await expect(page.getByRole("button", { name: "Show less" })).toBeVisible();
  await choicesSeen(page);

  // A command's line is shown as it runs: one line, scrolled sideways, never wrapped into what reads as two.
  await page.goto("/");
  await page.getByRole("link", { name: /Rebuild the search/ }).click();
  const block = page.locator("section[aria-label=Ask] pre");
  await expect(block).toContainText("Search::Index.rebuild!");
  const shape = await block.evaluate((el) => ({ wide: el.scrollWidth > el.clientWidth, height: el.clientHeight, line: parseFloat(getComputedStyle(el).lineHeight) }));
  expect(shape.wide, "the line scrolls sideways").toBe(true);
  expect(shape.height, "one line high").toBeLessThan(shape.line * 1.5);
  await shot(page, "task-approval-wide");

  await page.goto("/");
  await page.getByRole("link", { name: /Fix the flaky/ }).click();
  await expect(page.getByText(/Running the whole suite/)).toBeVisible();
  await shot(page, "task-working");

  await page.goto("/");
  await page.getByRole("link", { name: /Tidy the README/ }).click();
  await expect(page.getByText(/install steps are three lines/)).toBeVisible();
  await shot(page, "task-done");
});

// Allow, Deny and Deny and stop each whole on screen: inside the viewport, and seen there (their top and bottom
// edges not clipped by the card's scroll or covered by the composer).
async function choicesSeen(page: Page) {
  const viewport = page.viewportSize()!;
  for (const name of ["Allow", "Deny", "Deny and stop"]) {
    const button = page.getByRole("button", { name, exact: true });
    const box = (await button.boundingBox())!;
    expect(box.y, `${name} below the top`).toBeGreaterThanOrEqual(0);
    expect(box.y + box.height, `${name} above the bottom`).toBeLessThanOrEqual(viewport.height);
    const seen = await button.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return [r.top + 2, r.bottom - 2].every((y) => el.contains(document.elementFromPoint(r.left + r.width / 2, y)));
    });
    expect(seen, `${name} in view`).toBe(true);
  }
}
