import { expect, type Page, test } from "@playwright/test";
import { png } from "../mock/png";
import { inTurn } from "../src/lib/in-turn";
import { must } from "../src/lib/must";
import { marks, streamed } from "./streamed";

const UNRESTRICTED = /^Unrestricted/u;
const AUTO = /^Auto/u;
const ADD_DARK_MODE = /Add dark mode/u;
const ADD_THE_APPEARANCE = /Add the appearance/u;
const ECHO_DONE = /echo done/u;
const REBUILD_THE_SEARCH = /Rebuild the search/u;
const FIX_THE_FLAKY = /Fix the flaky/u;
const RUNNING_THE_WHOLE_SUITE = /Running the whole suite/u;
const STOP_CTRL = /^Stop (?<keys>⌘|Ctrl\+)\.$/u;
const BETA_DAEMON_START = /^Beta daemon/u;
const BETA_DAEMON_END = /Beta daemon$/u;
const RENAME_THE_BILLING = /Rename the billing/u;
const WORKERS_OF_AN_OPEN = /workers? of (?<article>an )?open tasks?$/u;
const UNARCHIVE = /^Unarchive /u;
const SHOW_THE_ISSUES = /Show the issues/u;
const HIDE_THE_ISSUES = /Hide the issues/u;
const INBOX = /^Inbox/u;
const GH_PR_CHECKS = /gh pr checks 151/u;
const TIDY_THE_README = /Tidy the README/u;
const INSTALL_STEPS_ARE_THREE = /install steps are three lines/u;
const WRITE_THE_RELEASE_NOTES = /Write the release notes/u;
const HERE_IS = /^Here is/u;
const HTTPS_EXAMPLE_COM_GUIDE =
  / <(?!https:\/\/example\.com\/(?<link>guide|plan\.png)>)/u;
