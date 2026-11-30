import { expect, test } from "@playwright/test";

// The slice end to end, as the user does it: pair, start a task, find it in the list, open it, send it a message and
// watch the reply stream, answer its ask. Against zero-beta's fake agent (or the mock, which acts the same).
const code = process.env.ZERO_CODE ?? "483920";

test("pair, start, list, open, send, answer", async ({ page }) => {
  await page.goto("/");

  // Pair: a wrong code is refused in place, the right one opens the app.
  const field = page.getByLabel("Pairing code");
  await field.fill("000000");
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(page.getByRole("alert")).toContainText(/isn't right/);
  await field.fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  await expect(tasks).toBeVisible();

  // Start: a first message in New task opens the task, and the agent answers it.
  await tasks.getByRole("link", { name: "New task" }).click();
  await page.getByLabel("First message").fill("Say hello to the web");
  await page.getByLabel("First message").press("Enter");
  await expect(page).toHaveURL(/\/t\//);
  const id = page.url().split("/t/")[1];
  await expect(page.getByText("Fake reply to: Say hello to the web")).toBeVisible();

  // List: the new task is in the sidebar; open it from there, after leaving it.
  const row = tasks.locator(`a[href="/t/${id}"]`);
  await expect(row).toBeVisible();
  await tasks.getByRole("link", { name: "New task" }).click();
  await row.click();
  await expect(page.getByText("Fake reply to: Say hello to the web")).toBeVisible();

  // Send: the message shows at once, and the reply streams in, word by word, before it is whole. Every length the
  // reply's text has is recorded in the page as it changes, so no step is missed between samples.
  await page.evaluate(() => {
    const seen: number[] = ((window as any).lengths = []);
    new MutationObserver(() => {
      const text = [...document.querySelectorAll(".prose-zero")].pop()?.textContent ?? "";
      if (text.startsWith("Fake reply to: How") && seen.at(-1) !== text.length) seen.push(text.length);
    }).observe(document.body, { subtree: true, childList: true, characterData: true });
  });
  const message = page.getByLabel("Message");
  await message.fill("How is the weather in there");
  await message.press("Enter");
  await expect(page.getByText("How is the weather in there", { exact: true })).toBeVisible();
  await expect(page.getByText("Fake reply to: How is the weather in there")).toBeVisible();
  const lengths = await page.evaluate(() => (window as any).lengths as number[]);
  expect(lengths.length, `the reply grew in steps: ${lengths.join(", ")}`).toBeGreaterThan(1);

  // Answer: "ask me" makes the agent ask; the answer goes from the card in place, and the agent goes on with it.
  await message.fill("Please ask me first");
  await message.press("Enter");
  const ask = page.getByRole("region", { name: "Ask" });
  await expect(ask).toBeVisible();
  await ask.getByRole("button", { name: /Yes/ }).click();
  await expect(ask).toBeHidden();
  await expect(page.getByText("You chose Yes.")).toBeVisible();
});