const REWORK_THE_INVOICES_EXPORT = /Rework the invoices export/u;
const SUGGESTED_BY_AGENTS = /Suggested by agents/u;
const WS_PATH = /\/ws$/u;
const AN_UNUSUALLY_LONG_MODEL = /an-unusually-long-model-name.* details/u;
const BUILD_THE_RELEASE_CANDIDATE = /Build the release candidate/u;
const OFFLINE_SINCE = /^Offline since/u;
const MAC_MINI = /^Mac mini/u;
const RENDER_THE_LAUNCH_VIDEO = /Render the launch video/u;
const STUDIO_IS_OFFLINE_SINCE = /^Studio is offline since \d\d:\d\d$/u;
const ZERO_PAIR = /^zero:\/\/pair\?/u;
const API_AUTH = /\/api\/auth\/(?<path>.*)$/u;
const HTTP_CONSOLE_TEST_ACCOUNT =
  /^http:\/\/console\.test\/account(?<section>#in)?$/u;
const THIS_PAGE_S_CODE = /This page's code can read your Secret Key/u;
const THAT_ISNT_A = /That isn't a Secret Key/u;

const mock = `http://127.0.0.1:${process.env.MOCK_PORT ?? 5198}`;

// Each screen, for review: build-dev/web/shots/<screen>-<project>.png.
const code = process.env.ZERO_CODE ?? "483920";
const dir = process.env.SHOTS ?? "../build-dev/web/shots";
const shot = (page: Page, name: string) =>
  page.screenshot({
    animations: "disabled",
    path: `${dir}/${name}-${test.info().project.name}.png`,
  });

test("screens", async ({ page }) => {
  // The moment the mock's clock starts at, held: the shots' times and timers read the same in every run.
  await page.clock.setFixedTime(
    (await (await fetch(`${mock}/now`)).json()).epoch
  );
  await page.goto("/");
  await expect(page.getByLabel("Pairing code")).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Copy the restart command" })
  ).toBeVisible();
  await shot(page, "pairing");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible();
  await page.waitForTimeout(300);
  await shot(page, "home");

  await page.goto("/new");
  await expect(page.getByLabel("First message")).toBeVisible();
  await shot(page, "new-task");
  // The model picker is Zero's selector: it opens at once (nothing animates in), beside its button and never over it
  // (above it on a phone, where the box sits low), each agent's models under its name, the current one ticked; picked
  // with the keyboard, the button shows the new one.
  const agent = page.getByRole("combobox", { name: "Model", exact: true });
  await agent.click();
  const list = page.getByRole("listbox");
  await expect(list).toBeVisible();
  expect(
    await list.evaluate((el) => el.getAnimations({ subtree: true }).length),
    "no entrance animation"
  ).toBe(0);
  const button = must(await agent.boundingBox(), "The model button's box");
  const popup = must(await list.boundingBox(), "The model list's box");
  const clear =
    popup.y >= button.y + button.height || popup.y + popup.height <= button.y;
  expect(clear, "clear of its button").toBe(true);
  await expect(
    page.getByRole("option", { name: "Opus 5.5", selected: true })
  ).toBeVisible();
  await expect(list.getByRole("group", { name: "Codex" })).toContainText(
    "GPT-6.1"
  );
  // Beside the list (under it on a phone), the highlighted model's details: its effort, and its agent's accounts.
  const details = page.getByLabel("Opus 5.5 details");
  await expect(
    details.getByRole("radiogroup", { name: "Effort" })
  ).toBeVisible();
  await expect(
    details.getByRole("radiogroup", { name: "Account" })
  ).toBeVisible();
  await shot(page, "selector-model");
  // Each agent's, found by typing: the details follow the highlighted row, nothing picked yet.
  const search = page.getByLabel("Search models");
  await inTurn(
    [
      ["gpt", "GPT-6.1", "codex"],
      ["glm", "glm-5.3", "opencode"],
    ],
    async ([words, name, shownAgent]) => {
      await search.fill(words);
      await page.keyboard.press("ArrowDown");
      await expect(page.getByLabel(`${name} details`)).toBeVisible();
      await shot(page, `selector-${shownAgent}`);
    }
  );
  await search.fill("");
  await page.keyboard.press("Escape");
  await expect(list).toBeHidden();
  await agent.click();
  // Typed into at once with a keyboard; on a phone its search waits for a tap, so no keyboard covers the list.
  if (test.info().project.name === "phone") {
    await expect(page.getByLabel("Search models")).not.toBeFocused();
    await page.getByLabel("Search models").click();
  } else {
    await expect(page.getByLabel("Search models")).toBeFocused();
  }
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(agent).toHaveText("Sonnet 5.5");
  // On a phone a model picked stays open, for its effort and account under the list; Escape (or a tap away) closes it.
  const phone = test.info().project.name === "phone";
  if (phone) {
    await expect(page.getByLabel("Sonnet 5.5 details")).toBeVisible();
    await page.keyboard.press("Escape");
  }
  await expect(list).toBeHidden();
  expect(
    await agent.evaluate((el) => getComputedStyle(el).outlineStyle),
    "focus ring back on its button"
  ).toBe("solid");
  await agent.click();
  await page.getByRole("option", { name: "Opus 5.5" }).click();
  if (phone) {
    await page.mouse.click(5, 5);
  }
  await expect(list).toBeHidden();
  await expect(agent).toHaveText("Opus 5.5");
  // Permissions: each choice with what it means under it; Unrestricted shows orange on its button.
  const permissions = page.getByRole("combobox", { name: "Permissions" });
  await permissions.click();
  await expect(page.getByRole("option", { name: UNRESTRICTED })).toBeVisible();
  await shot(page, "selector-permissions");
  await page.getByRole("option", { name: UNRESTRICTED }).click();
  await expect(permissions).toHaveText("Unrestricted");
  await shot(page, "new-task-unrestricted");
  await permissions.click();
  await page.getByRole("option", { name: AUTO }).click();
  // On a phone the picks row fades only at an end that hides a pick: the far end at first, the near one scrolled through.
  if (test.info().project.name === "phone") {
    const row = permissions.locator("..");
    const mask = () => row.evaluate((el) => getComputedStyle(el).maskImage);
    expect(await mask()).toContain("to left");
    await row.evaluate((el) => el.scrollTo({ left: el.scrollWidth }));
    await expect.poll(mask).toContain("to right");
    await expect.poll(mask).not.toContain("transparent)");
    await row.evaluate((el) => el.scrollTo({ left: 0 }));
  }
  // A project folder added from the home's folders, a level at a time.
  await page.getByRole("combobox", { name: "Project" }).click();
  await page.getByRole("option", { name: "Add folder" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a folder" });
  await dialog.getByRole("button", { name: "Code" }).click();
  await expect(dialog.getByText("~/Code", { exact: true })).toBeVisible();
  await shot(page, "add-folder");
  await dialog.getByRole("button", { name: "Cancel" }).click();

  await page.goto("/");
  await openTask(page, ADD_DARK_MODE, "Acme Web");
  await expect(
    page.getByRole("main").getByText("Keep the old toggle in the header?")
  ).toBeVisible();
  await shot(page, "task-ask");

  await page.goto("/");
  await openTask(page, ADD_THE_APPEARANCE, "Billing");
  await expect(
    page.getByRole("main").getByText("Allow this command?")
  ).toBeVisible();
  await shot(page, "task-approval");
  // Every choice in view as the card opens, whatever the command's length: only the command folds or scrolls.
  await choicesSeen(page);
  // A long command shows its first lines until opened; opened, its lines scroll in their box, the choices stay.
  const fold = page.getByRole("button", { name: "Show all 10 lines" });
  // On touch, a finger's 44 px to hit it by, around the same small words.
  if (test.info().project.name === "phone") {
    const hit = await fold.evaluate((el) =>
      Number.parseFloat(getComputedStyle(el, "::before").height)
    );
    expect(hit, "the tap area").toBeGreaterThanOrEqual(44);
  }
  await fold.click();
  await expect(page.getByRole("main").getByText(ECHO_DONE)).toBeAttached();
  await expect(page.getByRole("button", { name: "Show less" })).toBeVisible();
  await choicesSeen(page);

  // A command's line is shown as it runs: one line, scrolled sideways, never wrapped into what reads as two.
  await page.goto("/");
  await openTask(
    page,
    REBUILD_THE_SEARCH,
    "Quarterly infrastructure migration and the observability rewrite"
  );
  const block = page.locator("section[aria-label=Ask] pre");
  await expect(block).toContainText("Search::Index.rebuild!");
  const shape = await block.evaluate((el) => ({
    wide: el.scrollWidth > el.clientWidth,
    height: el.clientHeight,
    line: Number.parseFloat(getComputedStyle(el).lineHeight),
  }));
  expect(shape.wide, "the line scrolls sideways").toBe(true);
  expect(shape.height, "one line high").toBeLessThan(shape.line * 1.5);
  await shot(page, "task-approval-wide");

  await page.goto("/");
  await openTask(page, FIX_THE_FLAKY, "Acme Web");
  await expect(
    page.getByRole("main").getByText(RUNNING_THE_WHOLE_SUITE)
  ).toBeVisible();
  // What the user wrote meanwhile, queued for after its turn, in the tab behind the box.
  await expect(page.getByRole("region", { name: "Queued" })).toContainText(
    "Then open a PR against main, and link it in the ticket."
  );
  await shot(page, "task-working");
  // On touch, a finger's 44 px for each of a row's buttons.
  if (test.info().project.name === "phone") {
    const queue = page.getByRole("region", { name: "Queued" });
    await inTurn(await queue.getByRole("button").all(), async (queued) => {
      const hit = await queued.evaluate((el) =>
        Math.max(
          el.getBoundingClientRect().height,
          Number.parseFloat(getComputedStyle(el, "::before").height) || 0
        )
      );
      expect(
        hit,
        `${(await queued.getAttribute("aria-label")) ?? (await queued.textContent())}'s tap area`
      ).toBeGreaterThanOrEqual(44);
    });
  }
  // Stop's key, on hover (a pointer's only: touch has no hover).
  if (test.info().project.name !== "phone") {
    await page.getByRole("button", { name: "Stop" }).hover();
    await expect(page.getByText(STOP_CTRL)).toBeVisible();
    await shot(page, "tooltip-stop");
    await page.mouse.move(0, 0);
  }

  // A lead's workers, opened under it on their branch; a worker's page names its lead.
  await page.goto("/");
  await showWorkspace(page, "Zero");
  await page
    .getByRole("button", { name: "Show Ship the web slice's workers" })
    .click();
  await expect(
    page
      .getByRole("list", { name: "Ship the web slice's workers" })
      .getByRole("link")
  ).toHaveCount(3);
  await shot(page, "workers");
  // Where the lead stands, in the card its row shows while the pointer rests on it.
  if (test.info().project.name !== "phone") {
    await page.mouse.move(700, 400);
    await page
      .getByRole("navigation", { name: "Tasks" })
      .locator('a[href="/t/s-lead"]')
      .hover();
    await expect(page.locator("[data-peek]")).toContainText(
      "Waiting on the Beta daemon"
    );
    await shot(page, "peek");
    await page.mouse.move(700, 400);
  }
  await page.getByRole("link", { name: BETA_DAEMON_START }).click();
  await expect(
    page.getByRole("heading", { name: BETA_DAEMON_END })
  ).toBeVisible();
  await shot(page, "worker");
  // Stopped with a message queued: held, with Send to let it go on.
  await page.goto("/");
  await openTask(page, RENAME_THE_BILLING, "Billing");
  const held = page.getByRole("region", { name: "Queued" });
  await expect(held.getByRole("heading", { name: "Held" })).toBeVisible();
  await expect(held).toContainText("Keep the old names as views");
  if (test.info().project.name === "phone") {
    const hit = await held
      .getByRole("button", { name: "Send", exact: true })
      .evaluate((el) => el.getBoundingClientRect().height);
    expect(hit, "Send's tap area").toBeGreaterThanOrEqual(44);
  }
  // The ask card's foot tucks behind the strip, inside its sides: none of the card shows beside it.
  const card = must(
    await page.getByRole("region", { name: "Ask" }).boundingBox(),
    "The ask card's box"
  );
  const below = must(await held.boundingBox(), "The held strip's box");
  expect(card.x, "the card's left side inside the strip's").toBeGreaterThan(
    below.x
  );
  expect(
    card.x + card.width,
    "the card's right side inside the strip's"
  ).toBeLessThan(below.x + below.width);
  await shot(page, "queue-held");
  // A command it asked the user to run, running: a small terminal of its output so far, with Stop.
  await expect(
    page.getByRole("region", { name: "Ask" }).getByLabel("Output")
  ).toContainText("rename_table");
  await shot(page, "run-running");
  // The archive: newest first, a lead's own closed workers folded under it, the rest together.
  await page.goto("/archived");
  // Any count: the flow, run first on the same mock, archives workers of its own.
  await page.getByRole("button", { name: WORKERS_OF_AN_OPEN }).click();
  await expect(
    page.getByRole("list", { name: "Archived tasks" })
  ).toContainText("Spike: relay over QUIC");
  await shot(page, "archived");
  if (test.info().project.name === "phone") {
    const hit = await page
      .getByRole("button", { name: UNARCHIVE })
      .first()
      .evaluate((el) =>
        Number.parseFloat(getComputedStyle(el, "::before").height)
      );
    expect(hit, "Unarchive's tap area").toBeGreaterThanOrEqual(44);
  }
  await page.goto("/t/s-lead");
  // Its issues' board over the conversation: the strip, then opened with a row's steps.
  const issues = page.getByRole("region", { name: "Issues" });
  await expect(issues).toContainText("1 of 5 done");
  await shot(page, "issues");
  await issues.getByRole("button", { name: SHOW_THE_ISSUES }).click();
  await issues.getByRole("button", { name: "WEB-12", exact: true }).click();
  await expect(issues.getByRole("listitem")).toHaveCount(1);
  await shot(page, "issues-board");
  await issues.getByRole("button", { name: HIDE_THE_ISSUES }).click();
  await page.evaluate(() => localStorage.removeItem("zero.opened"));

  // Every task's asks on one page: the first opened, the rest in rows; a run ask, opened, shows its command.
  await page.goto("/");
  await page.getByRole("link", { name: INBOX }).click();
  const inbox = page.getByRole("region", { name: "Waiting on you" });
  await expect(
    inbox.getByRole("heading", { name: "Keep the old toggle in the header?" })
  ).toBeVisible();
  await shot(page, "inbox");
  await inbox.getByRole("button", { name: GH_PR_CHECKS }).click();
  await expect(
    inbox.locator("pre", { hasText: "gh pr checks 151" })
  ).toBeVisible();
  await shot(page, "inbox-run");

  await page.goto("/");
  await openTask(page, TIDY_THE_README, "Home");
  await expect(
    page.getByRole("main").getByText(INSTALL_STEPS_ARE_THREE)
  ).toBeVisible();
  await expect(page.locator("[data-user] img")).toBeVisible();
  await shot(page, "task-done");
  // Archive, from the task's menu: asked first.
  await page.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Archive" }).click();
  await expect(page.getByRole("dialog")).toContainText(
    "Archive “Tidy the README”?"
  );
  await shot(page, "archive-ask");
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  // An image attached, kept on the Mac: its thumbnail above the words.
  await page.locator("input[type=file]").setInputFiles({
    name: "sketch.png",
    mimeType: "image/png",
    buffer: png(400, 300),
  });
  await expect(
    page
      .getByRole("list", { name: "Attached" })
      .getByRole("img", { name: "sketch.png" })
  ).toBeVisible();
  await page.getByLabel("Message").fill("Like this, but wider");
  await shot(page, "composer-image");

  // A reply's Markdown as it streams in: an opened ** or ` reads as bold or code at once, never as the marks
  // themselves, which would vanish when closed and shift the line; a link or an image still coming is its words
  // alone, never a link to nowhere or a broken image.
  // Replies from earlier runs (the mock keeps them) are skipped: only the one this message gets is read.
  await page.goto("/");
  await openTask(page, WRITE_THE_RELEASE_NOTES, "Writing");
  await expect(
    page.getByRole("main").getByText("Written in CHANGES.md.")
  ).toBeVisible();
  // One issue: the strip is its row, and it leaves the first message clear.
  const solo = page.getByRole("region", { name: "Issues" });
  await expect(solo).toContainText("Read it before the tag");
  // Scrolled to the top: other projects' replies on the shared mock make it long.
  await page
    .locator("[data-user]")
    .first()
    .evaluate((el) => {
      const scroller = el.closest(".overflow-y-auto");
      if (!scroller) {
        throw new Error("The first message has no scroller");
      }
      scroller.scrollTo(0, 0);
    });
  const strip = must(await solo.boundingBox(), "The issue strip's box");
  const first = must(
    await page.locator("[data-user]").first().boundingBox(),
    "The first message's box"
  );
  expect(
    strip.y + strip.height,
    "the first message clear of the strip"
  ).toBeLessThan(first.y);
  await shot(page, "issue-solo");
  const earlier = await page
    .locator(".prose-zero", { hasText: HERE_IS })
    .count();
  await page.getByLabel("Message").fill("markdown please");
  await page.getByRole("button", { name: "Send" }).click();
  const seen = await streamed(page, "Here is", "Done.", earlier);
  expect(seen.length, "seen while streaming").toBeGreaterThan(3);
  expect(marks(seen), "marks shown as text").toEqual([]);
  expect(
    seen.filter((t) => HTTPS_EXAMPLE_COM_GUIDE.test(t)),
    "a link or image to nowhere"
  ).toEqual([]);

  // Later: open notes first, a done one faded at the foot, an agent's suggestions folded under theirs; then one in full.
  await page.goto("/later");
  const later = page.getByRole("list", { name: "Later" });
  await expect(
    later.getByRole("link", { name: REWORK_THE_INVOICES_EXPORT })
  ).toBeVisible();
  await page.getByRole("button", { name: SUGGESTED_BY_AGENTS }).click();
  await shot(page, "later");
  await later.getByRole("link", { name: REWORK_THE_INVOICES_EXPORT }).click();
  await expect(
    page.getByRole("heading", { name: "Rework the invoices export" })
  ).toBeVisible();
  await shot(page, "later-item");
});

// The workspace a task is in, shown from the rail on a wider screen (its sidebar lists that workspace's tasks only); a
// phone has no rail and lists them all.
async function showWorkspace(page: Page, name: string) {
  if (test.info().project.name !== "phone") {
    await page
      .getByRole("navigation", { name: "Places" })
      .getByRole("button", { name, exact: true })
      .click();
  }
}

async function openTask(page: Page, name: RegExp, workspace: string) {
  await showWorkspace(page, workspace);
  await page.getByRole("link", { name }).click();
}

// Allow, Deny and Deny and stop each whole on screen: inside the viewport, and seen there (their top and bottom
// edges not clipped by the card's scroll or covered by the composer).
async function choicesSeen(page: Page) {
  const viewport = must(page.viewportSize(), "The viewport");
  await inTurn(["Allow", "Deny", "Deny and stop"], async (name) => {
    const button = page.getByRole("button", { name, exact: true });
    const box = must(await button.boundingBox(), `${name}'s box`);
    expect(box.y, `${name} below the top`).toBeGreaterThanOrEqual(0);
    expect(box.y + box.height, `${name} above the bottom`).toBeLessThanOrEqual(
      viewport.height
    );
    const seen = await button.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return [r.top + 2, r.bottom - 2].every((y) =>
        el.contains(document.elementFromPoint(r.left + r.width / 2, y))
      );
    });
    expect(seen, `${name} in view`).toBe(true);
  });
}

// From anywhere but this machine (the console), zerod takes no code: the page says to open its pair link.
test("the console's pairing", async ({ page, baseURL }) => {
  await page.route("http://console.test/**", async (route) =>
    route.fulfill({
      response: await route.fetch({
        url: route
          .request()
          .url()
          .replace("http://console.test", must(baseURL, "The base URL")),
      }),
    })
  );
  await page.goto("http://console.test/");
  await expect(
    page.getByRole("heading", { name: "Pair this browser with Zero" })
  ).toBeVisible();
  await expect(
    page.getByText(
      "It prints two links. Open the one to console.withzero.dev in this browser. It works once, for 5 minutes."
    )
  ).toBeVisible();
  await expect(page.getByLabel("Pairing code")).toHaveCount(0);
  await shot(page, "pairing-console");
});

// Settings › Accounts and its dialogs, and New task on a zerod with no account yet (the mock's accounts hidden from
// that page's socket). Every sign-in started here is cancelled, so the shared mock is left as it was.
test("accounts", async ({ page }) => {
  await page.clock.setFixedTime(
    (await (await fetch(`${mock}/now`)).json()).epoch
  );
  await page.goto("/settings/accounts");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  const claude = page.getByRole("region", { name: "Claude" });
  await expect(claude.getByText("you@work.example")).toBeVisible();
  await expect(claude.getByText("Default", { exact: true })).toBeVisible();
  await shot(page, "accounts");
  await claude.getByRole("button", { name: "Add account" }).click();
  await expect(
    page.getByRole("menuitem", { name: "Anthropic API key" })
  ).toBeEnabled();
  await shot(page, "accounts-add");
  await page.getByRole("menuitem", { name: "Sign in with Claude" }).click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByRole("link", { name: "Open Claude's sign-in page" })
  ).toBeVisible();
  await shot(page, "sign-in-claude");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await claude.getByRole("button", { name: "Add account" }).click();
  await page.getByRole("menuitem", { name: "Use a long-lived token…" }).click();
  await expect(dialog.getByLabel("Name")).toBeFocused();
  await shot(page, "sign-in-name");
  await dialog.getByRole("button", { name: "Continue" }).click();
  await expect(
    dialog.getByLabel("2. Paste the code Claude shows.")
  ).toBeVisible();
  await shot(page, "sign-in-token");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await page
    .getByRole("region", { name: "Codex" })
    .getByRole("button", { name: "Add account" })
    .click();
  await page.getByRole("menuitem", { name: "Sign in with ChatGPT" }).click();
  await expect(dialog.getByLabel("Code to type")).toHaveText("WXYZ-12345");
  await shot(page, "sign-in-codex");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await page
    .getByRole("region", { name: "OpenCode" })
    .getByRole("button", { name: "Add account" })
    .click();
  await page.getByRole("menuitem", { name: "OpenCode Go key" }).click();
  await expect(dialog.getByLabel("Key")).toBeVisible();
  await shot(page, "sign-in-key");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await claude
    .getByRole("button", { name: "More for you@home.example" })
    .click();
  await page.getByRole("menuitem", { name: "Remove" }).click();
  await expect(dialog.getByRole("heading")).toHaveText(
    "Remove you@home.example?"
  );
  await shot(page, "accounts-remove");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(claude.getByText("Signing in…")).toHaveCount(0);

  const fresh = await page.context().newPage();
  await fresh.routeWebSocket(WS_PATH, (socket) => {
    const server = socket.connectToServer();
    server.onMessage((message) => {
      const parsed = JSON.parse(String(message));
      if (parsed.result?.signins) {
        parsed.result = { ...parsed.result, signins: [], defaults: {} };
      }
      socket.send(JSON.stringify(parsed));
    });
  });
  await fresh.clock.setFixedTime(
    (await (await fetch(`${mock}/now`)).json()).epoch
  );
  await fresh.goto("/new");
  await expect(fresh.getByText("An account for an agent")).toBeVisible();
  await fresh.screenshot({
    animations: "disabled",
    path: `${dir}/first-run-${test.info().project.name}.png`,
  });
  // No agent has an account: each one's models are listed, off, saying why on hover.
  await fresh.getByRole("combobox", { name: "Model" }).click();
  const codex = fresh
    .getByRole("group", { name: "Codex" })
    .getByRole("option")
    .first();
  await expect(codex).toHaveAttribute("aria-disabled", "true");
  await expect(codex).toHaveAttribute(
    "title",
    "No Codex account yet: add one in Agents"
  );
  await fresh.keyboard.press("Escape");
  await fresh.goto("/settings/accounts");
  await expect(fresh.getByText("None yet")).toHaveCount(3);
  await fresh.screenshot({
    animations: "disabled",
    path: `${dir}/accounts-none-${test.info().project.name}.png`,
  });
});

// The model selector with many models and a long name (MOCK_STRESS=1 on the mock): the list scrolls, the name is cut
// with its whole in the title, and nothing in the details moves.
test("model selector under stress", async ({ page }) => {
  test.skip(!process.env.MOCK_STRESS, "the stress mock's");
  await page.goto("/");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible();
  await page.goto("/new");
  await page.getByRole("combobox", { name: "Model", exact: true }).click();
  await expect(
    page.getByRole("group", { name: "OpenCode" }).getByRole("option")
  ).not.toHaveCount(1);
  await page
    .getByRole("group", { name: "OpenCode" })
    .getByRole("option")
    .last()
    .scrollIntoViewIfNeeded();
  await shot(page, "selector-stress");
  await page.getByLabel("Search models").fill("unusually");
  await page.keyboard.press("ArrowDown");
  await expect(page.getByLabel(AN_UNUSUALLY_LONG_MODEL)).toBeVisible();
  await shot(page, "selector-long");
});

// Settings' pages, as the mock seeds them; on a phone, Settings opens on its list. Dialogs are opened and cancelled, so
// the shared mock is left as it was.
test("settings", async ({ page, isMobile }) => {
  await page.clock.setFixedTime(
    (await (await fetch(`${mock}/now`)).json()).epoch
  );
  await page.goto("/settings");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  if (isMobile) {
    await expect(page.getByRole("list", { name: "Settings" })).toBeVisible();
    await shot(page, "settings");
  } else {
    await expect(
      page.getByRole("navigation", { name: "Settings" })
    ).toBeVisible();
  }
  const dialog = page.getByRole("dialog");
  await inTurn(
    [
      "inbox",
      "agents",
      "devices",
      "mcp",
      "workspaces",
      "github",
      "linear",
      "slack",
    ],
    async (name) => {
      await page.goto(`/settings/${name}`);
      await expect(page.locator("[aria-busy=true]")).toHaveCount(0);
      await expect(
        page.getByRole("main").getByRole("list").first()
      ).toBeVisible();
      // Inbox's Notifications don't wait on zerod: its Answers do.
      if (name === "inbox") {
        await expect(page.getByText("Undo an answer")).toBeVisible();
      }
      if (name === "agents") {
        await page.getByRole("button", { name: "Show" }).click();
      }
      await shot(page, `settings-${name}`);
    }
  );
  // Notifications in each of Chrome's answers (headless Chromium says "denied" whatever it's granted, so it's stood in
  // for): not asked yet, Allow…; allowed, a switch. Blocked is the shot above.
  await page.addInitScript(() => {
    const state = () => sessionStorage.getItem("shot.permission") ?? "default";
    Object.defineProperty(Notification, "permission", { get: state });
  });
  await inTurn(
    [
      ["default", "settings-inbox-ask", "button"],
      ["granted", "settings-inbox-on", "switch"],
    ] as const,
    async ([permission, name, control]) => {
      await page.evaluate(
        (p) => sessionStorage.setItem("shot.permission", p),
        permission
      );
      await page.goto("/settings/inbox");
      await expect(
        page.getByRole(control, {
          name: control === "button" ? "Allow…" : "Show notifications",
        })
      ).toBeVisible();
      await shot(page, name);
    }
  );
  await page.goto("/settings/mcp");
  await page.getByRole("button", { name: "More for CVE lookup" }).click();
  await page.getByRole("menuitem", { name: "Edit" }).click();
  await expect(dialog.getByLabel("Command")).toBeVisible();
  await shot(page, "settings-mcp-edit");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await page.goto("/settings/slack");
  await page.getByRole("button", { name: "Connect Slack" }).click();
  await expect(dialog.getByRole("link", { name: "Open Slack" })).toBeVisible();
  await shot(page, "settings-slack-connect");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await page.goto("/settings/devices");
  await page.getByRole("button", { name: "Add device" }).click();
  await expect(
    dialog.getByRole("img", { name: "QR code of the link" })
  ).toBeVisible();
  await shot(page, "settings-devices-add");
  await dialog.getByRole("button", { name: "Done" }).click();
});

// An account change asked for through the relay: answered here with its 5 minutes, and read-only as a page through the
// relay (the checks' switch). Answered Don't allow at the end, so the shared mock has none waiting.
test("inbox-allow", async ({ page }) => {
  await page.clock.setFixedTime(
    (await (await fetch(`${mock}/now`)).json()).now
  );
  const { result } = await (
    await fetch(`${mock}/op`, {
      method: "POST",
      body: JSON.stringify({ op: "mockAllowAsk" }),
    })
  ).json();
  const title = "Allow changing your Zero account's password?";
  await page.goto(`/inbox?ask=${result.id}`);
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  const inbox = page.getByRole("region", { name: "Waiting on you" });
  const heading = inbox.getByRole("heading", { name: title });
  if (!(await heading.isVisible().catch(() => false))) {
    await inbox.getByRole("button", { name: title }).last().click();
  }
  await expect(heading).toBeVisible();
  await shot(page, "inbox-allow");
  await page.evaluate(() => localStorage.setItem("zero.checks.relayed", "1"));
  await page.reload();
  if (!(await heading.isVisible().catch(() => false))) {
    await inbox.getByRole("button", { name: title }).last().click();
  }
  await expect(
    inbox.getByText("Answer this in Zero on the machine itself.")
  ).toBeVisible();
  await shot(page, "inbox-allow-relayed");
  await page.evaluate(() => localStorage.removeItem("zero.checks.relayed"));
  // Its time run out, before zerod takes it away: "Ended", its rows off.
  const { now } = await (await fetch(`${mock}/now`)).json();
  await page.clock.setFixedTime(now + 301_000);
  await page.reload();
  if (!(await heading.isVisible().catch(() => false))) {
    await inbox.getByRole("button", { name: title }).last().click();
  }
  await expect(inbox.getByRole("timer")).toHaveText("Ended");
  await shot(page, "inbox-allow-ended");
  await page.clock.setFixedTime(now);
  await page.reload();
  if (!(await heading.isVisible().catch(() => false))) {
    await inbox.getByRole("button", { name: title }).last().click();
  }
  await inbox.getByRole("button", { name: "Don't allow" }).click();
  await expect(heading).toHaveCount(0);
});

// Scratchpads: the list (a phone's page of its own), a pad read, then written; the seeds' Work folder open.
test("pads", async ({ page, isMobile }) => {
  await page.clock.setFixedTime(
    (await (await fetch(`${mock}/now`)).json()).epoch
  );
  await page.goto("/pads");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  const list = page.getByRole("list", { name: "Scratchpads" });
  await list.getByRole("button", { name: "Work", exact: true }).click();
  await expect(
    list.getByRole("link", { name: "Launch plan", exact: true })
  ).toBeVisible();
  if (isMobile) {
    await shot(page, "pads-list");
  }
  await list.getByRole("link", { name: "Launch plan", exact: true }).click();
  const article = page.getByRole("main").locator("article");
  await expect(article.getByText("Who reviews the copy?")).toBeVisible();
  await shot(page, "pads");
  await article.getByRole("button", { name: "Edit" }).click();
  await expect(article.getByLabel("Markdown")).toBeFocused();
  await shot(page, "pads-edit");
  await article.getByRole("button", { name: "Done" }).click();
  // Search with nothing found.
  if (isMobile) {
    await page.goto("/pads");
  }
  await page.getByRole("searchbox", { name: "Search" }).fill("zzz");
  await expect(list.getByText("No matches")).toBeVisible();
  await shot(page, "pads-search-none");
});

// A task's menu (task-menu.tsx): open, its Status beside it with the current one marked, and Rename.
test("task menu", async ({ page }) => {
  await page.clock.setFixedTime(
    (await (await fetch(`${mock}/now`)).json()).epoch
  );
  await page.goto("/t/s-lead");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(
    page.getByRole("main").getByText("Three workers are on it")
  ).toBeVisible();
  await page.getByRole("button", { name: "More" }).click();
  await expect(page.getByRole("menuitem", { name: "Archive" })).toBeVisible();
  await shot(page, "task-menu");
  await page.getByRole("menuitem", { name: "Status", exact: true }).click();
  await expect(
    page.getByRole("menuitem", { name: "Blocked", exact: true })
  ).toBeVisible();
  await shot(page, "task-menu-status");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Rename task" }).click();
  await expect(page.getByRole("dialog").getByLabel("Name")).toBeFocused();
  await shot(page, "task-menu-rename");
  await page.keyboard.press("Escape");
  // A message's actions (message-menu.tsx): shown on hover, its menu open, under a finished answer.
  await page.goto("/t/s-notes");
  const answer = page
    .getByRole("main")
    .locator("[data-answer]", { hasText: "Written in CHANGES.md." });
  await answer.hover();
  await answer.getByRole("button", { name: "Message actions" }).click();
  await expect(
    page.getByRole("menuitem", { name: "Save to a scratchpad" })
  ).toBeVisible();
  await shot(page, "message-menu");
});

// A long pad scrolled, then Edit: the text stays where it was. Wider, the sidebar as its icons, a pad's name beside it.
test("pads long", async ({ page, isMobile }) => {
  await page.clock.setFixedTime(
    (await (await fetch(`${mock}/now`)).json()).epoch
  );
  await page.goto("/pads/p6long");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  const article = page.getByRole("main").locator("article");
  await expect(
    article.getByRole("heading", { name: "Wednesday" })
  ).toBeAttached();
  await article.evaluate((el) =>
    (
      (el.parentElement as HTMLElement).closest(
        ".overflow-y-auto"
      ) as HTMLElement
    ).scrollTo(0, 700)
  );
  await shot(page, "pads-long");
  // Clicked where it is, scrolled away (a click would scroll it into view first).
  await article.getByRole("button", { name: "Edit" }).dispatchEvent("click");
  await expect(article.getByLabel("Markdown")).toBeFocused();
  await shot(page, "pads-long-edit");
  await article.getByRole("button", { name: "Done" }).click();
  if (isMobile) {
    return;
  }
  const edge = page.getByRole("separator", { name: "Sidebar width" });
  await edge.press("Enter");
  await edge.blur();
  const list = page.getByRole("list", { name: "Scratchpads" });
  await list.getByRole("link", { name: "Field notes" }).hover();
  // Its name beside it: a fourth "Field notes" (the row's, the page's two titles, the tooltip's).
  await expect(page.getByText("Field notes", { exact: true })).toHaveCount(4);
  await shot(page, "pads-icons");
});

// What Zero answers, changed on its way to the page: the pad list and the Trash given, or held back.
async function answers(
  page: Page,
  change: (result: Record<string, unknown>) => Record<string, unknown> | null
) {
  await page.routeWebSocket(WS_PATH, (ws) => {
    const server = ws.connectToServer();
    server.onMessage((message) => {
      const reply = JSON.parse(String(message)) as { result?: unknown };
      const result =
        reply.result && typeof reply.result === "object"
          ? (reply.result as Record<string, unknown>)
          : null;
      if (!(result && ("pads" in result || "sections" in result))) {
        return ws.send(message);
      }
      const changed = change(result);
      if (changed) {
        ws.send(JSON.stringify({ ...reply, result: changed }));
      }
    });
  });
}

// No scratchpads; only the Trash's (held open); and the skeletons while the list and a pad are on their way.
test("pads empty", async ({ page, isMobile }) => {
  const trashed = {
    id: "t1",
    title: "Old plan",
    folder: "Work",
    workspace: "zero",
    updated: 0,
    link: "zero://pad/t1",
  };
  let trash: unknown[] = [];
  await answers(page, (r) => {
    if ("folders" in r) {
      return { pads: [], folders: [] };
    }
    return "pads" in r ? { pads: trash } : r;
  });
  await page.goto("/pads");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(
    page.getByRole("heading", { name: "No scratchpads yet" })
  ).toBeVisible();
  await shot(page, "pads-empty");
  trash = [trashed];
  await page.reload();
  if (isMobile) {
    await expect(page.getByRole("button", { name: "Trash" })).toBeDisabled();
  } else {
    await expect(
      page.getByRole("heading", { name: "No scratchpads", exact: true })
    ).toBeVisible();
  }
  await shot(page, "pads-trash-only");
});

test("pads loading", async ({ page }) => {
  await answers(page, () => null);
  await page.goto("/pads/p1plan");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(
    page.getByText("Loading the scratchpad", { exact: true })
  ).toBeAttached();
  await shot(page, "pads-loading");
});

// The whole network: this Mac's tasks, then each other Mac's under its own workspaces. The mock links two (off
// otherwise): Mac mini streams here, Studio is away. Then a task of each, and Mac mini's ask in the Inbox.
test("network", async ({ page, isMobile }) => {
  const macs = (on: boolean) =>
    fetch(`${mock}/op`, {
      method: "POST",
      body: JSON.stringify({ op: "mockMacs", on }),
    });
  await page.clock.setFixedTime(
    (await (await fetch(`${mock}/now`)).json()).epoch
  );
  await page.goto("/");
  await page.getByLabel("Pairing code").fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  try {
    await macs(true);
    const tasks = page.getByRole("navigation", { name: "Tasks" });
    const mini = tasks.getByRole("list", { name: "Mac mini", exact: true });
    await expect(
      mini.getByRole("link", { name: BUILD_THE_RELEASE_CANDIDATE })
    ).toBeVisible();
    await expect(
      tasks.getByRole("list", { name: "Mac mini › Website" }).getByRole("link")
    ).toHaveCount(2);
    await expect(tasks.getByText(OFFLINE_SINCE)).toBeVisible();
    // Studio, away, names no workspaces: its tasks flat under its name, no label.
    await expect(
      tasks
        .getByRole("list", { name: "Studio", exact: true })
        .getByRole("heading")
    ).toHaveCount(0);
    await shot(page, "network");
    // A machine's label folds its tasks, kept across a reload.
    await tasks.getByRole("button", { name: MAC_MINI }).click();
    await expect(mini).toBeHidden();
    await page.reload();
    await expect(tasks.getByRole("button", { name: MAC_MINI })).toHaveAttribute(
      "aria-expanded",
      "false"
    );
    await shot(page, "network-folded");
    await tasks.getByRole("button", { name: MAC_MINI }).click();
    await expect(mini).toBeVisible();
    if (!isMobile) {
      const edge = page.getByRole("separator", { name: "Sidebar width" });
      await edge.press("Enter");
      await edge.blur();
      await shot(page, "network-icons");
      await edge.press("Enter");
      await edge.blur();
    }
    await mini.getByRole("link", { name: BUILD_THE_RELEASE_CANDIDATE }).click();
    await expect(
      page.getByText("Building now; the smoke checks run after.")
    ).toBeVisible();
    await shot(page, "network-task");
    // Queued by its suffixed id, as zerod forwards it to that Mac (its turn still running).
    await page.getByLabel("Message").fill("Ship it when the checks pass.");
    await page.getByLabel("Message").press("Enter");
    const queued = async () =>
      (
        await (
          await fetch(`${mock}/op`, {
            method: "POST",
            body: JSON.stringify({ op: "recent", session: "m-build@a1b2c3d4" }),
          })
        ).json()
      ).result.conversation.queue?.map((q: { text: string }) => q.text);
    await expect.poll(queued).toContain("Ship it when the checks pass.");
    if (isMobile) {
      await page.goBack();
    }
    await tasks
      .getByRole("list", { name: "Studio", exact: true })
      .getByRole("link", { name: RENDER_THE_LAUNCH_VIDEO })
      .click();
    await expect(
      page.getByRole("heading", { name: "Studio is offline" })
    ).toBeVisible();
    await expect(page.getByLabel("Message")).toBeDisabled();
    await expect(page.getByLabel("Message")).toHaveAttribute(
      "placeholder",
      STUDIO_IS_OFFLINE_SINCE
    );
    await shot(page, "network-away");
    await page.goto("/inbox");
    await expect(
      page.getByText("· Mac mini").filter({ visible: true }).first()
    ).toBeVisible();
    await shot(page, "network-inbox");

    // Settings › Devices: one list, the Macs in it; Add a Mac inside Add device.
    await page.goto("/settings/devices");
    const rows = page.locator('ul[aria-label="In this network"] > li');
    await expect(rows.filter({ hasText: "Mac mini" })).toContainText(
      "Connected"
    );
    await expect(rows.filter({ hasText: "Studio" })).toContainText(
      "Not connected"
    );
    await expect(rows.first()).toContainText("This machine");
    await shot(page, "network-devices");
    await page.getByRole("button", { name: "Add device" }).click();
    const dialog = page.getByRole("dialog");
    const mac = dialog.getByRole("region", { name: "Add a machine" });
    const level = async () =>
      (
        await (
          await fetch(`${mock}/op`, {
            method: "POST",
            body: JSON.stringify({ op: "mockLevel" }),
          })
        ).json()
      ).result;
    // The link is made on Copy, at the level picked: Watch here, then Work for the link pasted.
    await page
      .context()
      .grantPermissions(["clipboard-read", "clipboard-write"]);
    await expect(mac.getByRole("radio", { name: "Work" })).toBeChecked();
    await mac.getByRole("radio", { name: "Watch" }).click();
    await mac.getByRole("button", { name: "Copy link" }).click();
    await expect(mac.getByRole("button", { name: "Copied" })).toBeVisible();
    expect(await level()).toBe("watch");
    expect(await page.evaluate(() => navigator.clipboard.readText())).toMatch(
      ZERO_PAIR
    );
    await expect(
      mac.getByText("Read only: it can't start or answer anything.")
    ).toBeVisible();
    // An arrow moves the pick, as radios do; the Watch link copied is withdrawn for a Work one at once.
    await mac.getByRole("radio", { name: "Watch" }).press("ArrowLeft");
    await expect(mac.getByRole("radio", { name: "Work" })).toBeChecked();
    await expect(mac.getByRole("radio", { name: "Work" })).toBeFocused();
    await expect(
      mac.getByText("Read and run tasks on this machine.")
    ).toBeVisible();
    await expect(mac.getByRole("button", { name: "Copy link" })).toBeEnabled();
    await expect.poll(level).toBe("work");
    await mac
      .getByLabel("Another machine's link")
      .fill("zero://pair?relay=wss%3A%2F%2Fr&mac=mac-air&key=K&code=1");
    // Done at the dialog's foot, under Add a Mac, always on screen; the body between scrolls to Next.
    const done = dialog.getByRole("button", { name: "Done" });
    await expect(done).toBeInViewport();
    expect(must(await done.boundingBox(), "Done's box").y).toBeGreaterThan(
      must(await mac.boundingBox(), "Add a Mac's box").y
    );
    await dialog
      .getByRole("button", { name: "Done" })
      .locator("xpath=../preceding-sibling::div[1]")
      .evaluate((body) => {
        body.scrollTop = body.scrollHeight;
        return body.scrollTop;
      });
    await expect(mac.getByRole("button", { name: "Next" })).toBeInViewport();
    await expect(done).toBeInViewport();
    await shot(page, "network-add");
    await mac.getByRole("button", { name: "Next" }).click();
    await expect(
      dialog.getByRole("heading", { name: "Check the code" })
    ).toBeVisible();
    await expect(dialog.getByLabel("The code")).toHaveText("482 913");
    await shot(page, "network-check");
    expect(await level()).toBe("work");
    await dialog.getByRole("button", { name: "Add", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    await expect(rows.filter({ hasText: "MacBook Air" })).toContainText(
      "Connected"
    );
    // The other Mac took this one's link: its pairing waits here too.
    await fetch(`${mock}/op`, {
      method: "POST",
      body: JSON.stringify({ op: "mockPairing" }),
    });
    const waiting = rows.filter({
      hasText: "Waiting for you to check its code",
    });
    await expect(waiting).toBeVisible();
    await shot(page, "network-waiting");
    await waiting.getByRole("button", { name: "Check" }).click();
    await expect(dialog.getByLabel("The code")).toHaveText("482 913");
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(waiting).toHaveCount(0);
    await rows
      .filter({ hasText: "MacBook Air" })
      .getByRole("button", { name: "More for MacBook Air" })
      .click();
    await expect(page.getByRole("menuitem", { name: "Rename" })).toHaveCount(0);
    await page.getByRole("menuitem", { name: "Remove" }).click();
    await page
      .getByRole("dialog")
      .getByRole("button", { name: "Remove" })
      .click();
    await expect(rows.filter({ hasText: "MacBook Air" })).toHaveCount(0);
    // A Mac removed: its tasks leave the list.
    await rows
      .filter({ hasText: "Mac mini" })
      .getByRole("button", { name: "More for Mac mini" })
      .click();
    await page.getByRole("menuitem", { name: "Remove" }).click();
    await page
      .getByRole("dialog")
      .getByRole("button", { name: "Remove" })
      .click();
    await expect(rows.filter({ hasText: "Mac mini" })).toHaveCount(0);
    await page.goto("/");
    await expect(
      tasks.getByRole("link", { name: BUILD_THE_RELEASE_CANDIDATE })
    ).toHaveCount(0);
    await expect(mini).toHaveCount(0);
  } finally {
    await macs(false);
  }
});

// A signed-in browser joins a machine of its account (lib/join.ts, the mock's join under zero.checks.join): the account
// server's answers routed here (the dev mock has none), one machine listed. The console's pairing page links to the
// sign-in; the account page offers Join; a wrong Secret Key is refused in place, the right one opens the tasks; then a
// request admitted on the machine, and one refused.
test("join", async ({ browser, baseURL }) => {
  const machine = {
    signing: "c2lnbmluZw==",
    noise: "bm9pc2U=",
    relay: "https://relay.example",
    mac: "a1b2c3d4e5f60718",
  };
  const replies: Record<string, unknown> = {
    ok: { ok: true },
    "get-session": {
      user: { id: "u1", email: "you@home.example" },
      session: { expiresAt: "2026-12-31T00:00:00Z", method: "password" },
    },
    "zero/devices": [machine],
    "passkey/list-user-passkeys": [],
  };
  const op = (body: object) =>
    fetch(`${mock}/op`, { method: "POST", body: JSON.stringify(body) });
  const fresh = async () => {
    const {
      viewport,
      colorScheme,
      locale,
      deviceScaleFactor,
      isMobile,
      hasTouch,
      userAgent,
    } = test.info().project.use;
    const context = await browser.newContext({
      viewport,
      colorScheme,
      locale,
      deviceScaleFactor,
      isMobile,
      hasTouch,
      userAgent,
      baseURL,
    });
    await context.addInitScript(() =>
      localStorage.setItem("zero.checks.join", "1")
    );
    await context.route(API_AUTH, (route) => {
      const path = new URL(route.request().url()).pathname.replace(
        "/api/auth/",
        ""
      );
      return path in replies
        ? route.fulfill({ json: replies[path] })
        : route.fulfill({ status: 404, json: {} });
    });
    return [context, await context.newPage()] as const;
  };

  // The console (not this machine): its pairing page links to the sign-in that joins.
  const [first, page] = await fresh();
  await page.route("http://console.test/**", async (route) =>
    route.request().url().includes("/api/auth/")
      ? route.fallback()
      : route.fulfill({
          response: await route.fetch({
            url: route
              .request()
              .url()
              .replace("http://console.test", must(baseURL, "The base URL")),
          }),
        })
  );
  await page.goto("http://console.test/");
  await expect(
    page.getByRole("link", { name: "Sign in to join your machines" })
  ).toBeVisible();
  await shot(page, "join-pairing");
  // It opens the account's sign-in form, not its sign-up (join.spec.ts opens /account#in on the real account server).
  await expect(
    page.getByRole("link", { name: "Sign in to join your machines" })
  ).toHaveAttribute("href", "/account#in");
  await page
    .getByRole("link", { name: "Sign in to join your machines" })
    .click();
  await expect(page).toHaveURL(HTTP_CONSOLE_TEST_ACCOUNT);

  // Signed in, paired with none: the machine's row offers Join.
  await page.goto("/account");
  const row = page
    .getByRole("main")
    .locator("li")
    .filter({ hasText: "a1b2c3d4" });
  await expect(row).toContainText("Not joined from this browser");
  await shot(page, "join-list");
  await row.getByRole("button", { name: "Join" }).click();
  await expect(
    page.getByRole("heading", { name: "Join a machine" })
  ).toBeVisible();
  await expect(page.getByText(THIS_PAGE_S_CODE)).toHaveCount(0);
  await shot(page, "join");
  const key = page.getByRole("textbox", { name: "Secret Key" });
  await key.fill("Z1-ABC");
  await page.getByRole("button", { name: "Join", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText(THAT_ISNT_A);
  await key.fill("Z1-222222-22222-22222-22222-22222");
  await page.getByRole("button", { name: "Join", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText(
    "That Secret Key doesn't open this machine's network"
  );
  await shot(page, "join-refused");
  await key.fill("z1-abcdef ghjkl mnpqr stvwx yz234");
  await page.getByRole("button", { name: "Join", exact: true }).click();
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible();
  await first.close();

  // By a request: the code shown large while the machine's user answers; admitted, in.
  const [second, asker] = await fresh();
  await asker.goto("/account");
  await asker
    .getByRole("main")
    .locator("li")
    .filter({ hasText: "a1b2c3d4" })
    .getByRole("button", { name: "Join" })
    .click();
  await asker.getByRole("button", { name: "Ask" }).click();
  await expect(asker.getByLabel("The code")).toHaveText("482 913");
  await expect(asker.getByRole("status")).toHaveText("Waiting for an answer…");
  await shot(asker, "join-asking");
  await op({ op: "mockJoinAnswer", ok: false });
  await expect(asker.getByRole("alert")).toHaveText(
    "The machine refused this browser"
  );
  await expect(asker.getByLabel("The code")).toHaveCount(0);
  await asker.getByRole("button", { name: "Ask" }).click();
  await expect(asker.getByLabel("The code")).toBeVisible();
  await op({ op: "mockJoinAnswer", ok: true });
  await expect(asker.getByRole("navigation", { name: "Tasks" })).toBeVisible();
  await second.close();
});
