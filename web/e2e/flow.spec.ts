import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { expect, type Locator, type Page, test } from "@playwright/test";
import { png } from "../mock/png";
import { inTurn } from "../src/lib/in-turn";
import { must } from "../src/lib/must";
import { marks, streamed } from "./streamed";
import { upTo } from "./wait";

const NEW_PAGE_CHUNK =
  /\/(?<chunk>assets\/new-[\w-]+\.js|src\/routes\/new\.tsx\?tsr-split)/u;
const NEW_PATH = /\/new$/u;
const TASK_PATH = /\/t\//u;
const ISNT_RIGHT = /isn't right/u;
const SECRET_KEY = /secret|key/iu;
const YES = /Yes/u;
const OF = / of /u;
const SHALL_I_GO_ON = /Shall I go on\?|Which one\?/u;
const DATA_IMAGE_JPEG_BASE = /^data:image\/jpeg;base64,/u;
const WORKERS = /workers$/u;
const PART_ONE = /Part one/u;
const PART_TWO = /Part two/u;
const PART_ONE_END = /Part one$/u;
const FRACTION_Z = /\.\d+Z$/u;
const INBOX = /^Inbox/u;
const SHOW_THE_ISSUES = /Show the issues/u;
const WEB_ID = /^WEB-/u;
const WRITING_THE_STRIP = /Writing the strip/u;
const MERGED = /Merged/u;
const WAIT = /Wait/u;
const S_WORKERS = /'s workers$/u;
const SHOW_HIDE = /^(?<verb>Show|Hide) /u;
const TRAILING_SLASH = /\/$/u;
const WORKER_TIME = /\d{1,2}:\d{2}(?<meridiem> [AP]M)? · 1 worker/u;
const A_SLOW_REPLY_WORD = /A slow reply: word1/u;
const PRINTF_OOPS = /printf 'oops/u;
const TRY_THE_BROKEN_ONE = /Try the broken one|printf 'oops/u;
const MODEL = /^Model/u;
const UNRESTRICTED = /^Unrestricted/u;
const AUTO = /^Auto/u;
const A_SLOW_REPLY_THE = /A slow reply: .* the end\./u;
const FILES_AND_FOLDERS = /Files and folders/u;
const SCRATCHPAD = /Scratchpad/u;
const REVIEW = /@review/u;
const SHIP_CHECK = /@ship-check/u;
const NIGHTLY_SWEEP = /@nightly-sweep/u;
const THE_END = /the end\./u;
const ACCOUNT = /^Account/u;
const M1_LONG = /^m1 of a long one$/u;
const READ_RELAY_LOGS = /Read the relay's logs/u;
const ANSWER_THE_RELAY_QUESTION = /Answer the relay question/u;
const LATER = /\/later$/u;
const GONE_FROM_ANOTHER_WINDOW = /Gone from another window/u;
const PICK_UP_ZERO_LATER =
  /^Pick up zero:\/\/later\/\w+: Write the relay's runbook/u;
const SUGGESTED_BY_AGENTS = /Suggested by agents/u;
const LOOK_AT_THE_RELAY = /Look at the relay's reconnects/u;
const SUGGESTED = /^Suggested /u;
const SAVED = /^Saved /u;
const WAIT_HERE_FOR_LATER = /Wait here for later/u;
const ADD_DARK_MODE = /Add dark mode/u;
const TIDY_THE_README = /Tidy the README/u;
const SETTINGS_ACCOUNTS = /\/settings\/accounts$/u;
const TRY_AGAIN_FOR_A = /\. Try again for a new page and code\.$/u;
const CLAUDE = /^Claude/u;
const MORE_FOR = /^More for /u;
const YOU_HOME_EXAMPLE = /^you@home\.example/u;
const RESETS_IN_MINUTES = /^Resets in 4\dm$/u;
const HOME = /^Home/u;
const MYTHOS = /Mythos 5\.2/u;
const SETTINGS_AGENTS = /\/settings\/agents$/u;
const ADVANCED = /^Advanced/u;
const WORKSPACES_NEW = /\/workspaces\/new$/u;
const LINEAR_EXAMPLE = /linear\.example/u;
const MANIFEST_JSON = /manifest_json=/u;
const ISNT_ON_A = /isn't on a relay/u;
const WORD_ON_WORD = /\S+ on \S+/u;
const TURNS_BY_DAY = /^Turns by day: /u;
const TURNS_SINCE_COUNTED_FROM = /turns? since|Counted from today/u;
const TURNS_BY_DAY_TURNS = /^Turns by day: \d+ turns since /u;
const TURNS_YOU_WORK_EXAMPLE =
  /^\d+ turns? · .+\n(?<line>.+\n)?you@work\.example: \d+/u;
const USAGE_LINES =
  /^5 h · 31% used · resets .+\nWeek · 86% used · resets .+$/u;
const ENDS_IN = /^Ends in [45]:\d\d$/u;
const ON_THE_MACHINE_ITSELF = /on the machine itself/u;
const PADS = /\/pads/u;
const INTRO = /^Intro\./u;
const CHECK_NOTES_INTRO_MORE = /^# Check notes\n\nIntro\.[\s\S]*More\.\n$/u;
const CHECK_NOTES_RENAMED = /Check notes renamed/u;
const UNTITLED = /^Untitled(?<number> \d+)?$/u;
const TEXT_FAINT = /text-faint/u;
const TEXT_INK = /text-ink/u;
const ZERO = /^\((?<count>\d+)\) Zero$/u;
const REPLIED = /^Replied/u;
const ASK_ID = /^ask-/u;
const INBOX_PATH = /\/inbox/u;
const ZERO_THE_USER_ASKED = /^Zero: The user asked for a status update/u;
const WAITING_FOR_A_MOMENT =
  /Waiting for (?<wait>a moment|\d+s) in Claude Code’s queue, behind “bun test --watch” \(running for/u;
const ITS_FILE_GOES_FILES =
  /Its (?<files>file goes|\d+ files go) with it\. If a file there has the same name, nothing moves\./u;
const ARCHIVED = /\/archived$/u;
const NEWS_EXAMPLE = /^news\.example$/u;
const CHROME_ON_THIS_MAC = /Chrome on this Mac.*Default/su;
const CHROME_ON_M1 = /Chrome on M1.*Default/su;
const SESSION_TASK_PATH = /\/t\/s-/u;

const mock = `http://127.0.0.1:${process.env.MOCK_PORT ?? 5198}`;

// The slice end to end, as the user does it: pair, start a task, find it in the list, open it, send it a message and
// watch the reply stream, answer its ask; then an approval, Stop, and a long conversation's earlier messages. Against
// zerod's fake agent (or the mock, which acts the same). One page for all: a pairing code works once.
// ZERO_CODE_FILE: the file zerod wrote its code to (`--code-file`), read as the user would.
const code =
  process.env.ZERO_CODE ??
  (process.env.ZERO_CODE_FILE
    ? readFileSync(process.env.ZERO_CODE_FILE, "utf8").trim()
    : "483920");
// What the run saw, for review beside the screens' shots: flow-<step>.png.
const shot = (shown: Page, step: string) =>
  shown.screenshot({
    animations: "disabled",
    path: `${process.env.SHOTS ?? "../build-dev/web/shots"}/flow-${step}.png`,
  });

test.describe.configure({ mode: "serial" });
let page: Page;
// /new's code, held back until the first New task is half typed.
let release: () => void = () => undefined;
const held = new Promise<void>((done) => {
  release = done;
  return release;
});
test.beforeAll(async ({ browser }) => {
  page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  // On the mock, the page's clock is the mock's.
  if (!process.env.ZERO_URL) {
    await page.clock.install({
      time: (await (await fetch(`${mock}/now`)).json()).now,
    });
  }
  await page.route(NEW_PAGE_CHUNK, async (route) => {
    await held;
    await route.continue();
  });
});
test.afterAll(() => page.close());

// A new task from its first message, opened: typed at once, as a fast typist does. The first time, /new's code is
// held back (above) until half the words are in: they go into home's box, which /new's then replaces, and the rest
// into /new's. None may be lost.
async function start(first: string) {
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "New task" })
    .click();
  const box = page.getByLabel("First message");
  const half = Math.ceil(first.length / 2);
  await box.pressSequentially(first.slice(0, half), { delay: 30 });
  release();
  await expect(page.locator("[data-home]")).toHaveCount(0);
  await box.pressSequentially(first.slice(half), { delay: 30 });
  await expect(page).toHaveURL(NEW_PATH);
  await expect(box).toHaveValue(first);
  await box.press("Enter");
  await expect(page).toHaveURL(TASK_PATH);
}

// Pair: a wrong code is refused in place, the right one opens the app; its proof is a key the page can't give away.
async function pairWithCode(tasks: Locator) {
  // ZERO_FROM: the page asked for on another name (http://127.0.0.1:<port>), sent on to its one name, ZERO_URL's.
  const from = process.env.ZERO_FROM;
  await page.goto(from ?? "/");
  if (from) {
    await expect(page).toHaveURL(new URL("/", process.env.ZERO_URL).href);
  }
  const field = page.getByLabel("Pairing code");
  // How to get a new code, as zerod says it (GET /pair, from job 23's zerod on): both commands, each to copy.
  const again = await page.request
    .get("/pair")
    .then((r) =>
      r.ok() && r.headers()["content-type"]?.includes("json") ? r.json() : null
    );
  if (from) {
    expect(again?.restart).toBeTruthy();
  }
  if (again) {
    await expect(page.getByText(again.restart, { exact: true })).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Copy the restart command" })
    ).toBeVisible();
    if (again.code) {
      await expect(page.getByText(again.code, { exact: true })).toBeVisible();
    }
    expect(JSON.stringify(again)).not.toContain(code);
  }
  await field.fill("000000");
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(page.getByRole("alert")).toContainText(ISNT_RIGHT);
  await field.fill(code);
  await page.getByRole("button", { name: "Pair" }).click();
  await expect(tasks).toBeVisible();

  // The proof is a key the page can't give away: its private half refuses every export, and no secret is stored.
  const kept = await page.evaluate(async () => {
    const db = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open("zero");
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    const key = await new Promise<{ privateKey: CryptoKey }>((resolve) => {
      const request = db.transaction("keys").objectStore("keys").get("browser");
      request.onsuccess = () => resolve(request.result);
    });
    const exports: string[] = [];
    await inTurn(["pkcs8", "jwk"] as const, async (format) => {
      exports.push(
        await crypto.subtle.exportKey(format, key.privateKey).then(
          () => "exported",
          (e: Error) => e.name
        )
      );
    });
    return {
      extractable: key.privateKey.extractable,
      exports,
      stored: Object.keys(localStorage),
    };
  });
  expect(kept.extractable).toBe(false);
  expect(kept.exports).toEqual(["InvalidAccessError", "InvalidAccessError"]);
  expect(kept.stored.filter((name) => SECRET_KEY.test(name))).toEqual([]);
}

test("pair, start, list, open, send, answer", async () => {
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  // Through a relay: zerod's pair link opened here (its query as the fragment), once; then all of it goes that way.
  const link = process.env.ZERO_PAIR_LINK;
  if (link) {
    await page.goto(`/#${link.split("?")[1]}`);
    await expect(tasks).toBeVisible();
    expect(await page.evaluate(() => location.hash)).toBe("");
  } else {
    await pairWithCode(tasks);
  }

  // Start: a first message in New task opens the task, and the agent answers it.
  await start("Say hello to the web");
  const [, id] = page.url().split("/t/");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Say hello to the web")
  ).toBeVisible();

  // List: the new task is in the sidebar; open it from there, after leaving it.
  const row = tasks.locator(`a[href="/t/${id}"]`);
  await expect(row).toBeVisible();
  await tasks.getByRole("link", { name: "New task" }).click();
  await row.click();
  await expect(
    page.getByRole("main").getByText("Fake reply to: Say hello to the web")
  ).toBeVisible();

  // Send: the message shows at once, and the reply streams in, word by word, before it is whole. Every length the
  // reply's text has is recorded in the page as it changes, so no step is missed between samples.
  await page.evaluate(() => {
    const seen: number[] = [];
    (window as any).lengths = seen;
    new MutationObserver(() => {
      const text =
        [...document.querySelectorAll(".prose-zero")].pop()?.textContent ?? "";
      if (
        text.startsWith("Fake reply to: How") &&
        seen.at(-1) !== text.length
      ) {
        seen.push(text.length);
      }
    }).observe(document.body, {
      subtree: true,
      childList: true,
      characterData: true,
    });
  });
  const message = page.getByLabel("Message");

  // The composer: the Mac's height while empty (about 100 pt: room for two lines and the send button's row); it grows with the words up to a cap, and the
  // button stays at its bottom-right.
  const form = page.locator("form", { has: message });
  const send = form.getByRole("button", { name: "Send" });
  const box = async () => {
    const f = must(await form.boundingBox(), "The composer's box");
    const b = must(await send.boundingBox(), "Send's box");
    return { height: f.height, gap: f.y + f.height - (b.y + b.height) };
  };
  const empty = await box();
  expect(empty.height).toBeLessThan(110);
  await message.fill("one\ntwo\nthree\nfour\nfive");
  const five = await box();
  expect(five.height).toBeGreaterThan(empty.height + 40);
  expect(five.gap).toBeCloseTo(empty.gap, 0);
  await message.fill(new Array(40).fill("line").join("\n"));
  const capped = await box();
  expect(capped.height).toBeLessThan(empty.height + 240);
  expect(capped.gap).toBeCloseTo(empty.gap, 0);

  await message.fill("How is the weather in there");
  await message.press("Enter");
  await expect(
    page
      .getByRole("main")
      .getByText("How is the weather in there", { exact: true })
  ).toBeVisible();
  await expect(
    page
      .getByRole("main")
      .getByText("Fake reply to: How is the weather in there")
  ).toBeVisible();
  const lengths = await page.evaluate(
    () => (window as any).lengths as number[]
  );
  expect(
    lengths.length,
    `the reply grew in steps: ${lengths.join(", ")}`
  ).toBeGreaterThan(1);

  // Answer: "ask me" makes the agent ask; the answer goes from the card in place, and the agent goes on with it.
  await message.fill("Please ask me first");
  await message.press("Enter");
  const ask = page.getByRole("region", { name: "Ask" });
  await expect(ask).toBeVisible();
  await expect(row).toContainText("Needs you");
  await shot(page, "ask");
  await ask.getByRole("button", { name: YES }).click();
  await expect(ask).toBeHidden();
  await expect(
    page.getByRole("main").getByText("You chose Yes.")
  ).toBeVisible();
  await shot(page, "answered");

  // Reloaded: the kept key proves this browser again, and the task's page comes back from its own address.
  await page.reload();
  await expect(
    page.getByRole("main").getByText("You chose Yes.")
  ).toBeVisible();
  await expect(row).toBeVisible();
});

test("an approval answered in the conversation", async () => {
  await start("Please approve me");
  const card = page.getByRole("region", { name: "Ask" });
  await expect(
    card.getByRole("heading", { name: "Allow this command?" })
  ).toBeVisible();
  await expect(card).toContainText("rm -rf build");
  await expect(card).not.toContainText(OF);
  const row = page
    .getByRole("navigation", { name: "Tasks" })
    .locator(`a[href="/t/${page.url().split("/t/")[1]}"]`);
  await expect(row).toContainText("Needs you");
  await shot(page, "approval");
  // Opened again, the approval comes with the task, not only as it arrives.
  await page.reload();
  await expect(
    card.getByRole("heading", { name: "Allow this command?" })
  ).toBeVisible();
  await card.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(card).toBeHidden();
  await expect(
    page.getByRole("main").getByText("You allowed it.")
  ).toBeVisible();

  // Denied, the agent hears that too.
  const message = page.getByLabel("Message");
  await message.fill("Now approve me again");
  await message.press("Enter");
  await expect(
    card.getByRole("heading", { name: "Allow this command?" })
  ).toBeVisible();
  await card.getByRole("button", { name: "Deny", exact: true }).click();
  await expect(card).toBeHidden();
  await expect(
    page.getByRole("main").getByText("You denied it.")
  ).toBeVisible();
});

// Every task's asks in one place: a choice and an approval from two tasks, each answered from the Inbox; the
// approval's inbox copy settles the approval itself, and each agent goes on with its answer.
test("the Inbox answers any task's asks in place", async () => {
  await start("Please ask me from the inbox");
  const chose = page.url();
  await expect(page.getByRole("region", { name: "Ask" })).toBeVisible();
  await start("Please approve me from the inbox");
  const allowed = page.url();
  await expect(
    page
      .getByRole("region", { name: "Ask" })
      .getByRole("heading", { name: "Allow this command?" })
  ).toBeVisible();

  await page
    .getByRole("navigation", { name: "Places" })
    .getByRole("link", { name: "Inbox" })
    .click();
  const inbox = page.getByRole("region", { name: "Waiting on you" });
  await openAsk(inbox, "Allow this command?");
  await expect(inbox).toContainText("rm -rf build");
  await shot(page, "inbox");
  await inbox.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(inbox.getByText("rm -rf build")).toHaveCount(0);
  await openAsk(inbox, SHALL_I_GO_ON);
  await inbox.getByRole("button", { name: "Yes", exact: true }).click();

  await page.goto(allowed);
  await expect(
    page.getByRole("main").getByText("You allowed it.")
  ).toBeVisible();
  await expect(page.getByRole("region", { name: "Ask" })).toBeHidden();
  await page.goto(chose);
  await expect(
    page.getByRole("main").getByText("You chose Yes.")
  ).toBeVisible();
});

// Opens the newest ask with this title, unless it is already the one open.
async function openAsk(inbox: Locator, title: string | RegExp) {
  const heading = inbox.getByRole("heading", { name: title });
  const row = inbox.getByRole("button", { name: title }).last();
  await expect(heading.or(row).first()).toBeVisible();
  if (!(await heading.count())) {
    await row.click();
  }
  await expect(heading).toBeVisible();
}

// Images go with a message: pasted, dropped and picked, a small one whole and one over 10 MB in parts (a WebSocket
// message holds 16 MB). Each is kept on the Mac as it's attached and shown at once from this browser; sent before
// the big one is kept, the words and images wait in the box, never gone from the screen. After a reload they come
// from the Mac's copy. A message may be an image alone.
test("images sent with a message", async () => {
  await start("Look at what I send next");
  // Between turns, so the message goes now rather than into the queue.
  await expect(
    page.getByRole("main").getByText("Fake reply to: Look at what I send next")
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "Stop" })).toHaveCount(0);
  await give("paste", "pasted.png");
  const attached = page.getByRole("list", { name: "Attached" });
  await expect(attached.getByRole("listitem")).toHaveCount(1);
  // As the Mac: an image beside other words (a spreadsheet's cells) pastes the words, and isn't attached.
  await give("paste", "cells.png", "A1\tB1");
  await give("drop", "dropped.png");
  await expect(attached.getByRole("listitem")).toHaveCount(2);
  await page.locator("input[type=file]").setInputFiles({
    name: "large.png",
    mimeType: "image/png",
    buffer: png(1900, 1900, true),
  });
  await expect(attached.getByRole("listitem")).toHaveCount(3);

  const message = page.getByLabel("Message");
  await message.fill("What do you see");
  // Every frame until the reply: the words are in the box or in the message, and no picture is ever a placeholder
  // (nothing jumps as zerod's copy of the message replaces the one shown at once).
  await page.evaluate(() => {
    const w = window as any;
    w.lost = false;
    w.placeheld = false;
    const look = () => {
      const box = document.querySelector<HTMLTextAreaElement>(
        "textarea[aria-label=Message]"
      );
      const said = [...document.querySelectorAll("[data-user]")].some((el) =>
        el.textContent?.includes("What do you see")
      );
      if (!(said || box?.value.includes("What do you see"))) {
        w.lost = true;
      }
      if (document.querySelector("[data-user] span[role=img]")) {
        w.placeheld = true;
      }
      if (
        !document.body.textContent?.includes("Fake reply to: What do you see")
      ) {
        requestAnimationFrame(look);
      }
    };
    requestAnimationFrame(look);
  });
  await message.press("Enter");
  const sent = page.locator("[data-user]", { hasText: "What do you see" });
  await expect(sent.locator("img")).toHaveCount(3, { timeout: 30_000 });
  await expect(attached).toBeHidden();
  await expect(
    page.getByRole("main").getByText("Fake reply to: What do you see")
  ).toBeVisible();
  const seen = await page.evaluate(() => ({
    lost: (window as any).lost,
    placeheld: (window as any).placeheld,
  }));
  expect(seen, "the words never gone, no placeholder").toEqual({
    lost: false,
    placeheld: false,
  });
  await shot(page, "images");

  // An image alone, no words.
  await page.locator("input[type=file]").setInputFiles({
    name: "alone.png",
    mimeType: "image/png",
    buffer: png(200, 300),
  });
  await expect(attached.getByLabel("Uploading")).toHaveCount(0);
  await message.press("Enter");
  await expect(attached).toBeHidden();
  const alone = page.locator("[data-user]").last();
  await expect(alone.locator("img")).toHaveCount(1);
  await expect(alone).toHaveText("");

  await page.reload();
  const kept = page.locator("[data-user] img");
  await expect(kept).toHaveCount(4);
  await inTurn(await kept.all(), async (img) => {
    await expect(img).toHaveAttribute("src", DATA_IMAGE_JPEG_BASE);
    expect(
      await img.evaluate(
        (el: HTMLImageElement) => el.complete && el.naturalWidth > 0
      ),
      "drawn"
    ).toBe(true);
  });
});

// A task started with an image: New task's box takes it as the task's own does, and the first message shows it.
test("a task started with an image", async () => {
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "New task" })
    .click();
  await page.locator("input[type=file]").setInputFiles({
    name: "start.png",
    mimeType: "image/png",
    buffer: png(300, 200),
  });
  await expect(
    page.getByRole("list", { name: "Attached" }).getByLabel("Uploading")
  ).toHaveCount(0);
  await page.getByLabel("First message").fill("Start from this picture");
  await page.getByLabel("First message").press("Enter");
  await expect(page).toHaveURL(TASK_PATH);
  const first = page.locator("[data-user]", {
    hasText: "Start from this picture",
  });
  await expect(first.locator("img")).toHaveCount(1);
  await page.reload();
  await expect(first.locator("img")).toHaveAttribute(
    "src",
    DATA_IMAGE_JPEG_BASE
  );
});

// Workers under their lead, as an agent starts them: folded under it until opened (and kept so), each with its own
// state; a worker open shows its lead's workers; a worker's worker is held by its direct worker's row; a worker's page
// names its lead; the Inbox names the worker an ask is from.
test("workers under their lead", async () => {
  await start("Lead some workers");
  const [, lead] = page.url().split("/t/");
  const one = await spawn(lead, "Do part one", "Part one");
  const two = await spawn(lead, "Do part two, but ask me first", "Part two");
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  const group = tasks
    .locator("li")
    .filter({ has: page.locator(`a[href="/t/${lead}"]`) })
    .first();
  const fold = group.getByRole("button", { name: WORKERS });
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  await expect(tasks.locator(`a[href="/t/${one}"]`)).toHaveCount(0);

  await fold.click();
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  const workers = group.getByRole("list", { name: WORKERS }).getByRole("link");
  await expect(workers).toHaveText([PART_ONE, PART_TWO]);
  await expect(workers.nth(1)).toContainText("Needs you");
  await shot(page, "workers");

  await expect(workers.first()).toContainText("Replied");

  await workers.first().click();
  await expect(page).toHaveURL(new RegExp(`/t/${one}$`, "u"));
  // The lead is in the bar before the name: a crumb on a wider screen, in the heading on a phone.
  await expect(page.getByRole("heading", { name: PART_ONE_END })).toBeVisible();
  await expect(
    page.getByRole("main").getByText("Fake reply to: Do part one")
  ).toBeVisible();
  await page.reload();
  await expect(fold).toHaveAttribute("aria-expanded", "true");

  // Folded again, a worker open still shows its lead's workers; a worker's worker is held by its worker's row.
  await fold.click();
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  await page.goto(`/t/${lead}`);
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  const deep = await spawn(one, "Do a small piece", "Small piece");
  await page.goto(`/t/${deep}`);
  await expect(
    page.getByRole("main").getByText("Fake reply to: Do a small piece")
  ).toBeVisible();
  await expect(tasks.locator(`a[href="/t/${one}"]`)).toHaveAttribute(
    "aria-current",
    "true"
  );
  await expect(tasks.locator(`a[href="/t/${deep}"]`)).toHaveCount(0);

  // The rows follow the team: a worker let go is a task of its own; adopted by another lead, it moves under it; put
  // away, it leaves.
  await page.goto(`/t/${lead}`);
  await fold.click();
  await expect(workers).toHaveText([PART_ONE, PART_TWO]);
  await op({ op: "detach", session: lead, thread: two });
  await expect(workers).toHaveText([PART_ONE]);
  const own = tasks
    .locator("li")
    .filter({ has: page.locator(`a[href="/t/${two}"]`) })
    .first();
  await expect(own.getByRole("link")).toHaveCount(1);
  const other = (await op({
    op: "start",
    provider: "claude",
    prompt: "Another lead",
    workspace: "zero",
  })) as { session: string };
  await op({ op: "adopt", session: other.session, thread: two });
  const otherGroup = tasks
    .locator("li")
    .filter({ has: page.locator(`a[href="/t/${other.session}"]`) })
    .first();
  await otherGroup.getByRole("button", { name: WORKERS }).click();
  await expect(
    otherGroup.getByRole("list", { name: WORKERS }).getByRole("link")
  ).toHaveText([PART_TWO]);
  await expect(tasks.locator(`a[href="/t/${two}"]`)).toHaveCount(1);
  await op({ op: "archive", session: deep });
  await op({ op: "archive", session: one });
  await expect(tasks.locator(`a[href="/t/${one}"]`)).toHaveCount(0);
  await expect(fold).toHaveCount(0);

  await page
    .getByRole("navigation", { name: "Places" })
    .getByRole("link", { name: "Inbox" })
    .click();
  const inbox = page.getByRole("region", { name: "Waiting on you" });
  await openAsk(inbox, SHALL_I_GO_ON);
  await expect(
    inbox.getByRole("listitem").filter({ has: page.getByRole("heading") })
  ).toContainText("Part two");
  await inbox.getByRole("button", { name: "Yes", exact: true }).click();
  await page.goto(`/t/${two}`);
  await expect(
    page.getByRole("main").getByText("You chose Yes.")
  ).toBeVisible();
});

// A worker started under a task, as an agent's `zero spawn` does.
const spawn = async (lead: string, prompt: string, label: string) =>
  (
    (await op({ op: "spawn", session: lead, prompt, label })) as {
      session: string;
    }
  ).session;

// An op as an agent or the Mac makes it, never the page: on zerod's own socket, or the mock's door for the checks.
async function op(request: Record<string, unknown>): Promise<unknown> {
  const answer = (
    process.env.ZERO_URL
      ? await talk(
          process.env.ZERO_SOCKET ?? "../build-beta/e2e/zerod.sock",
          request
        )
      : await (
          await fetch(`${mock}/op`, {
            method: "POST",
            body: JSON.stringify(request),
          })
        ).json()
  ) as { ok: boolean; result?: unknown; error?: string };
  if (!answer.ok) {
    throw new Error(answer.error ?? JSON.stringify(answer));
  }
  return answer.result;
}

// A note from a task's agent, as `zero note "…" [--needs "…"]` posts it on zerod's CLI socket.
const note = (session: string, body: string, needs?: string) =>
  create(session, { kind: "note", title: "Update", body, options: [], needs });

// An ask or note from a task's agent, as the CLI posts it on zerod's own socket.
async function create(session: string, fields: Record<string, unknown>) {
  const at = Date.now();
  const iso = (ms: number) =>
    new Date(ms).toISOString().replace(FRACTION_Z, "Z");
  const ask = {
    id: crypto.randomUUID(),
    body: "",
    state: "waiting",
    output: "",
    agent: {
      name: `zerod-${session}`,
      host: "mac",
      cwd: "",
      runtime: "zerod",
      ref: session,
    },
    ...fields,
    createdAt: iso(at),
    expiresAt: iso(at + 3_600_000),
  };
  if (!process.env.ZERO_URL) {
    return op({ op: "create", ask });
  }
  const reply = (await talk(
    process.env.ZERO_CLI_SOCKET ?? "../build-beta/e2e/zero.sock",
    { op: "create", ask, wait: false }
  )) as { op: string };
  if (reply.op !== "created") {
    throw new Error(JSON.stringify(reply));
  }
}

// One request on a socket of zerod's, its one-line answer.
function talk(path: string, request: unknown): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const socket = connect(path);
    let got = "";
    socket.on("data", (chunk) => {
      got += chunk;
      if (got.endsWith("\n")) {
        resolve(JSON.parse(got));
        socket.end();
      }
    });
    socket.on("error", reject);
    socket.write(`${JSON.stringify(request)}\n`);
  });
}

// An image put in as the user would: pasted into the message's box (with these words beside it), or dropped on its
// composer.
async function give(how: "paste" | "drop", name: string, words = "") {
  await page.evaluate(
    async ({ how: given, name: fileName, words: content }) => {
      const canvas = Object.assign(document.createElement("canvas"), {
        width: 320,
        height: 200,
      });
      const pen = canvas.getContext("2d");
      if (!pen) {
        throw new Error("The canvas has no 2D context");
      }
      pen.fillStyle = given === "paste" ? "#7a9" : "#a79";
      pen.fillRect(0, 0, 320, 200);
      const blob = await new Promise<Blob>((done, fail) =>
        canvas.toBlob(
          (b) => (b ? done(b) : fail(new Error("The canvas made no PNG"))),
          "image/png"
        )
      );
      const data = new DataTransfer();
      data.items.add(new File([blob], fileName, { type: "image/png" }));
      if (content) {
        data.setData("text/plain", content);
      }
      const box = document.querySelector<HTMLTextAreaElement>(
        "textarea[aria-label=Message]"
      );
      if (!box?.form) {
        throw new Error("The message box, in its form, is missing");
      }
      // Firefox's ClipboardEvent takes no clipboardData from a script (it makes an empty one): given on the event.
      const paste = new ClipboardEvent("paste", {
        bubbles: true,
        cancelable: true,
      });
      Object.defineProperty(paste, "clipboardData", { value: data });
      if (given === "paste") {
        box.dispatchEvent(paste);
      } else {
        for (const type of ["dragover", "drop"]) {
          box.form.dispatchEvent(
            new DragEvent(type, {
              dataTransfer: data,
              bubbles: true,
              cancelable: true,
            })
          );
        }
      }
    },
    { how, name, words }
  );
}

// Where a task stands: its agent's latest note, in the card its sidebar row shows while the pointer rests on it, with
// what it handed the user (the row then says "Over to you").
test("a task's note in its row's card", async () => {
  await start("Tell me where you are");
  const [, id] = page.url().split("/t/");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Tell me where you are")
  ).toBeVisible();
  const row = page
    .getByRole("navigation", { name: "Tasks" })
    .locator(`a[href="/t/${id}"]`);
  // A note asks nothing: the Inbox's count stays as it was.
  const inbox = page.getByRole("link", { name: INBOX });
  const before = await inbox.textContent();
  await note(
    id,
    "Halfway through the grant table",
    "Pick the token's lifetime"
  );
  await expect(row).toContainText("Pick the token's lifetime");
  await expect(row).toContainText("Over to you");
  await expect(inbox).toHaveText(must(before, "The Inbox's text"));

  await row.hover();
  const card = page.locator("[data-peek]");
  await expect(card).toContainText("Over to you");
  await expect(card).toContainText("For you: Pick the token's lifetime");
  await shot(page, "peek");
  // Away from the row, it goes; another note, and the card says it.
  await page.mouse.move(700, 400);
  await expect(card).toBeHidden();
  await note(id, "Done with the grant table");
  await row.hover();
  await expect(card).toContainText("Done with the grant table");
  await page.mouse.move(700, 400);
  await expect(card).toBeHidden();
  // From the keyboard, the card comes as the row is reached, and moves on with the focus.
  await row.focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  await expect(card).toContainText("Done with the grant table");
  await page.keyboard.press("Tab");
  await expect(card).not.toContainText("Done with the grant table");
});

// A lead's issues as one board over its conversation, live as the lead sets each row (`zero issue`).
test("a lead's issues board", async () => {
  await start("Drive two issues");
  const [, id] = page.url().split("/t/");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Drive two issues")
  ).toBeVisible();
  const issues = page.getByRole("region", { name: "Issues" });
  await op({
    op: "issue",
    session: id,
    ticket: "WEB-1",
    state: "working",
    text: "Writing the strip",
  });
  // One issue: the strip is its row.
  await expect(issues).toContainText("WEB-1");
  await expect(issues).toContainText("Writing the strip");
  await op({
    op: "issue",
    session: id,
    ticket: "WEB-2",
    state: "you",
    text: "Ready for a look",
    needs: "Pick a colour",
    pr: "https://github.com/you/zero/pull/7",
    fields: ["Merge risk=Low"],
  });
  await expect(issues).toContainText("0 of 2 done");
  await expect(issues).toContainText("Pick a colour");
  // Opened again, the task's board comes with it.
  await page.reload();
  await expect(issues).toContainText("0 of 2 done");

  await issues.getByRole("button", { name: SHOW_THE_ISSUES }).click();
  await expect(issues.getByRole("button", { name: WEB_ID })).toHaveText([
    "WEB-2",
    "WEB-1",
  ]);
  await expect(issues.getByRole("link", { name: "zero#7" })).toBeVisible();
  await expect(issues).toContainText("Low");
  // A row changed while open keeps its place.
  await op({
    op: "issue",
    session: id,
    ticket: "WEB-1",
    state: "done",
    text: "Merged",
  });
  await expect(issues).toContainText("1 of 2 done");
  await expect(issues.getByRole("button", { name: WEB_ID })).toHaveText([
    "WEB-2",
    "WEB-1",
  ]);
  await issues.getByRole("button", { name: "WEB-1", exact: true }).click();
  await expect(issues.getByRole("listitem")).toHaveText([
    WRITING_THE_STRIP,
    MERGED,
  ]);
  await page.keyboard.press("Escape");
  await expect(issues.getByRole("listitem")).toHaveCount(0);
  await expect(
    issues.getByRole("button", { name: SHOW_THE_ISSUES })
  ).toBeFocused();
});

// An ask is about the agent's words just before it: the Inbox's card links to them, and they're found in the task.
test("an ask's About goes to its words", async () => {
  await start("Say something, then ask");
  const [, id] = page.url().split("/t/");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Say something, then ask")
  ).toBeVisible();
  // Docked under those very words, the card doesn't link back to them.
  await create(id, {
    kind: "choice",
    title: "Ship it now?",
    options: ["Ship it", "Wait"],
  });
  await expect(page.getByRole("region", { name: "Ask" })).toContainText(
    "Ship it now?"
  );
  await expect(page.getByRole("region", { name: "Ask" })).not.toContainText(
    "About"
  );

  await page.getByRole("link", { name: INBOX }).click();
  const inbox = page.getByRole("region", { name: "Waiting on you" });
  await openAsk(inbox, "Ship it now?");
  const about = inbox.getByRole("link", {
    name: "Fake reply to: Say something, then ask",
  });
  await about.click();
  await expect(page).toHaveURL(new RegExp(`/t/${id}#`, "u"));
  await expect(
    page.getByRole("main").getByText("Fake reply to: Say something, then ask")
  ).toBeInViewport();
  await page
    .getByRole("region", { name: "Ask" })
    .getByRole("button", { name: WAIT })
    .click();
});

// Archived elsewhere (the Mac, another tab) while its page is open: the page says so, nothing left to write in.
test("a task archived while it's open", async () => {
  await start("Archive me from the Mac");
  const [, id] = page.url().split("/t/");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Archive me from the Mac")
  ).toBeVisible();
  await op({ op: "archive", session: id });
  await expect(page.getByRole("main").getByRole("alert")).toContainText(
    "Zero can't open this task"
  );
  await expect(page.getByRole("button", { name: "More" })).toHaveCount(0);
  await expect(page.getByLabel("Message")).toHaveCount(0);
});

// Archived from its menu, asked first, its worker going with it: out of the list, then back from Archived tasks with
// its worker under it again.
test("archive a task and bring it back", async () => {
  await start("Archive me afterwards");
  const [, id] = page.url().split("/t/");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Archive me afterwards")
  ).toBeVisible();
  await spawn(id, "Help with the archive", "Archive helper");
  const row = page
    .getByRole("navigation", { name: "Tasks" })
    .locator(`a[href="/t/${id}"]`);
  // Its name once zerod has given it one: the row's, and the page's to match.
  const fold = page
    .getByRole("navigation", { name: "Tasks" })
    .locator("li", { has: page.locator(`a[href="/t/${id}"]`) })
    .getByRole("button", { name: S_WORKERS })
    .first();
  await expect(fold).toBeVisible();
  const name = must(await fold.getAttribute("aria-label"), "The fold's label")
    .replace(SHOW_HIDE, "")
    .replace(S_WORKERS, "");
  await expect(page.locator("header h1")).toHaveAttribute("title", name);

  // Cancelled, the focus is back on More.
  const more = page.getByRole("button", { name: "More" });
  await more.click();
  await page.getByRole("menuitem", { name: "Archive" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText(`Archive “${name}”?`);
  await expect(dialog).toContainText("Its worker goes with it.");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(more).toBeFocused();

  await more.click();
  await page.getByRole("menuitem", { name: "Archive" }).click();
  await dialog.getByRole("button", { name: "Archive" }).click();
  await expect(page).toHaveURL(TRAILING_SLASH);
  await expect(row).toHaveCount(0);
  // Back to it: it's gone, not a page still to write in.
  await page.goBack();
  await expect(page.getByRole("main").getByRole("alert")).toContainText(
    "Zero can't open this task"
  );
  await expect(page.getByRole("button", { name: "More" })).toHaveCount(0);
  await expect(page.getByLabel("Message")).toHaveCount(0);

  await page.getByRole("link", { name: "Archived tasks" }).click();
  await page.getByLabel("Search archived tasks").fill(name);
  const list = page.getByRole("list", { name: "Archived tasks" });
  const archived = list.getByRole("listitem").filter({ hasText: name }).first();
  // When it went, today's time (zerod's milliseconds read as such), and the worker that went with it.
  await expect(archived).toContainText(WORKER_TIME);
  await archived.getByRole("button", { name: `Unarchive ${name}` }).click();
  await expect(row).toBeVisible();
  await expect(fold).toBeVisible();
  await expect(
    list.getByRole("button", { name: `Unarchive ${name}` })
  ).toHaveCount(0);
});

test("Stop ends the turn mid-reply", async () => {
  await start("Answer this slow please");
  const stop = page.getByRole("button", { name: "Stop" });
  const reply = page.getByRole("main").getByText(A_SLOW_REPLY_WORD);
  await expect(reply).toBeVisible();
  await expect(stop).toBeVisible();
  // Inside the message's form, so it must never submit it.
  await expect(stop).toHaveAttribute("type", "button");
  await shot(page, "working");
  await stop.click();
  await expect(page.getByRole("main").getByText("Interrupted")).toBeVisible();
  await expect(page.getByRole("button", { name: "Send" })).toBeVisible();
  // Stopped is stopped: the reply keeps the words it had, and no more come.
  const said = await reply.textContent();
  expect(said).not.toContain("the end.");
  await page.waitForTimeout(1000);
  expect(await reply.textContent()).toBe(said);
});

// Written while the agent works, a message waits for after its turn, in the strip over the box: deleted, taken back
// to edit, or sent now to steer it (⌘Enter sends one straight away).
test("queue while it works: delete, edit, steer", async () => {
  await start("Answer this slow please");
  await expect(
    page.getByRole("main").getByText(A_SLOW_REPLY_WORD)
  ).toBeVisible();
  const box = page.getByLabel("Message");
  const strip = page.getByRole("region", { name: "Queued" });
  const said = (words: string) =>
    page.getByRole("main").locator("[data-user]", { hasText: words });
  // Enter, or the button (on touch, Enter is a new line).
  await inTurn(
    ["First in line", "Second in line", "Third in line"],
    async (words) => {
      await box.fill(words);
      await expect(page.getByRole("button", { name: "Queue" })).toBeVisible();
      if (words.startsWith("Second")) {
        await page.getByRole("button", { name: "Queue" }).click();
      } else {
        await box.press("Enter");
      }
      await expect(
        strip.getByRole("listitem").filter({ hasText: words })
      ).toBeVisible();
    }
  );
  await expect(box).toHaveValue("");
  await expect(said("First in line")).toHaveCount(0);

  await strip.getByRole("button", { name: "Delete “Second in line”" }).click();
  await expect(
    strip.getByRole("listitem").filter({ hasText: "Second in line" })
  ).toHaveCount(0);
  await strip.getByRole("button", { name: "Edit “Third in line”" }).click();
  await expect(box).toHaveValue("Third in line");
  await expect(
    strip.getByRole("listitem").filter({ hasText: "Third in line" })
  ).toHaveCount(0);
  await box.fill("");

  await strip.getByRole("button", { name: "Steer “First in line”" }).click();
  await expect(said("First in line")).toBeVisible();
  await expect(strip).toHaveCount(0);

  // ⌘Enter (Ctrl+Enter): now, not queued.
  await box.fill("Straight in");
  await expect(page.getByRole("button", { name: "Queue" })).toBeVisible();
  await box.press(
    process.platform === "darwin" ? "Meta+Enter" : "Control+Enter"
  );
  await expect(said("Straight in")).toBeVisible();
  await expect(strip).toHaveCount(0);
});

// A queued message goes as the turn ends; stopped, the queue is held until the user lets it go on.
test("a queue goes after the turn, held by Stop", async () => {
  await start("Answer this slow please");
  await expect(
    page.getByRole("main").getByText(A_SLOW_REPLY_WORD)
  ).toBeVisible();
  const box = page.getByLabel("Message");
  const strip = page.getByRole("region", { name: "Queued" });
  const said = (words: string) =>
    page.getByRole("main").locator("[data-user]", { hasText: words });
  await box.fill("After the turn");
  await expect(page.getByRole("button", { name: "Queue" })).toBeVisible();
  await box.press("Enter");
  await expect(strip).toContainText("After the turn");
  await expect(said("After the turn")).toBeVisible({ timeout: 30_000 });
  await expect(strip).toHaveCount(0);

  await box.fill("Slow again please");
  await box.press("Enter");
  await expect(
    page
      .getByRole("button", { name: "Stop" })
      .or(page.getByRole("button", { name: "Queue" }))
  ).toBeVisible();
  await expect(
    page.getByRole("main").getByText(A_SLOW_REPLY_WORD).nth(1)
  ).toBeVisible({ timeout: 15_000 });
  await box.fill("Held back");
  await expect(page.getByRole("button", { name: "Queue" })).toBeVisible();
  await box.press("Enter");
  await expect(strip).toContainText("Held back");
  await page.getByRole("button", { name: "Stop" }).click();
  await expect(strip.getByRole("heading", { name: "Held" })).toBeVisible();
  await page.waitForTimeout(1000);
  await expect(said("Held back")).toHaveCount(0);
  await strip.getByRole("button", { name: "Send", exact: true }).click();
  await expect(said("Held back")).toBeVisible();
  await expect(strip).toHaveCount(0);
});

// A command an agent asked the user to run: once Run is picked, its card is a small terminal with the output as it
// comes; ended, however it ended, the card leaves at once (the conversation's line says how).
test("a command to run shows its output", async () => {
  await start("Run something for me");
  const [, id] = page.url().split("/t/");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Run something for me")
  ).toBeVisible();
  const card = page.getByRole("region", { name: "Ask" });
  const options = ["Run", "Reject", "Something else…"];

  await create(id, {
    kind: "run",
    title: "Count to three",
    command: "printf 'one\\ntwo\\nthree\\n'",
    cwd: "/tmp",
    options,
  });
  await expect(card).toContainText("Count to three");
  await card.getByRole("button", { name: "Run", exact: true }).click();
  await expect(card).toHaveCount(0, { timeout: 15_000 });

  // Rejected, it never shows as a run.
  await create(id, {
    kind: "run",
    title: "Not this one",
    command: "printf 'no\\n'",
    cwd: "/tmp",
    options,
  });
  await card.getByRole("button", { name: "Reject", exact: true }).click();
  await expect(card).toHaveCount(0);
  await expect(page.getByLabel("Output")).toHaveCount(0);

  // Stopped mid-way: it ends there, and its card goes.
  const output = card.getByLabel("Output");
  await create(id, {
    kind: "run",
    title: "Wait a while",
    command: "printf 'started\\n'; sleep 30",
    cwd: "/tmp",
    options,
  });
  await card.getByRole("button", { name: "Run", exact: true }).click();
  await expect(output).toContainText("started", { timeout: 15_000 });
  await shot(page, "run-output");
  await card.getByRole("button", { name: "Stop" }).click();
  await expect(card).toHaveCount(0, { timeout: 15_000 });

  // Reloaded while it runs: the card is there, and goes as the run ends.
  await create(id, {
    kind: "run",
    title: "Take a moment",
    command: "printf 'begun\\n'; sleep 3",
    cwd: "/tmp",
    options,
  });
  await card.getByRole("button", { name: "Run", exact: true }).click();
  await expect(output).toContainText("begun", { timeout: 15_000 });
  await page.reload();
  await expect(card.getByText("Running", { exact: true })).toBeVisible();
  await expect(card).toHaveCount(0, { timeout: 15_000 });

  // From the Inbox, failing: it leaves Waiting on you as it ends.
  await create(id, {
    kind: "run",
    title: "Try the broken one",
    command: "printf 'oops\\n'; exit 3",
    cwd: "/tmp",
    options,
  });
  await page
    .getByRole("navigation", { name: "Places" })
    .getByRole("link", { name: "Inbox" })
    .click();
  const inbox = page.getByRole("region", { name: "Waiting on you" });
  // A run's row there is its command.
  const heading = inbox.getByRole("heading", { name: "Try the broken one" });
  const row = inbox.getByRole("button", { name: PRINTF_OOPS });
  await expect(heading.or(row).first()).toBeVisible();
  if (!(await heading.count())) {
    await row.click();
  }
  const item = inbox
    .getByRole("listitem")
    .filter({ hasText: "Try the broken one" });
  await item.getByRole("button", { name: "Run", exact: true }).click();
  await expect(inbox.getByText(TRY_THE_BROKEN_ONE)).toHaveCount(0, {
    timeout: 15_000,
  });
});

// What a task runs as: picked in New task (a model, its effort, Unrestricted), kept by zerod, and changed on its page:
// at once between turns, for the next turn during one (marked so until it ends).
test("a task's model, effort and permissions, at start and mid-task", async () => {
  const choose = async (label: string, option: string | RegExp) => {
    await page.getByRole("combobox", { name: label }).click();
    await page.getByRole("option", { name: option, exact: true }).click();
    await expect(page.getByRole("listbox")).toBeHidden();
  };
  // Effort and the account are in the model's selector, beside the model they're for: the one in use, as it opens.
  const inSelector = async (
    group: string,
    act: (radios: ReturnType<typeof page.getByRole>) => Promise<void>
  ) => {
    await page.getByRole("combobox", { name: MODEL }).click();
    await act(page.getByRole("radiogroup", { name: group }));
    await page.keyboard.press("Escape");
    await expect(page.getByRole("listbox")).toBeHidden();
  };
  const effort = (name: string) =>
    inSelector("Effort", (g) =>
      g.getByRole("radio", { name, exact: true }).click()
    );
  const effortIs = (name: string) =>
    inSelector("Effort", (g) =>
      expect(g.getByRole("radio", { name, exact: true })).toBeChecked()
    );
  // From the Inbox (the last test's place), back to a workspace's tasks: the Inbox's sidebar is its own.
  await page
    .getByRole("navigation", { name: "Places" })
    .getByRole("button", { name: "Zero", exact: true })
    .click();
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "New task" })
    .click();
  // The Claude Code list's models by place, whatever their names (the real list is Claude Code's own).
  const nth = async (n: number) => {
    await page.getByRole("combobox", { name: MODEL }).click();
    const row = page
      .getByRole("group", { name: "Claude Code" })
      .getByRole("option")
      .nth(n);
    const name = must(await row.textContent(), "The model's name").trim();
    await row.click();
    await expect(page.getByRole("listbox")).toBeHidden();
    return name;
  };
  const model = await nth(1);
  await effort("High");
  await choose("Permissions", UNRESTRICTED);
  await expect(page.getByRole("combobox", { name: "Permissions" })).toHaveText(
    "Unrestricted"
  );
  await page.getByLabel("First message").fill("Start me unrestricted");
  await page.getByLabel("First message").press("Enter");
  await expect(page).toHaveURL(TASK_PATH);
  await expect(
    page.getByRole("main").getByText("Fake reply to: Start me unrestricted")
  ).toBeVisible();
  // zerod's, not this page's: after a reload too.
  await page.reload();
  const permissions = page.getByRole("combobox", { name: "Permissions" });
  const modelPick = page.getByRole("combobox", { name: MODEL });
  await expect(permissions).toHaveText("Unrestricted");
  await effortIs("High");
  // zerod's fake agent reports a model of its own ("fake") as it starts: the one picked shows on the mock only.
  if (!process.env.ZERO_URL) {
    await expect(modelPick).toHaveText(model);
  }
  await shot(page, "run-as");

  // Between turns: at once (the first row: the third is Haiku, which has no effort).
  const third = await nth(0);
  await expect(modelPick).toHaveText(third);
  await effort("Low");
  await effortIs("Low");
  await page.reload();
  await expect(modelPick).toHaveText(third);
  await effortIs("Low");

  // During a turn: for the next turn, marked so, then in use once it ends.
  const box = page.getByLabel("Message");
  await box.fill("A slow one please");
  await box.press("Enter");
  await expect(page.getByRole("button", { name: "Stop" })).toBeVisible();
  await choose("Permissions", AUTO);
  await expect(permissions).toHaveAttribute("title", "From the next turn");
  await expect(permissions).toHaveText("Auto");
  await nth(1);
  await expect(modelPick).toHaveAttribute("title", "From the next turn");
  await expect(
    page.getByRole("combobox", { name: "Model, from the next turn" })
  ).toBeVisible();
  await expect(modelPick).toHaveText(model);
  await effort("Medium");
  await effortIs("Medium");
  await shot(page, "run-as-next");
  await expect(page.getByRole("main").getByText(A_SLOW_REPLY_THE)).toBeVisible({
    timeout: 20_000,
  });
  await inTurn(
    [
      [permissions, "Auto"],
      [modelPick, model],
    ] as const,
    async ([pick, value]) => {
      await expect(pick).not.toHaveAttribute("title", "From the next turn");
      await expect(pick).toHaveText(value);
    }
  );
  await effortIs("Medium");
  await page.reload();
  await inTurn(
    [
      [permissions, "Auto"],
      [modelPick, model],
    ] as const,
    async ([pick, value]) => {
      await expect(pick).toHaveText(value);
    }
  );
  await effortIs("Medium");
  // New task's picks, kept in this browser, back to none for the tests after this one.
  await page.evaluate(() => {
    for (const name of ["permissions", "model.claude", "effort.claude"]) {
      localStorage.removeItem(`zero.${name}`);
    }
  });
});

// The account a task runs as, when its agent has more than one: another taken between turns, kept by zerod; during a
// turn the pick is off. On zerod, two API-key accounts are typed in first (throwaway values, its own home), as only
// a paired page may: on a connection of the page's own, proved with its key.
// Claude's advisor (`--advisor`), in the model's selector under its effort, as the Mac's: picked in New task, the task
// starts with it; between turns it changes at once; mid-turn it's kept for the next turn, the chip saying so.
test("Add: a file or folder of the task's by its path, a scratchpad by its link", async () => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "Add dark mode to Settings" })
    .click();
  const box = page.getByLabel("Message");
  await box.fill("Look at");
  await page.getByRole("button", { name: "Add" }).click();
  await page.getByRole("button", { name: FILES_AND_FOLDERS }).click();
  const files = page.getByRole("list", { name: "Files" });
  await files.getByRole("button", { name: "src" }).click();
  await files.getByRole("button", { name: "lib" }).click();
  await files.getByRole("button", { name: "util.ts" }).click();
  await expect(box).toHaveValue("Look at @src/lib/util.ts");
  await page.getByRole("button", { name: "Add" }).click();
  await page.getByRole("button", { name: FILES_AND_FOLDERS }).click();
  await files.getByRole("button", { name: "docs" }).click();
  await page.getByRole("button", { name: "Add this folder" }).click();
  await expect(box).toHaveValue("Look at @src/lib/util.ts @docs");
  await page.getByRole("button", { name: "Add" }).click();
  await page.getByRole("button", { name: SCRATCHPAD }).click();
  await page.getByLabel("Find a scratchpad").fill("launch");
  await page.getByLabel("Find a scratchpad").press("Enter");
  await expect(box).toHaveValue(
    "Look at @src/lib/util.ts @docs [Launch plan](zero://pad/p1plan)"
  );
  await box.fill("");
});

test("Loops: the workspace's list, a new one, its words saved, its names and runs, Delete", async () => {
  interface Loop {
    body: string;
    description: string;
    name: string;
  }
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "Loops" })
    .click();
  const list = page
    .getByRole("navigation", { name: "Loops" })
    .getByRole("list", { name: "Loops" });
  await expect(list.getByRole("link")).toHaveText([REVIEW, SHIP_CHECK]);
  await expect(page.getByRole("heading", { name: "@review" })).toBeVisible();
  await expect(
    page.getByRole("link", { name: "@ship-check" }).last()
  ).toBeVisible();
  await expect(
    page.getByRole("link", { name: "Add dark mode to Settings" })
  ).toBeVisible();
  await expect(page.getByText("A task put away")).toBeVisible();
  await page.getByRole("button", { name: "New loop" }).click();
  await page.getByLabel("Name").fill("Review");
  await expect(page.getByText("@review exists already")).toBeVisible();
  await page.getByLabel("Name").fill("Nightly sweep!");
  await expect(page.getByText("@nightly-sweep")).toBeVisible();
  await page.getByRole("button", { name: "Create" }).click();
  await expect(
    page.getByRole("heading", { name: "@nightly-sweep" })
  ).toBeVisible();
  await page.getByLabel("Description").fill("Sweeps at night");
  await page.getByLabel("Markdown").fill("Then @review.");
  await expect
    .poll(
      async () =>
        ((await op({ op: "loop", name: "nightly-sweep" })) as Loop).body
    )
    .toBe("Then @review.");
  expect(
    ((await op({ op: "loop", name: "nightly-sweep" })) as Loop).description
  ).toBe("Sweeps at night");
  await expect(
    page.getByRole("link", { name: "@review" }).last()
  ).toBeVisible();
  await list.getByRole("link", { name: NIGHTLY_SWEEP }).hover();
  await page.getByRole("button", { name: "More for @nightly-sweep" }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  await expect(
    page.getByText("It goes at once: a loop has no trash.")
  ).toBeVisible();
  await page.getByRole("button", { name: "Delete" }).click();
  await expect(list.getByRole("link", { name: NIGHTLY_SWEEP })).toHaveCount(0);
});

test("rewind: what goes, Undo, Esc twice, and Branch from here", async () => {
  const items = async (task: string) =>
    (
      (await op({ op: "recent", session: task })) as {
        conversation: { items: { id: string; kind: { text?: string } }[] };
      }
    ).conversation.items;
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "New task" })
    .click();
  await page.getByLabel("First message").fill("Rewind me first");
  await page.getByLabel("First message").press("Enter");
  await expect(page).toHaveURL(TASK_PATH);
  const [, id] = page.url().split("/t/");
  const main = page.getByRole("main");
  await expect(main.getByText("Fake reply to: Rewind me first")).toBeVisible();
  await page.getByLabel("Message").fill("Rewind me second");
  await page.getByLabel("Message").press("Enter");
  await expect(main.getByText("Fake reply to: Rewind me second")).toBeVisible();

  // From the message's own button: what goes, the files listed, the choice.
  const second = main.locator("[data-user]", { hasText: "Rewind me second" });
  await second.hover();
  await second.getByRole("button", { name: "Rewind to here" }).click();
  const bar = main.getByRole("group", { name: "Rewind" });
  await expect(bar).toContainText("2 messages go");
  await bar.getByRole("button", { name: "2 files go back" }).click();
  await expect(
    bar.getByRole("list", { name: "Files that go back" })
  ).toContainText("src/settings/theme.ts");
  await expect(
    bar.getByRole("combobox", { name: "How far back" })
  ).toContainText("Conversation and files");
  await bar.getByRole("button", { name: "Rewind", exact: true }).click();
  await expect(bar).toBeHidden();
  await expect(main.getByText("Fake reply to: Rewind me second")).toBeHidden();
  await expect(page.getByLabel("Message")).toHaveValue("Rewind me second");
  expect(
    (await items(id)).some((i) => i.kind.text === "Rewind me second")
  ).toBe(false);

  // Undo: the conversation back, the box emptied of the message it was given.
  await page.getByRole("status").getByRole("button", { name: "Undo" }).click();
  await expect(main.getByText("Fake reply to: Rewind me second")).toBeVisible();
  await expect(page.getByLabel("Message")).toHaveValue("");

  // Esc twice: your latest message; ↑ the one before; Esc leaves it.
  await main.click({ position: { x: 5, y: 5 } });
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(bar).toContainText("2 messages go");
  await page.keyboard.press("ArrowUp");
  await expect(bar).toContainText("4 messages go");
  await page.keyboard.press("Escape");
  await expect(bar).toBeHidden();

  // Branch from here: a new task from before the message, the message in its box; this one stays.
  await second.hover();
  await second.getByRole("button", { name: "Rewind to here" }).click();
  await bar.getByRole("button", { name: "Branch from here" }).click();
  await expect(page).not.toHaveURL(new RegExp(id, "u"));
  await expect(page.getByLabel("Message")).toHaveValue("Rewind me second");
  await expect(main.getByText("Fake reply to: Rewind me first")).toBeVisible();
  await expect(main.getByText("Fake reply to: Rewind me second")).toBeHidden();
  expect(
    (await items(id)).filter((i) => i.kind.text?.startsWith("Rewind me")).length
  ).toBe(2);
});

test("the advisor: at start, between turns and for the next turn", async () => {
  const advisorOf = async (task: string) =>
    (
      (await op({ op: "recent", session: task })) as {
        conversation: { advisor?: string | null };
      }
    ).conversation.advisor ?? null;
  const advise = async (name: string) => {
    await page.getByRole("combobox", { name: MODEL }).click();
    await page
      .getByRole("radiogroup", { name: "Advisor" })
      .getByRole("radio", { name, exact: true })
      .click();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("listbox")).toBeHidden();
  };
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "New task" })
    .click();
  await advise("Fable");
  await expect(page.getByRole("combobox", { name: "Model" })).toContainText(
    "+ Fable"
  );
  await page.getByLabel("First message").fill("Start me with an advisor");
  await page.getByLabel("First message").press("Enter");
  await expect(page).toHaveURL(TASK_PATH);
  const [, id] = page.url().split("/t/");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Start me with an advisor")
  ).toBeVisible();
  expect(await advisorOf(id)).toBe("fable");

  // Between turns: at once.
  await advise("None");
  await expect.poll(() => advisorOf(id)).toBe(null);

  // Mid-turn: kept for the next turn, the chip saying so, then the task's once the turn ends.
  const message = page.getByLabel("Message");
  await message.fill("Answer this slow please");
  await message.press("Enter");
  await expect(
    page.getByRole("main").getByText(A_SLOW_REPLY_WORD)
  ).toBeVisible();
  await advise("Opus");
  await expect(
    page.getByRole("combobox", { name: "Model, from the next turn" })
  ).toBeVisible();
  expect(await advisorOf(id)).toBe(null);
  await expect(page.getByRole("main").getByText(THE_END)).toBeVisible({
    timeout: 20_000,
  });
  await expect.poll(() => advisorOf(id)).toBe("opus");
  await expect(page.getByRole("combobox", { name: "Model" })).toBeVisible();
  await page.evaluate(() => localStorage.removeItem("zero.advisor"));
});

test("a task's account, between turns only", async () => {
  let [first, second] = ["you@work.example", "you@home.example"];
  if (process.env.ZERO_URL) {
    [first, second] = ["Check key one", "Check key two"];
    const answers = await page.evaluate(
      async (labels) => {
        const db = await new Promise<IDBDatabase>((resolve) => {
          indexedDB.open("zero").onsuccess = (e) =>
            resolve((e.target as IDBOpenDBRequest).result);
          return indexedDB.open("zero").onsuccess;
        });
        const key = await new Promise<{
          privateKey: CryptoKey;
          publicKey: string;
        }>((resolve) => {
          db.transaction("keys").objectStore("keys").get("browser").onsuccess =
            (e) => resolve((e.target as IDBRequest).result);
          return db.transaction("keys").objectStore("keys").get("browser")
            .onsuccess;
        });
        const socket = new WebSocket(`ws://${location.host}/ws`);
        const answered: unknown[] = [];
        // Signed in as this browser: its proof of the challenge.
        const prove = async (challenge: string) => {
          const signed = new TextEncoder().encode(
            `zero web auth v1\n${location.origin}\n${challenge}`
          );
          const signature = new Uint8Array(
            await crypto.subtle.sign(
              { name: "ECDSA", hash: "SHA-256" },
              key.privateKey,
              signed
            )
          );
          socket.send(
            JSON.stringify({
              op: "auth",
              key: key.publicKey,
              signature: btoa(String.fromCharCode(...signature)),
            })
          );
        };
        // Then a sign-in saved for each label, its id its place.
        const saveAll = () => {
          for (const [id, label] of labels.entries()) {
            socket.send(
              JSON.stringify({
                id,
                op: "saveSignIn",
                signin: {
                  cli: "claude",
                  kind: "apiKey",
                  label,
                  value: `sk-ant-check-${id}`,
                },
              })
            );
          }
        };
        return new Promise<unknown[]>((resolve) => {
          socket.onmessage = async (m) => {
            const message = JSON.parse(m.data);
            if (message.event === "challenge") {
              await prove(message.challenge);
            } else if (message.event === "authed") {
              saveAll();
            } else if (
              "id" in message &&
              answered.push(message.ok || message.error) === labels.length
            ) {
              resolve(answered);
              socket.close();
            }
          };
        });
      },
      [first, second]
    );
    expect(answers).toEqual([true, true]);
  }
  await start("Which account am I on");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Which account am I on")
  ).toBeVisible();
  // In the model's selector, under its effort: a radio each.
  const selector = page.getByRole("combobox", { name: MODEL });
  const account = (name: string) =>
    page.getByRole("radiogroup", { name: ACCOUNT }).getByRole("radio", {
      name: new RegExp(`^${name.replace(".", "\\.")}`, "u"),
    });
  const close = async () => {
    await page.keyboard.press("Escape");
    await expect(page.getByRole("listbox")).toBeHidden();
  };
  await selector.click();
  await expect(account(first)).toBeVisible();
  await shot(page, "account");
  await account(second).click();
  await expect(account(second)).toBeChecked();
  await close();
  await page.reload();
  await selector.click();
  await expect(account(second)).toBeChecked();
  await close();
  const box = page.getByLabel("Message");
  await box.fill("A slow one on the second account");
  await box.press("Enter");
  await expect(page.getByRole("button", { name: "Stop" })).toBeVisible();
  await selector.click();
  await expect(account(first)).toBeDisabled();
  const off = page.getByRole("radiogroup", {
    name: "Account, off until its turn ends",
  });
  await expect(off).toHaveAttribute(
    "title",
    "Stop its turn to change the account"
  );
  await close();
  await page.getByRole("button", { name: "Stop" }).click();
  await expect(page.getByRole("button", { name: "Stop" })).toBeHidden({
    timeout: 15_000,
  });
  await selector.click();
  await expect(account(first)).toBeEnabled();
  await account(first).click();
  await expect(account(first)).toBeChecked();
  await close();
});

// A worker's model picked mid-turn: kept for its next turn, and its page shows the clock as a lead's does (zerod gives
// a worker's member on the board its next). The mock's Web UI worker is mid-turn.
test("a worker's model, for its next turn", async () => {
  test.skip(!!process.env.ZERO_URL, "the mock's worker mid-turn");
  await page.goto("/t/s-w-ui");
  await page.getByRole("combobox", { name: "Model", exact: true }).click();
  await page
    .getByRole("group", { name: "Claude Code" })
    .getByRole("option")
    .nth(2)
    .click();
  await expect(
    page.getByRole("combobox", { name: "Model, from the next turn" })
  ).toHaveAttribute("title", "From the next turn");
});

// The folder a task starts in: a project folder zerod keeps, or one added from the user's home a level at a time. On
// zerod the home is the user's own: its list is counted, never named, shot or gone into, and the task starts in a
// throwaway folder added on zerod's socket.
test("a task started in a project folder", async () => {
  const real = !!process.env.ZERO_URL;
  let name = "zero-site";
  let path = "/Users/you/Code/zero-site";
  let made = "";
  if (real) {
    made = mkdtempSync(`${tmpdir()}/zero-web-project-`);
    name = made.slice(made.lastIndexOf("/") + 1);
    // Kept by its real path (/tmp is a link on a Mac): the one zerod lists.
    ({ path } = must(
      (
        (await op({ op: "addProjectFolder", cwd: made })) as {
          path: string;
          name: string;
        }[]
      ).find((p) => p.name === name),
      `The project ${name}`
    ));
  }
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "New task" })
    .click();
  const project = page.getByRole("combobox", { name: "Project" });
  await project.click();
  await expect(
    page.getByRole("option", { name: "New folder in ~/Zero" })
  ).toBeVisible();
  if (!real) {
    await expect(page.getByRole("option")).toHaveText([
      "acme-web",
      "billing-service",
      "New folder in ~/Zero",
      "Add folder",
    ]);
    await shot(page, "project-menu");
  }
  await page.getByRole("option", { name: "Add folder" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a folder" });
  const folders = dialog
    .getByRole("list", { name: "Folders" })
    .getByRole("button");
  await expect(dialog.getByText("~", { exact: true })).toBeVisible();
  await expect(folders.first()).toBeVisible();
  if (real) {
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toBeHidden();
    await expect(project).toBeFocused();
    await project.click();
    await page.getByRole("option", { name }).click();
  } else {
    // Hidden folders (Zero's own among them) aren't listed.
    await expect(folders).toHaveText(["Code", "Desktop", "Documents", "Zero"]);
    // By the keyboard: gone in, the focus is on the new listing's first row.
    await folders.filter({ hasText: "Code" }).focus();
    await page.keyboard.press("Enter");
    await expect(dialog.getByText("~/Code", { exact: true })).toBeVisible();
    await expect(folders.filter({ hasText: "acme-web" })).toBeFocused();
    await folders.filter({ hasText: "zero-site" }).click();
    await expect(dialog.getByText("No folders in here")).toBeVisible();
    await dialog.getByRole("button", { name: "Enclosing folder" }).click();
    await expect(folders).toHaveText([
      "acme-web",
      "billing-service",
      "zero-site",
    ]);
    await expect(folders.first()).toBeFocused();
    await shot(page, "add-folder");
    await folders.filter({ hasText: "zero-site" }).click();
    await dialog.getByRole("button", { name: "Add “zero-site”" }).click();
    await expect(dialog).toBeHidden();
    await expect(project).toBeFocused();
  }
  await expect(project).toHaveText(name);
  const box = page.getByLabel("First message");
  await box.fill("Start in the project");
  await box.press("Enter");
  await expect(page).toHaveURL(TASK_PATH);
  const [, session] = page.url().split("/t/");
  await expect
    .poll(
      async () =>
        (
          (await op({ op: "recent", session })) as {
            conversation: { cwd: string };
          }
        ).conversation.cwd
    )
    .toBe(path);
  await page.evaluate(() => localStorage.removeItem("zero.project"));
  if (made) {
    rmSync(made, { recursive: true, force: true });
  }
});

// The fake agent says the message back a word at a time, so its ** and ` arrive open: they never show as text.
test("a reply's Markdown streams in without its marks", async () => {
  await start("Say **the plan** and `bun test` back");
  const seen = await streamed(page, "Fake reply to: Say", "back");
  expect(seen.length, "seen while streaming").toBeGreaterThan(3);
  expect(marks(seen), "marks shown as text").toEqual([]);
  await expect(
    page.locator(".prose-zero strong", { hasText: "the plan" })
  ).toBeVisible();
  await expect(
    page.locator(".prose-zero code", { hasText: "bun test" })
  ).toBeVisible();
});

test("a long conversation's earlier messages load above, without a jump", async () => {
  await start("m1 of a long one");
  const message = page.getByLabel("Message");
  await expect(
    page.getByRole("main").getByText("Fake reply to: m1 of a long one")
  ).toBeVisible();
  // Past the 40 items a task opens with: two each, a message and its reply.
  await inTurn(upTo(26 + 1, 2), async (n) => {
    await message.fill(`m${n} of a long one`);
    await message.press("Enter");
    await expect(
      page.getByRole("main").getByText(`Fake reply to: m${n} of a long one`)
    ).toBeVisible();
  });
  // Opened again, it has only its latest items; the first message isn't there yet.
  await page.reload();
  await expect(
    page.getByRole("main").getByText("Fake reply to: m26 of a long one")
  ).toBeVisible();
  const first = page.locator("main .bg-bubble", {
    hasText: M1_LONG,
  });
  await expect(first).toHaveCount(0);

  // Scrolled up to the oldest message shown: the page before comes in above it, and it stays where it was on screen.
  const tops = await page.evaluate(async () => {
    const bubbles = [
      ...document.querySelectorAll("main .rounded-2xl.bg-bubble"),
    ] as HTMLElement[];
    const [read] = bubbles;
    read.scrollIntoView({ block: "start" });
    const seen = [read.getBoundingClientRect().top];
    const count = bubbles.length;
    await new Promise<void>((done) => {
      const look = () => {
        seen.push(read.getBoundingClientRect().top);
        if (
          document.querySelectorAll("main .rounded-2xl.bg-bubble").length >
            count &&
          seen.length > 10
        ) {
          return done();
        }
        if (seen.length > 600) {
          return done();
        }
        requestAnimationFrame(look);
      };
      requestAnimationFrame(look);
    });
    return seen;
  });
  expect(
    Math.max(...tops) - Math.min(...tops),
    `the message read moved: ${tops.join(", ")}`
  ).toBeLessThan(2);
  await expect(first).toHaveCount(1);
});

// Through a relay, the first test spent the pair link and left the code. Another browser pairs with the code, then
// opens that used link: it is refused, and this browser's own pairing stays and opens the app.
test("a used pair link leaves this browser's own pairing", async ({
  browser,
}) => {
  const link = process.env.ZERO_PAIR_LINK;
  test.skip(!link, "only through a relay");
  const other = await browser.newPage();
  const tasks = other.getByRole("navigation", { name: "Tasks" });
  await other.goto("/");
  await other.getByLabel("Pairing code").fill(code);
  await other.getByRole("button", { name: "Pair" }).click();
  await expect(tasks).toBeVisible();
  await other.goto("about:blank");
  await other.goto(`/#${link?.split("?")[1]}`);
  const kept = () =>
    other.evaluate(async () => {
      const db = await new Promise<IDBDatabase>((resolve) => {
        indexedDB.open("zero").onsuccess = (e) =>
          resolve((e.target as IDBOpenDBRequest).result);
        return indexedDB.open("zero").onsuccess;
      });
      const get = (key: string) =>
        new Promise((resolve) => {
          db.transaction("keys").objectStore("keys").get(key).onsuccess = (e) =>
            resolve((e.target as IDBRequest).result);
          return db.transaction("keys").objectStore("keys").get(key).onsuccess;
        });
      return {
        browser: !!(await get("browser")),
        relay: !!(await get("relay")),
      };
    });
  await expect.poll(kept).toEqual({ browser: true, relay: false });
  await expect(tasks).toBeVisible();
  await expect(other.getByLabel("Pairing code")).toHaveCount(0);
  await other.close();
});

// Later: a note read in full, marked done and deleted; one saved while the list is open shows at once; New note; Start a
// task from this; an agent's suggestion kept; a task saved whole, gone from the tasks until it's resumed. The page's own
// `later` and `resumeLater` calls are the ones a browser's grant has to allow.
test("Later: notes, a suggestion and a task saved whole", async () => {
  const save = async (args: Record<string, unknown>) =>
    ((await op({ op: "later", tool: "save", args })) as { id: string }).id;
  await save({
    note: "Read the relay's logs",
    artifact: "## What to look for\n\nA **dropped** link at night.",
    links: ["https://example.com/relay"],
    asked: true,
  });
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  await tasks.getByRole("link", { name: "Later" }).click();
  const list = page.getByRole("list", { name: "Later" });
  await expect(list.getByRole("link", { name: READ_RELAY_LOGS })).toBeVisible();
  // Saved while the list is open: there with no reload.
  await save({ note: "Answer the relay question", asked: true });
  await expect(
    list.getByRole("link", { name: ANSWER_THE_RELAY_QUESTION })
  ).toBeVisible();
  await shot(page, "later");

  await list.getByRole("link", { name: READ_RELAY_LOGS }).click();
  const item = page.getByRole("article", { name: "Read the relay's logs" });
  await expect(
    item.getByRole("heading", { name: "Read the relay's logs" })
  ).toBeVisible();
  await expect(item.locator("strong")).toHaveText("dropped");
  await expect(
    item.getByRole("link", { name: "https://example.com/relay" })
  ).toHaveAttribute("target", "_blank");
  await shot(page, "later-item");
  // Done and Delete… are its ⋯'s, after its name in the bar, as its row's in the list.
  const more = page.getByRole("main").getByRole("button", { name: "More" });
  await more.click();
  await page.getByRole("menuitem", { name: "Done", exact: true }).click();
  await expect(item.getByText("Done", { exact: true })).toBeVisible();
  await more.click();
  await expect(page.getByRole("menuitem", { name: "Not done" })).toBeVisible();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  const asking = page.getByRole("dialog", {
    name: "Delete “Read the relay's logs”?",
  });
  // Red, not the knob's fill: the two never share a class list.
  const fill = (css: string) =>
    page.evaluate((rule) => {
      const probe = Object.assign(document.createElement("p"), {
        className: rule,
      });
      document.body.append(probe);
      const color = getComputedStyle(probe).backgroundColor;
      probe.remove();
      return color;
    }, css);
  await expect(
    asking.getByRole("button", { name: "Delete", exact: true })
  ).toHaveCSS("background-color", await fill("bg-red"));
  await asking.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page).toHaveURL(LATER);
  await expect(list.getByRole("link", { name: READ_RELAY_LOGS })).toHaveCount(
    0
  );
  // One deleted elsewhere while it's open: said gone, not shown as it was.
  const elsewhere = await save({
    note: "Gone from another window",
    asked: true,
  });
  await list.getByRole("link", { name: GONE_FROM_ANOTHER_WINDOW }).click();
  await expect(
    page.getByRole("heading", { name: "Gone from another window" })
  ).toBeVisible();
  await op({ op: "later", tool: "delete", args: { item: elsewhere } });
  await expect(page.getByRole("alert")).toContainText("No such note");
  await expect(
    page.getByRole("heading", { name: "Gone from another window" })
  ).toHaveCount(0);
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("link", { name: "Later" })
    .click();

  // A note of the user's own, then a task started from it.
  await page.getByRole("button", { name: "New note" }).click();
  const writing = page.getByRole("dialog", { name: "New note" });
  await writing.getByLabel("Note").fill("Write the relay's runbook");
  await writing.getByLabel("Details").fill("Start from the **logs**.");
  await writing.getByLabel("Details").press("ControlOrMeta+Enter");
  await expect(
    page.getByRole("heading", { name: "Write the relay's runbook" })
  ).toBeVisible();
  await page.getByRole("button", { name: "Start a task from this" }).click();
  await expect(page).toHaveURL(NEW_PATH);
  const box = page.getByLabel("First message");
  await expect(box).toHaveValue(PICK_UP_ZERO_LATER);
  await box.fill("");

  // An agent's suggestion: folded at the foot until kept.
  await save({
    note: "Look at the relay's reconnects",
    from: "s-an-agent",
    task: "An agent's task",
  });
  await tasks.getByRole("link", { name: "Later" }).click();
  const suggestions = page.getByRole("region", { name: "Suggested by agents" });
  await suggestions.getByRole("button", { name: SUGGESTED_BY_AGENTS }).click();
  await suggestions.getByRole("link", { name: LOOK_AT_THE_RELAY }).click();
  await expect(page.getByText(SUGGESTED)).toBeVisible();
  await page.getByRole("main").getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Keep" }).click();
  await expect(page.getByText(SAVED)).toBeVisible();

  // A task saved whole: out of the tasks, in Later as a Task, and back where it was once resumed.
  const made = mkdtempSync(`${tmpdir()}/zero-web-later-`);
  try {
    const { session } = (await op({
      op: "start",
      provider: "claude",
      prompt: "Wait here for later",
      label: "Wait here for later",
      cwd: made,
    })) as { session: string };
    await expect(
      tasks.getByRole("link", { name: WAIT_HERE_FOR_LATER })
    ).toBeVisible();
    await op({ op: "saveForLater", session });
    await expect(
      tasks.getByRole("link", { name: WAIT_HERE_FOR_LATER })
    ).toHaveCount(0);
    await tasks.getByRole("link", { name: "Later" }).click();
    const saved = list.getByRole("link", { name: WAIT_HERE_FOR_LATER });
    await expect(saved).toContainText("Task");
    await saved.click();
    await page.getByRole("button", { name: "Resume task" }).click();
    await expect(page).toHaveURL(new RegExp(`/t/${session}$`, "u"));
    await expect(
      tasks.getByRole("link", { name: WAIT_HERE_FOR_LATER })
    ).toBeVisible();
  } finally {
    rmSync(made, { recursive: true, force: true });
  }
});

// The outer rail: a workspace shows its own tasks under its name, the bar beside it; the workspaces scroll in their
// column with a fade at an end that hides more; a workspace made on its page is shown at once; the Inbox has its own
// sidebar, Answered among its lists. The sidebar's trailing icons share one column.
test("the rail: workspaces, the bar, the fades, a new one, the inbox", async () => {
  const places = page.getByRole("navigation", { name: "Places" });
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  const bar = places.locator("[data-bar]");
  const middle = async (item: Locator, axis: "x" | "y") => {
    const box = must(await item.boundingBox(), "The place's box");
    return axis === "y" ? box.y + box.height / 2 : box.x + box.width / 2;
  };
  const beside = async (item: Locator) =>
    Math.abs((await middle(bar, "y")) - (await middle(item, "y")));
  await page.goto("/");
  const acme = places.getByRole("button", { name: "Acme Web", exact: true });
  await acme.click();
  await expect(acme).toHaveAttribute("aria-current", "page");
  await expect(tasks.getByRole("heading", { name: "Acme Web" })).toBeVisible();
  await expect(tasks.getByRole("link", { name: ADD_DARK_MODE })).toBeVisible();
  await expect(tasks.getByRole("link", { name: TIDY_THE_README })).toHaveCount(
    0
  );
  await expect(
    tasks.getByRole("link", { name: "Settings", exact: true })
  ).toHaveCount(0);
  await expect.poll(() => beside(acme)).toBeLessThan(1);
  // Archived's button over the rows' states: one column.
  const archived = await middle(
    tasks.getByRole("link", { name: "Archived tasks" }),
    "x"
  );
  const state = await middle(
    tasks.locator('a[href^="/t/"] [title]').first(),
    "x"
  );
  expect(Math.abs(archived - state), "one trailing column").toBeLessThan(0.5);
  const inbox = places.getByRole("link", { name: "Inbox" });
  await inbox.click();
  await expect.poll(() => beside(inbox)).toBeLessThan(1);
  await page
    .getByRole("navigation", { name: "Inbox" })
    .getByRole("link", { name: "Answered" })
    .click();
  await expect(page.getByRole("region", { name: "Answered" })).toContainText(
    "Retry the flaky spec on CI?"
  );
  await shot(page, "inbox-answered");

  // Too short for every workspace: they scroll, faded at the end that hides more.
  await page.setViewportSize({ width: 1280, height: 420 });
  const column = places.getByRole("list", { name: "Workspaces" });
  await expect(column).toHaveAttribute("data-below", "");
  await expect(column).not.toHaveAttribute("data-above", "");
  await column.evaluate((el) => el.scrollTo(0, el.scrollHeight));
  await expect(column).toHaveAttribute("data-above", "");
  await expect(column).not.toHaveAttribute("data-below", "");
  await page.setViewportSize({ width: 1280, height: 800 });

  await places.getByRole("link", { name: "New workspace" }).click();
  await page.getByLabel("Name").fill("Rail check");
  await page.getByRole("button", { name: "rocket" }).click();
  await page.getByRole("button", { name: "pink" }).click();
  await page.getByRole("button", { name: "Create workspace" }).click();
  const made = places.getByRole("button", { name: "Rail check" }).last();
  await expect(made).toHaveAttribute("aria-current", "page");
  await expect(
    tasks.getByRole("heading", { name: "Rail check" })
  ).toBeVisible();
  await expect(tasks.getByText("No tasks in Rail check yet.")).toBeVisible();
  await expect.poll(() => beside(made)).toBeLessThan(1);
  await places.getByRole("button", { name: "Zero", exact: true }).click();
});

// The sidebar, as shadcn's: its edge dragged wider widens it; dragged in, it holds at its minimum, then snaps to its
// icons (never hidden), which the browser keeps; ⌘B (Ctrl+B) brings its width back, and the keyboard steps it.
test("the sidebar resizes and snaps to its icons", async () => {
  await page.goto("/");
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  const edge = page.getByRole("separator", { name: "Sidebar width" });
  const width = async () =>
    must(await tasks.boundingBox(), "The sidebar's box").width;
  const drag = async (by: number) => {
    const box = must(await edge.boundingBox(), "The sidebar edge's box");
    await page.mouse.move(box.x + box.width / 2, 400);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2 + by, 400, { steps: 8 });
    await page.mouse.up();
  };
  const before = await width();
  await drag(60);
  await expect.poll(width).toBeCloseTo(before + 60, 0);
  await drag(-before);
  await expect(edge).toHaveAttribute("aria-valuenow", "52");
  await expect(tasks).toBeVisible();
  await expect(
    tasks.getByRole("link", { name: "Later", exact: true })
  ).toBeVisible();
  await page.reload();
  await expect(edge).toHaveAttribute("aria-valuenow", "52");
  await page.keyboard.press("ControlOrMeta+b");
  await expect(edge).toHaveAttribute("aria-valuenow", "200");
  await edge.focus();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(edge).toHaveAttribute("aria-valuenow", "240");
  // The checks after this one share the page: back to 250.
  await page.evaluate(() => localStorage.removeItem("zero.sidebar"));
  await page.reload();
});

// Settings › Accounts: a Claude token and a Codex login made by their CLIs' own flows (zerod's stand-ins, or the
// mock's), a key typed in, the default, Remove asked first. The browser shows the page to open and the code to type;
// the token never reaches it: in no frame it receives, nowhere on the page. On a zerod with no account yet, New
// task says where to add one. Runs alone too (`--grep Accounts`): it pairs if the page hasn't.
test("Accounts: sign in by the CLIs' own flows, a key, the default, Remove", async () => {
  // Run alone, /new's code is still held back for the first test's typing.
  release();
  const frames: string[] = [];
  page.on("websocket", (socket) =>
    socket.on("framereceived", (frame) => frames.push(String(frame.payload)))
  );
  await page.goto("/settings/accounts");
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  // Settings has its own sidebar, in the tasks' place.
  await expect(
    page
      .getByRole("navigation", { name: "Settings" })
      .or(page.getByLabel("Pairing code"))
  ).toBeVisible();
  if (await page.getByLabel("Pairing code").isVisible()) {
    await pairWithCode(tasks);
    await page.goto("/settings/accounts");
  }
  // By their markup: while a dialog is open, the page behind it is hidden from roles. Not the skeleton's sample, inert
  // as it fades out.
  const accountList = (agent: string) =>
    page.locator(`ul[aria-label="${agent} accounts"]:not([inert] *)`);
  const [claude, codex, openCode] = [
    accountList("Claude Code"),
    accountList("Codex"),
    accountList("OpenCode"),
  ];
  await expect(claude).toBeVisible();
  const empty = (await page.getByText("None yet").count()) === 3;

  // First run: New task points to Accounts while no agent has one; never once one has.
  await page.goto("/");
  await tasks.getByRole("link", { name: "New task" }).click();
  await expect(page.getByLabel("First message")).toBeVisible();
  const pointer = page.getByText("An account for an agent");
  if (empty) {
    await expect(pointer).toBeVisible();
    await shot(page, "first-run");
    await page.getByRole("link", { name: "Add account" }).click();
  } else {
    await expect(pointer).toHaveCount(0);
    await page
      .getByRole("navigation", { name: "Places" })
      .getByRole("link", { name: "Settings" })
      .click();
  }
  await expect(page).toHaveURL(SETTINGS_ACCOUNTS);

  const dialog = page.getByRole("dialog");
  // A token asks its name first (none: Claude), then starts; Claude's /login and Codex's sign-in start at once.
  const add = async (section: string, way: string, name?: string) => {
    await page
      .getByRole("region", { name: section })
      .getByRole("button", { name: "Add account" })
      .click();
    await page.getByRole("menuitem", { name: way }).click();
    if (way !== "Use a long-lived token…") {
      return;
    }
    if (name) {
      await dialog.getByLabel("Name").fill(name);
    }
    await dialog.getByRole("button", { name: "Continue" }).click();
  };

  // Claude's /login: its page in a new tab; signed in there on zerod's machine, or by the code the page shows
  // elsewhere, typed here. The login stays with Claude Code; the account takes its email, no name asked.
  await add("Claude", "Sign in with Claude");
  await expect(dialog.getByLabel("Name")).toHaveCount(0);
  await expect(
    dialog.getByRole("heading", { name: "Sign in with Claude" })
  ).toBeVisible();
  await expect(
    dialog.getByText("keeps the login there: this page never sees it")
  ).toBeVisible();
  const loginPage = dialog.getByRole("link", {
    name: "Open Claude's sign-in page",
  });
  await expect(loginPage).toHaveAttribute("target", "_blank");
  await expect(dialog.getByText("Waiting for you to sign in…")).toBeVisible();
  await expect(claude.getByText("Signing in…")).toBeVisible();
  await shot(page, "sign-in-login");
  await dialog
    .getByLabel("2. If Claude's page shows a code, paste it here.")
    .fill("good-code");
  await dialog.getByRole("button", { name: "Send" }).click();
  await expect(dialog.getByRole("status")).toHaveText(
    "Signed in. New Claude tasks can run as it.",
    { timeout: 15_000 }
  );
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(
    claude.locator("li").filter({ hasText: "you@login.example" }).last()
  ).not.toContainText("Signing in…");

  // Claude's long-lived token: its page in a new tab, the code it shows typed here. A code that isn't one line is
  // refused in place and the sign-in still waits; a wrong code ends it, and Try again starts a new one.
  const accountsIn = (list: Locator) =>
    list.locator("li").filter({ hasNotText: "None yet" });
  const claudeRows = await accountsIn(claude).count();
  await add("Claude", "Use a long-lived token…");
  const open = dialog.getByRole("link", { name: "Open Claude's sign-in page" });
  await expect(open).toHaveAttribute(
    "href",
    "https://claude.example/oauth/authorize?code=true"
  );
  await expect(open).toHaveAttribute("target", "_blank");
  await expect(claude.getByText("Signing in…")).toBeVisible();
  await shot(page, "sign-in-claude");
  const field = dialog.getByLabel("2. Paste the code Claude shows.");
  await field.fill("wrong-code");
  await dialog.getByRole("button", { name: "Send" }).click();
  // Why, in zerod's words.
  await expect(dialog.getByRole("alert")).toHaveText(
    process.env.ZERO_URL
      ? TRY_AGAIN_FOR_A
      : "Claude Code's sign-in ended without a token. Try again for a new page and code."
  );
  await expect(claude.getByText("Signing in…")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Try again" }).click();
  await expect(open).toBeVisible();
  await field.fill("good\u001b[A");
  await dialog.getByRole("button", { name: "Send" }).click();
  await expect(dialog.getByRole("alert")).toHaveText(
    "That isn't a sign-in code: paste the one line the page shows"
  );
  await field.fill("good-code");
  await dialog.getByRole("button", { name: "Send" }).click();
  await expect(dialog.getByRole("status")).toHaveText(
    "Signed in. New Claude tasks can run as it.",
    { timeout: 15_000 }
  );
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(accountsIn(claude)).toHaveCount(claudeRows + 1);
  const token = claude.locator("li").filter({ hasText: CLAUDE }).last();
  await expect(token).toContainText("Subscription");

  // Cancelled mid-way, a sign-in doesn't stay in the list.
  await add("Claude", "Sign in with Claude");
  await expect(open).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(claude.getByText("Signing in…")).toHaveCount(0);

  // Codex: its page and the code to type there, until Codex says it signed in. No name asked: it takes its email.
  await add("Codex", "Sign in with ChatGPT");
  await expect(dialog.getByLabel("Name")).toHaveCount(0);
  await expect(
    dialog.getByRole("link", { name: "Open ChatGPT's sign-in page" })
  ).toHaveAttribute("href", "https://auth.example/codex/device");
  await expect(dialog.getByLabel("Code to type")).toHaveText("WXYZ-12345");
  await expect(dialog.getByText("Waiting for you to sign in…")).toBeVisible();
  await shot(page, "sign-in-codex");
  if (!process.env.ZERO_URL) {
    await op({ op: "finishCodex" });
  }
  await expect(dialog.getByRole("status")).toHaveText(
    "Signed in. New Codex tasks can run as it.",
    { timeout: 15_000 }
  );
  await dialog.getByRole("button", { name: "Done" }).click();
  // Named by the email Codex reports (the fake agent reports none: there it stays Codex, the newest row).
  const login = process.env.ZERO_URL
    ? codex.locator("li").last()
    : codex.locator("li").filter({ hasText: "you@chatgpt.example" });
  await expect(login).not.toContainText("Signing in…");

  // Keys, typed here over zerod's own bridge: Claude's, and OpenCode's for a provider.
  await add("Claude", "Anthropic API key");
  await dialog.getByLabel("Name").fill("Web key");
  await dialog.getByLabel("Key").fill("sk-ant-web-check");
  await dialog.getByRole("button", { name: "Save" }).click();
  const key = claude.locator("li").filter({ hasText: "Web key" });
  await expect(key).toContainText("API key");
  await add("OpenCode", "OpenRouter key");
  await dialog.getByLabel("Key").fill("sk-or-web-check");
  await dialog.getByRole("button", { name: "Save" }).click();
  const router = openCode.locator("li").filter({ hasText: "OpenRouter" });
  await expect(router).toContainText("API key · OPENROUTER_API_KEY");

  // The default: new tasks run as it.
  await key.getByRole("button", { name: "More for Web key" }).click();
  await page.getByRole("menuitem", { name: "Make default" }).click();
  await expect(key.getByText("Default", { exact: true })).toBeVisible();
  await expect(claude.getByText("Default", { exact: true })).toHaveCount(1);
  await shot(page, "accounts");

  // Remove, asked first; each one this test added goes.
  await inTurn(
    [
      [claude, key, "Web key"],
      [openCode, router, "OpenRouter"],
      [claude, token, "Claude"],
      [codex, login, null],
    ] as const,
    async ([list, row, name]) => {
      const before = await accountsIn(list).count();
      await row.getByRole("button", { name: MORE_FOR }).click();
      await page.getByRole("menuitem", { name: "Remove" }).click();
      if (name) {
        await expect(dialog.getByRole("heading")).toHaveText(`Remove ${name}?`);
      }
      await dialog.getByRole("button", { name: "Remove" }).click();
      await expect(dialog).toBeHidden();
      await expect(accountsIn(list)).toHaveCount(before - 1);
    }
  );
  if (!process.env.ZERO_URL) {
    await op({ op: "defaultSignIn", signin: { cli: "claude", id: "c-work" } });
  }

  // The token the stand-in made reached no frame and no page.
  expect(frames.length).toBeGreaterThan(0);
  expect(
    frames.filter((f) => f.includes("FAKEFAKE") || f.includes("sk-ant-oat"))
  ).toEqual([]);
  expect(await page.content()).not.toContain("FAKEFAKE");
});

// The rest of Accounts and models: an account opened shows its usage in tiles, one at its limit says so; Rename names
// it; a model added shows in its agent's card and in the picker, says which accounts can't use it, and goes on Remove.
test("Accounts and models: usage opened, the limit, Rename, a model added and removed", async () => {
  test.skip(
    !!process.env.ZERO_URL,
    "zerod has no renameSignIn yet, and the mock's accounts have the usage to show"
  );
  await page.goto("/settings/accounts");
  const claude = page.locator(
    'ul[aria-label="Claude Code accounts"]:not([inert] *)'
  );
  // Its own row, not the added model's note that names it.
  const home = claude.locator("li").filter({ hasText: YOU_HOME_EXAMPLE });
  const opener = home.getByRole("button", { name: YOU_HOME_EXAMPLE });
  await expect(home.getByText("At its limit", { exact: true })).toBeVisible();
  // Opened: a tile a window, what's used and when it resets.
  await opener.click();
  await expect(opener).toHaveAttribute("aria-expanded", "true");
  await expect(home.getByText("Last 5 hours")).toBeVisible();
  await expect(home.getByText("This week")).toBeVisible();
  await expect(home.getByText("100%", { exact: true })).toBeVisible();
  await expect(home.getByText(RESETS_IN_MINUTES)).toBeVisible();
  await opener.click();
  await expect(home.getByText("Last 5 hours")).toHaveCount(0);

  // Rename, from its menu.
  await home.getByRole("button", { name: "More for you@home.example" }).click();
  await page.getByRole("menuitem", { name: "Rename" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading", { name: "Rename" })).toBeVisible();
  await dialog.getByLabel("Name").fill("Home");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog).toHaveCount(0);
  const renamed = claude.locator("li").filter({ hasText: HOME });
  await expect(renamed).toHaveCount(1);
  // And back, so the other tests find it by its email.
  await renamed.getByRole("button", { name: "More for Home" }).click();
  await page.getByRole("menuitem", { name: "Rename" }).click();
  await dialog.getByLabel("Name").fill("you@home.example");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(home).toHaveCount(1);

  // The model added before (the mock's settings): its id, and the account its provider refused it on.
  const fable = claude.locator("li").filter({ hasText: "Fable 5.2 (1M)" });
  await expect(fable).toContainText("claude-fable-5-2[1m]");
  await expect(fable).not.toContainText("Not on");

  // A model added: in the card, and in New task's picker after Claude Code's own.
  await page
    .getByRole("region", { name: "Claude Code" })
    .getByRole("button", { name: "Add model" })
    .click();
  await expect(
    dialog.getByRole("heading", { name: "Add a Claude Code model" })
  ).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Add" })).toBeDisabled();
  await dialog.getByLabel("ID").fill("claude-mythos-5-2");
  await dialog.getByLabel("Name in the picker").fill("Mythos 5.2");
  await dialog.getByRole("button", { name: "Add" }).click();
  await expect(dialog).toHaveCount(0);
  const mythos = claude.locator("li").filter({ hasText: "Mythos 5.2" });
  await expect(mythos).toContainText("claude-mythos-5-2");
  await page.goto("/new");
  await page.getByRole("combobox", { name: "Model", exact: true }).click();
  await expect(page.getByRole("option", { name: MYTHOS })).toBeVisible();
  await page.keyboard.press("Escape");

  // Removed, asked first.
  await page.goto("/settings/accounts");
  await mythos.getByRole("button", { name: "More for Mythos 5.2" }).click();
  await page.getByRole("menuitem", { name: "Remove" }).click();
  await expect(
    dialog.getByRole("heading", { name: "Remove Mythos 5.2?" })
  ).toBeVisible();
  await dialog.getByRole("button", { name: "Remove" }).click();
  await expect(mythos).toHaveCount(0);
});

// Settings' pages a paired browser may read and set: zerod's own settings, its MCP servers, its workspaces and its
// connections. Each change is read back from zerod by opening the page again.
test("Settings: zerod's own, MCP servers, workspaces, connections", async () => {
  release();
  const frames: string[] = [];
  page.on("websocket", (socket) =>
    socket.on("framereceived", (frame) => frames.push(String(frame.payload)))
  );
  await page.goto("/settings");
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  const nav = page.getByRole("navigation", { name: "Settings" });
  await expect(nav.or(page.getByLabel("Pairing code"))).toBeVisible();
  if (await page.getByLabel("Pairing code").isVisible()) {
    await pairWithCode(tasks);
    await page.goto("/settings");
  }
  // Wide, Settings opens on its first page, Agents (the Mac's order).
  await expect(page).toHaveURL(SETTINGS_AGENTS);
  await page
    .getByRole("navigation", { name: "Settings" })
    .getByRole("link", { name: "Inbox" })
    .click();
  const pick = async (label: string, option: string) => {
    await page.getByRole("combobox", { name: label }).click();
    await page.getByRole("option", { name: option, exact: true }).click();
  };
  const choice = (label: string) => page.getByRole("combobox", { name: label });
  const again = async () => {
    await page.reload();
    await expect(page.locator("[aria-busy=true]")).toHaveCount(0);
  };

  // Inbox: how long an answer can be taken back, and when an ask expires.
  await pick("Undo an answer", "5 s");
  await pick("Unanswered asks expire after", "4 h");
  await again();
  await expect(choice("Undo an answer")).toHaveText("5 s");
  await expect(choice("Unanswered asks expire after")).toHaveText("4 h");
  await shot(page, "settings-inbox");
  await pick("Undo an answer", "2 s");
  await pick("Unanswered asks expire after", "1 h");

  // Agents: a switch, stuck commands (sent whole: a threshold changed keeps the rest), and a context size typed.
  await nav.getByRole("link", { name: "Agents" }).click();
  const plain = page.getByRole("switch", { name: "Plain answers" });
  await expect(plain).toHaveAttribute("aria-checked", "true");
  await plain.click();
  await expect(plain).toHaveAttribute("aria-checked", "false");
  await pick("When a command looks stuck", "Stop it");
  await page
    .getByRole("region", { name: "Tasks" })
    .getByRole("button", { name: "Change" })
    .click();
  const dialog = page.getByRole("dialog");
  await dialog
    .getByLabel("Never stop commands containing")
    .fill("migrate, deploy");
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Never stopped: migrate, deploy.")).toBeVisible();
  await page.getByRole("button", { name: ADVANCED }).click();
  await pick("Summarise conversations at", "Other");
  await page.getByLabel("Context size").fill("350k");
  await page.getByLabel("Context size").press("Enter");
  await again();
  await expect(plain).toHaveAttribute("aria-checked", "false");
  await expect(choice("When a command looks stuck")).toHaveText("Stop it");
  await expect(
    page.getByText(
      "3 min with no output, or 3× its usual time. Never stopped: migrate, deploy."
    )
  ).toBeVisible();
  await page.getByRole("button", { name: ADVANCED }).click();
  await expect(page.getByLabel("Context size")).toHaveValue("350k");
  await shot(page, "settings-agents");
  await plain.click();
  await pick("When a command looks stuck", "Tell me");
  await pick("Summarise conversations at", "CLI's default");
  await expect(page.getByLabel("Context size")).toHaveCount(0);

  // Git: who agents commit as, looked up on GitHub, and whether their key is on that account (GitHub: the mock's only).
  // On zerod: the switch saved whole through configure and read back; no key, so the row says agents commit as you.
  if (process.env.ZERO_URL) {
    const git = page.getByRole("region", { name: "Git" });
    const own = git.getByRole("switch", {
      name: "Agents commit as their own account",
    });
    const was = (await own.getAttribute("aria-checked")) === "true";
    await own.click();
    await expect(own).toHaveAttribute("aria-checked", String(!was));
    await again();
    await expect(own).toHaveAttribute("aria-checked", String(!was));
    if (!was) {
      await expect(git).toContainText(
        "None yet: until Zero has one, agents commit as you."
      );
    }
    await own.click();
    await expect(own).toHaveAttribute("aria-checked", String(was));
  } else {
    const git = page.getByRole("region", { name: "Git" });
    await expect(
      git.getByRole("switch", { name: "Agents commit as their own account" })
    ).toHaveAttribute("aria-checked", "true");
    await expect(git).toContainText(
      "Zero Agent · 1234+zero-agent@users.noreply.github.com"
    );
    await expect(git.getByText("On zero-agent")).toBeVisible();
    await git.getByRole("button", { name: "Change" }).click();
    await dialog.getByLabel("GitHub account").fill("nobody");
    await dialog.getByRole("button", { name: "Use" }).click();
    // The lookup's refusal is said in the dialog, which stays open.
    await expect(dialog.getByRole("alert")).toContainText(
      "GitHub has no account nobody"
    );
    await dialog.getByLabel("GitHub account").fill("@octo");
    await dialog.getByRole("button", { name: "Use" }).click();
    await expect(git).toContainText("octo · 99+octo@users.noreply.github.com");
    await expect(git.getByText("Not on octo")).toBeVisible();
    await again();
    await expect(git.getByText("Not on octo")).toBeVisible();
    await shot(page, "settings-agents-git");
    await git.getByRole("button", { name: "Change" }).click();
    await dialog.getByLabel("GitHub account").fill("zero-agent");
    await dialog.getByRole("button", { name: "Use" }).click();
    await expect(git.getByText("On zero-agent")).toBeVisible();
  }

  // MCP servers: one added with a value kept in Zero's file, turned off, edited (its value kept), deleted.
  await nav.getByRole("link", { name: "MCP servers" }).click();
  const servers = page.getByRole("list", { name: "MCP servers" });
  await expect(servers).toBeVisible();
  await page.getByRole("button", { name: "Add server" }).click();
  await dialog.getByLabel("Name").fill("Web check");
  await dialog.getByLabel("Command").fill("node");
  await dialog.getByLabel("Arguments").fill("server.js --quiet");
  await dialog.getByRole("button", { name: "Add" }).click();
  await dialog.getByLabel("Name").nth(1).fill("WEB_TOKEN");
  await dialog.getByLabel("Value of WEB_TOKEN").fill("web-check-value");
  await shot(page, "settings-mcp-add");
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog).toBeHidden();
  const row = servers.locator("li").filter({ hasText: "Web check" });
  await expect(row).toContainText("node server.js --quiet");
  await expect(row).toContainText("Every workspace");
  const on = row.getByRole("switch", { name: "Web check on" });
  await on.click();
  await expect(on).toHaveAttribute("aria-checked", "false");
  await row.getByRole("button", { name: "More for Web check" }).click();
  await page.getByRole("menuitem", { name: "Edit" }).click();
  await expect(dialog.getByLabel("Value of WEB_TOKEN")).toHaveAttribute(
    "placeholder",
    "Kept (type to change)"
  );
  await expect(dialog.getByLabel("Value of WEB_TOKEN")).toHaveValue("");
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog).toBeHidden();
  await again();
  await expect(on).toHaveAttribute("aria-checked", "false");
  // Turned off and saved again from a list that has no values, the value zerod keeps is still the one typed.
  if (process.env.ZERO_URL) {
    const kept = (
      (await op({ op: "mcpServers" })) as {
        name: string;
        env: { name: string; value?: string }[];
      }[]
    ).find((s) => s.name === "Web check");
    expect(kept?.env.find((v) => v.name === "WEB_TOKEN")?.value).toBe(
      "web-check-value"
    );
  }
  await shot(page, "settings-mcp");
  // A URL server's sign-in: its page as a link, finished only in a browser on zerod's machine (Claude's: the mock's).
  if (!process.env.ZERO_URL) {
    await servers
      .locator("li")
      .filter({ hasText: "Linear" })
      .getByRole("button", { name: "More for Linear" })
      .click();
    await page.getByRole("menuitem", { name: "Sign in" }).click();
    await expect(
      dialog.getByRole("heading", { name: "Sign in to Linear" })
    ).toBeVisible();
    await expect(
      dialog.getByRole("link", { name: "Open the sign-in page" })
    ).toHaveAttribute("href", "https://mcp.example/authorize?server=linear");
    await expect(dialog).toContainText("finishes only in a browser here");
    await shot(page, "settings-mcp-signin");
    await dialog.getByRole("button", { name: "Done" }).click();
    await expect(dialog).toBeHidden();
  }
  await row.getByRole("button", { name: "More for Web check" }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  await dialog.getByRole("button", { name: "Delete" }).click();
  await expect(row).toHaveCount(0);
  // The value went to zerod and stays there: no frame to the page carried it back.
  expect(frames.filter((f) => f.includes("web-check-value"))).toEqual([]);

  // Workspaces: one renamed, moved and deleted; a project folder removed from Zero.
  // Named for this run, so a run cut short leaves nothing the next one trips on.
  const [space, room] = ["space", "room"].map(
    (n) => `Web check ${n} ${Date.now() % 100_000}`
  );
  // On zerod a throwaway folder; on the mock, one of its canned home's.
  const dir = process.env.ZERO_URL
    ? mkdtempSync(`${tmpdir()}/web-check-`)
    : "/Users/you/Desktop";
  const folder = dir.slice(dir.lastIndexOf("/") + 1);
  await op({ op: "addProjectFolder", cwd: dir });
  await nav.getByRole("link", { name: "Workspaces" }).click();
  // Added as the user adds one (only the app or a page may: an agent's socket may not).
  await page.getByRole("link", { name: "Add workspace" }).click();
  await page.getByLabel("Name").fill(space);
  await page.getByRole("button", { name: "Create workspace" }).click();
  await expect(page).not.toHaveURL(WORKSPACES_NEW);
  await page.goto("/settings/projects");
  const rail = page.locator('ul[aria-label="Workspaces"]');
  await rail
    .locator("li")
    .filter({ hasText: space })
    .getByRole("button", { name: `More for ${space}` })
    .click();
  await page.getByRole("menuitem", { name: "Edit" }).click();
  await dialog.getByLabel("Name").fill(room);
  await dialog.getByRole("button", { name: "Save" }).click();
  const roomRow = rail.locator("li").filter({ hasText: room });
  await expect(roomRow).toBeVisible();
  const at = async () =>
    (await rail.locator("li").allTextContents()).findIndex((t) =>
      t.includes(room)
    );
  const before = await at();
  await roomRow.getByRole("button", { name: `More for ${room}` }).click();
  await page.getByRole("menuitem", { name: "Move up" }).click();
  await expect.poll(at).toBe(before - 1);
  await shot(page, "settings-workspaces");
  await roomRow.getByRole("button", { name: `More for ${room}` }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  await dialog.getByRole("button", { name: "Delete" }).click();
  await expect(roomRow).toHaveCount(0);
  const project = page
    .locator('ul[aria-label="Projects"] li')
    .filter({ hasText: folder });
  await project.getByRole("button", { name: MORE_FOR }).click();
  await page.getByRole("menuitem", { name: "Remove from Zero" }).click();
  await expect(project).toHaveCount(0);
  if (process.env.ZERO_URL) {
    rmSync(dir, { recursive: true, force: true });
  }

  // Connections ask GitHub, Linear and Slack themselves: the mock's only.
  if (process.env.ZERO_URL) {
    return;
  }
  await nav.getByRole("link", { name: "GitHub" }).click();
  await expect(page.getByText("Connected as you")).toBeVisible();

  // Linear: its page in a new tab; once the user allows Zero there, connected.
  await page
    .context()
    .route(LINEAR_EXAMPLE, (route) => route.fulfill({ body: "Linear" }));
  await nav.getByRole("link", { name: "Linear" }).click();
  const tab = page.waitForEvent("popup");
  await page.getByRole("button", { name: "Connect" }).click();
  await (await tab).close();
  await expect(
    page.getByRole("button", { name: "Open Linear again" })
  ).toBeVisible();
  await expect(
    page.getByText("Waiting for you to finish in Linear…")
  ).toBeVisible();
  await op({ op: "finishLinear" });
  await expect(page.getByText("Connected to Acme")).toBeVisible({
    timeout: 10_000,
  });
  await page.getByRole("button", { name: "Disconnect" }).click();
  await dialog.getByRole("button", { name: "Disconnect" }).click();
  await expect(page.getByRole("button", { name: "Connect" })).toBeVisible();

  // Slack: a token Slack refuses, said in the dialog; a good one adds its workspace. Letting agents post, once
  // connected, says what Slack needs.
  await nav.getByRole("link", { name: "Slack" }).click();
  const teams = page.locator('ul[aria-label="Workspaces"]');
  await expect(teams.getByText("Acme", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Connect Slack" }).click();
  await expect(
    dialog.getByRole("link", { name: "Open Slack" })
  ).toHaveAttribute("href", MANIFEST_JSON);
  await dialog.getByPlaceholder("xoxp-…").fill("xoxp-bad");
  await dialog.getByRole("button", { name: "Connect" }).click();
  await expect(dialog.getByRole("alert")).toHaveText(
    "Slack auth.test: invalid_auth"
  );
  await dialog.getByPlaceholder("xoxp-…").fill("xoxp-good");
  await dialog.getByRole("button", { name: "Connect" }).click();
  await expect(dialog).toBeHidden();
  await expect(teams.getByText("Side project", { exact: true })).toBeVisible();
  await page.getByRole("switch", { name: "Let agents post" }).click();
  await expect(dialog).toContainText("reinstall the app");
  await shot(page, "settings-slack");
  await dialog.getByRole("button", { name: "OK" }).click();
  await page.getByRole("switch", { name: "Let agents post" }).click();
  await dialog.getByRole("button", { name: "OK" }).click();
  await expect(dialog).toBeHidden();
  await teams
    .locator("li")
    .filter({ hasText: "Side project" })
    .getByRole("button", { name: "Disconnect" })
    .click();
  await dialog.getByRole("button", { name: "Disconnect" }).click();
  await expect(teams.getByText("Side project", { exact: true })).toHaveCount(0);
  expect(frames.filter((f) => f.includes("xoxp-"))).toEqual([]);
});

// Devices: one list (this browser first), another removed, and one Add: a link for 5 minutes, its QR code and code. A
// zerod not on a relay refuses a link, and Add stays off with its reason.
test("Settings › Devices: the list, Remove, Add", async () => {
  await page.goto("/settings/devices");
  const list = page.locator('ul[aria-label="Phones and browsers"]');
  const rows = list.locator("li");
  await expect(rows.first()).toContainText("This browser");
  const dialog = page.getByRole("dialog");
  const add = page.getByRole("button", { name: "Add a phone or browser" });
  if (process.env.ZERO_URL) {
    // Started without --relay: hello says so, and Add is off from the start with zerod's words.
    await expect(add).toBeDisabled();
    await expect(add).toHaveAttribute("title", ISNT_ON_A);
    // Paired with its browser's name; renamed here, zerod keeps the new one and its devices event shows it.
    await expect(rows.first()).toContainText(WORD_ON_WORD);
    await rows.first().getByRole("button", { name: MORE_FOR }).click();
    await page.getByRole("menuitem", { name: "Rename" }).click();
    await dialog.getByLabel("Name").fill("Work  laptop");
    await dialog.getByRole("button", { name: "Save" }).click();
    await expect(rows.first()).toContainText("Work laptop");
    await shot(page, "settings-devices");
    // Another browser removed: zerod's devices event lists one fewer.
    const before = await rows.count();
    if (before > 1) {
      await rows.nth(1).getByRole("button", { name: MORE_FOR }).click();
      await page.getByRole("menuitem", { name: "Remove" }).click();
      await dialog.getByRole("button", { name: "Remove" }).click();
      await expect(rows).toHaveCount(before - 1);
    }
    return;
  }
  await expect(list.locator("li").filter({ hasText: "iPhone" })).toContainText(
    "Not connected · seen 3 h ago"
  );
  await expect(
    list.locator("li").filter({ hasText: "Firefox on Linux" })
  ).toContainText("Connected through the relay");
  await shot(page, "settings-devices");

  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await add.click();
  await expect(
    dialog.getByRole("img", { name: "QR code of the link" })
  ).toBeVisible();
  await expect(dialog).toContainText("In another browser: open this link.");
  await expect(dialog.getByRole("timer")).toHaveText("Ends in 5:00");
  await dialog.getByRole("button", { name: "Copy link" }).first().click(); // the browser's, above Add a Mac's
  await expect(dialog.getByRole("button", { name: "Copied" })).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
    "https://console.withzero.dev/#relay=wss%3A%2F%2Frelay.withzero.dev&mac=mock-mac&key=mock-key&code=731204"
  );
  await shot(page, "settings-devices-add");
  await page.clock.fastForward("05:01");
  await op({ op: "mockClock", ms: 301_000 });
  await expect(dialog.getByRole("timer")).toHaveText("This link ended.");
  await expect(
    dialog.getByRole("img", { name: "QR code of the link" })
  ).toHaveCount(0);
  await dialog.getByRole("button", { name: "New link" }).click();
  await expect(dialog.getByRole("timer")).toHaveText("Ends in 5:00");
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(dialog).toBeHidden();

  // This browser paired under its browser and system, from its user agent (Playwright's Desktop Chrome: Windows).
  await expect(rows.first()).toContainText("Chrome on Windows");
  // A device paired elsewhere: told to every device, a line here for a minute, and the list again.
  const lately = page.getByRole("status");
  await op({ op: "mockDeviceAdded", name: "Safari on macOS" });
  await expect(lately).toHaveText("Safari on macOS was added");
  const safari = list.locator("li").filter({ hasText: "Safari on macOS" });
  await expect(safari).toBeVisible();
  // Renamed.
  await safari
    .getByRole("button", { name: "More for Safari on macOS" })
    .click();
  await page.getByRole("menuitem", { name: "Rename" }).click();
  await dialog.getByLabel("Name").fill("Work laptop");
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog).toBeHidden();
  await expect(
    list.locator("li").filter({ hasText: "Work laptop" })
  ).toBeVisible();
  await shot(page, "settings-devices-added");
  await page.clock.fastForward("01:01");
  await op({ op: "mockClock", ms: 61_000 });
  await expect(lately).toHaveCount(0);

  // Removing this browser would sign this page out: asked, and said so; kept here.
  await rows.first().getByRole("button", { name: MORE_FOR }).click();
  await page.getByRole("menuitem", { name: "Remove" }).click();
  await expect(dialog).toContainText("This page signs out of Zero");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  const firefox = list.locator("li").filter({ hasText: "Firefox on Linux" });
  await firefox
    .getByRole("button", { name: "More for Firefox on Linux" })
    .click();
  await page.getByRole("menuitem", { name: "Remove" }).click();
  await expect(dialog).toContainText("It can't reach Zero any more");
  await dialog.getByRole("button", { name: "Remove" }).click();
  await expect(firefox).toHaveCount(0);
  await expect(page.getByRole("status")).toHaveText(
    "Firefox on Linux was removed"
  );

  await op({ op: "mockRelay", on: false });
  await add.click();
  await expect(page.getByRole("alert")).toContainText("isn't on a relay");
  await expect(add).toBeDisabled();
  await expect(add).toHaveAttribute("title", ISNT_ON_A);
  // Known from hello at once: Add is off from the start, before any link is asked for.
  await page.reload();
  await expect(rows.first()).toContainText("This browser");
  await expect(add).toBeDisabled();
  await expect(add).toHaveAttribute(
    "title",
    "Zero isn't on a relay: start it with --relay to add a browser elsewhere"
  );
  await op({ op: "mockRelay", on: true });
});

// Restart zerod, at once as the Mac does: the page's connection closes and it connects again by itself.
test("Settings › Advanced: Restart zerod", async () => {
  await page.goto("/settings/advanced");
  // Connected again: a new socket proved this browser's key.
  let authed = 0;
  page.on("websocket", (socket) =>
    socket.on("framereceived", (f) => {
      if (String(f.payload).includes('"authed"')) {
        authed += 1;
      }
    })
  );
  // The Mac's: at once, no confirm.
  await page.getByRole("region", { name: "Repair" }).scrollIntoViewIfNeeded();
  await shot(page, "settings-restart");
  authed = 0;
  await page
    .getByRole("region", { name: "Repair" })
    .getByRole("button", { name: "Restart Zero" })
    .click();
  await expect.poll(() => authed, { timeout: 30_000 }).toBeGreaterThan(0);
  // Back: the page reads zerod again (a change saved and read back).
  await expect(page.locator("[aria-busy=true]")).toHaveCount(0);
  const plain = page.getByRole("switch", { name: "Plain answers" });
  await plain.click();
  await expect(plain).toHaveAttribute("aria-checked", "false");
  await plain.click();
  await expect(plain).toHaveAttribute("aria-checked", "true");
});

// Accounts: the turns by day above the agents (each day's by account on hover), and each account's usage as its rings,
// its figures in words on hover. zerod's fake agents have no usage: its turns only.
test("Settings › Accounts: activity and usage", async () => {
  await page.goto("/settings/accounts");
  const graph = page.getByRole("img", { name: TURNS_BY_DAY });
  await expect(graph).toBeVisible();
  if (process.env.ZERO_URL) {
    await expect(graph).toHaveAttribute("aria-label", TURNS_SINCE_COUNTED_FROM);
    await shot(page, "settings-accounts-activity");
    return;
  }
  await expect(graph).toHaveAttribute("aria-label", TURNS_BY_DAY_TURNS);
  // A day's turns, then each account's by name.
  const day = graph
    .locator("rect")
    .filter({ has: page.locator("title", { hasText: "you@work.example: " }) })
    .first();
  await expect(day.locator("title")).toHaveText(TURNS_YOU_WORK_EXAMPLE);
  const work = page
    .locator('ul[aria-label="Claude Code accounts"] li')
    .filter({ hasText: "you@work.example" });
  await expect(work.locator('span[title^="5 h"]')).toHaveAttribute(
    "title",
    USAGE_LINES
  );
  const home = page
    .locator('ul[aria-label="Claude Code accounts"] li')
    .filter({ hasText: "you@home.example" });
  await expect(home.locator('span[title^="At its limit until "]')).toHaveCount(
    1
  );
  await shot(page, "settings-accounts-activity");
});

// An account change a browser asked for through the relay: only zerod's own page answers it (account.rs `allowed`).
// Here (loopback) it has Allow and Don't allow and its 5 minutes; an answer zerod refuses says why in the card. As a
// page through the relay (the checks' switch, dev builds only), it is read-only, and so are the other relay gates.
test("the Inbox: an account change allowed only on this machine", async () => {
  if (process.env.ZERO_URL) {
    return;
  }
  const title = "Allow changing your Zero account's password?";
  await op({ op: "mockAllowAsk" });
  await page.goto("/inbox");
  const inbox = page.getByRole("region", { name: "Waiting on you" });
  await openAsk(inbox, title);
  const card = inbox
    .locator("li")
    .filter({ has: page.getByRole("heading", { name: title }) });
  await expect(card.getByRole("timer")).toHaveText(ENDS_IN);
  await expect(card).toContainText("Allow it only if you did this yourself.");
  await expect(card).not.toContainText("Answer it in");
  await expect(card.getByRole("button", { name: "Don't allow" })).toBeVisible();
  await shot(page, "inbox-allow");
  // An answer refused (as through the relay): said plainly, and the card stays.
  await op({ op: "mockAnswerHere", on: false });
  await card.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(card.getByRole("alert")).toHaveText(
    "Answer it in Zero's page on its own machine"
  );
  await op({ op: "mockAnswerHere", on: true });

  // As a page through the relay: no answer here, the sentence in its place; a number key does nothing.
  await page.evaluate(() => localStorage.setItem("zero.checks.relayed", "1"));
  await page.reload();
  await openAsk(inbox, title);
  await expect(card).toContainText(
    "Answer this in Zero on the machine itself."
  );
  await expect(
    card.getByRole("button", { name: "Allow", exact: true })
  ).toHaveCount(0);
  await page.keyboard.press("1");
  await expect(card.getByRole("timer")).toBeVisible();
  await shot(page, "inbox-allow-relayed");
  // The other gates over a relay: Add device and Remove for another device, and every MCP edit.
  await page.goto("/settings/devices");
  const add = page.getByRole("button", { name: "Add a phone or browser" });
  await expect(add).toBeDisabled();
  await expect(add).toHaveAttribute("title", ON_THE_MACHINE_ITSELF);
  const rows = page.locator('ul[aria-label="Phones and browsers"] li');
  await rows.nth(1).getByRole("button", { name: MORE_FOR }).click();
  await expect(page.getByRole("menuitem", { name: "Remove" })).toHaveAttribute(
    "aria-disabled",
    "true"
  );
  await expect(page.getByRole("menuitem", { name: "Rename" })).toHaveAttribute(
    "aria-disabled",
    "true"
  );
  await page.keyboard.press("Escape");
  await page.goto("/settings/tools");
  await expect(page.getByRole("button", { name: "Add server" })).toBeDisabled();
  await expect(page.getByRole("switch").first()).toBeDisabled();
  await page.evaluate(() => localStorage.removeItem("zero.checks.relayed"));

  // Here again: Allow answers it, and it leaves Waiting on you.
  await page.goto("/inbox");
  await openAsk(inbox, title);
  await card.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(inbox.getByRole("heading", { name: title })).toHaveCount(0);

  // Its time run out: "Ended", its rows off and a number key doing nothing, the card kept until zerod takes it away.
  await op({ op: "mockAllowAsk" });
  await openAsk(inbox, title);
  await page.clock.fastForward("05:01");
  await expect(card.getByRole("timer")).toHaveText("Ended");
  await expect(
    card.getByRole("button", { name: "Allow", exact: true })
  ).toBeDisabled();
  await expect(
    card.getByRole("button", { name: "Don't allow" })
  ).toBeDisabled();
  await page.keyboard.press("1");
  await expect(inbox.getByRole("heading", { name: title })).toBeVisible();
});

// Scratchpads, as the Mac's page: the tree, a pad read (its title heading folded, a section link followed) and written
// (with its revision, 600 ms after the last key), a change elsewhere said over unsaved text (Keep mine, Take theirs),
// rename, search, a new folder and pad, a move, the Trash. Its pads are made by an agent's tools, so it runs on both.
test("Scratchpads: read, write, a conflict, rename, move, the Trash", async () => {
  const tool = (name: string, args: Record<string, unknown>) =>
    op({ op: "pad", tool: name, args }) as Promise<{
      id: string;
      content: string;
      folder: string;
    }>;
  // Folders of this run's own: zerod keeps pads between runs.
  const run = Date.now().toString(36);
  const [checks, ideas] = [`Checks ${run}`, `Ideas ${run}`];
  const notes = await tool("create", {
    title: "Check notes",
    folder: checks,
    content:
      "# Check notes\n\nIntro.\n\n## Findings\n\nRead more than written.\n",
  });
  const plan = await tool("create", {
    title: "Check plan",
    folder: `${checks}/Inner`,
    content: `# Check plan\n\n1. **Bold step**\n\nSee [the findings](zero://pad/${notes.id}#findings).\n`,
  });
  // An agent's pads are in Zero's workspace: the page shows that one's (an earlier check may have picked another).
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Places" })
    .getByRole("button", { name: "Zero", exact: true })
    .click();
  await page.getByRole("link", { name: "Scratchpads" }).click();
  await expect(page).toHaveURL(PADS);
  const list = page.getByRole("list", { name: "Scratchpads" });
  if (!process.env.ZERO_URL) {
    await expect(list).not.toContainText("Billing ideas");
  }
  // Opened unless open already (the first pad shown opens its folders).
  const unfold = async (name: string, inside = list) => {
    const folder = inside.getByRole("button", { name, exact: true });
    if ((await folder.getAttribute("aria-expanded")) !== "true") {
      await folder.click();
    }
  };
  await unfold(checks);
  const ours = list
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: checks, exact: true }) });
  await unfold("Inner", ours);
  await ours.getByRole("link", { name: "Check plan", exact: true }).click();
  const main = page.getByRole("main").locator("article");
  await expect(
    main.locator("header").getByRole("heading", { level: 1 })
  ).toHaveText("Check plan");
  await expect(main.getByText("Bold step")).toBeVisible();
  await shot(page, "pads");

  // A pad link opens the pad, at its section.
  await main.getByRole("link", { name: "the findings" }).click();
  await expect(page).toHaveURL(new RegExp(`/pads/${notes.id}#findings$`, "u"));
  await expect(page.locator("#findings")).toBeInViewport();

  // Written as Markdown, with the revision read.
  await main.getByRole("button", { name: "Edit" }).click();
  // Its "# <title>" line left out (the header has the title) and put back on each write.
  const area = main.getByLabel("Markdown");
  await expect(area).toHaveValue(INTRO);
  await area.fill(`${await area.inputValue()}\nMore.\n`);
  await expect
    .poll(async () => (await tool("read", { pad: notes.id })).content)
    .toMatch(CHECK_NOTES_INTRO_MORE);

  // Changed by an agent while unsaved text waits: said, never written over; the user picks.
  await area.fill(`${await area.inputValue()}Mine.\n`);
  await tool("write", { pad: notes.id, content: "# Check notes\n\nTheirs.\n" });
  const banner = page
    .getByRole("alert")
    .filter({ hasText: "Changed elsewhere while you were typing." });
  await expect(banner).toBeVisible();
  await shot(page, "pads-conflict");
  await banner.getByRole("button", { name: "Keep mine" }).click();
  await expect(banner).toHaveCount(0);
  await expect
    .poll(async () => (await tool("read", { pad: notes.id })).content)
    .toContain("Mine.");
  await area.fill(`${await area.inputValue()}Again.\n`);
  await tool("write", {
    pad: notes.id,
    content: "# Check notes\n\nTheirs again.\n",
  });
  await banner.getByRole("button", { name: "Take theirs" }).click();
  await expect(area).toHaveValue("Theirs again.\n");
  await main.getByRole("button", { name: "Done" }).click();
  await expect(main.getByText("Theirs again.")).toBeVisible();

  // Renamed in place; found by its title or folder.
  await main.locator("header").getByRole("heading", { level: 1 }).click();
  await main.getByLabel("Title").fill("Check notes renamed");
  await main.getByLabel("Title").press("Enter");
  await expect(
    main.locator("header").getByRole("heading", { level: 1 })
  ).toHaveText("Check notes renamed");
  await expect(
    ours.getByRole("link", { name: "Check notes renamed", exact: true })
  ).toBeVisible();
  // Written after the rename (its first line no longer the title): only what was typed is added.
  const renamed = (await tool("read", { pad: notes.id })).content;
  await main.getByRole("button", { name: "Edit" }).click();
  await area.fill(`${await area.inputValue()}Renamed.\n`);
  await expect
    .poll(async () => (await tool("read", { pad: notes.id })).content)
    .toBe(`${renamed}Renamed.\n`);
  await main.getByRole("button", { name: "Done" }).click();
  const search = page.getByRole("searchbox", { name: "Search" });
  await search.fill("renamed");
  await expect(
    list
      .getByRole("link", { name: CHECK_NOTES_RENAMED })
      .filter({ hasText: checks })
  ).toBeVisible();
  await search.fill("zzzz");
  await expect(list).toContainText("No matches");
  await search.press("Escape");

  // A new folder, a new pad opened to be written, moved into the folder.
  await page.getByRole("button", { name: "New folder" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill(ideas);
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(
    list.getByRole("button", { name: ideas, exact: true })
  ).toBeVisible();
  await page.getByRole("button", { name: "New scratchpad" }).click();
  await expect(main.getByLabel("Markdown")).toBeFocused();
  // "Untitled", or "Untitled 2" where an earlier run left one (zerod numbers a taken name).
  const heading = main.locator("header").getByRole("heading", { level: 1 });
  await expect(heading).toHaveText(UNTITLED);
  const untitled = await heading.textContent();
  const [, made] = page.url().split("/pads/");
  // Typed into: what was typed, after its title line if it has one, never blank lines before it.
  const blank = (await tool("read", { pad: made })).content;
  await main.getByLabel("Markdown").fill("First words.\n");
  // The words after what the new pad held, a blank line between.
  let written = "First words.\n";
  if (blank) {
    written = blank.endsWith("\n")
      ? `${blank}First words.\n`
      : `${blank}\n\nFirst words.\n`;
  }
  await expect
    .poll(async () => (await tool("read", { pad: made })).content)
    .toBe(written);
  await list
    .getByRole("button", { name: `More for ${untitled}`, exact: true })
    .click();
  await page.getByRole("menuitem", { name: "Move to folder" }).click();
  await page.getByRole("menuitem", { name: ideas }).click();
  await expect
    .poll(async () => (await tool("read", { pad: made })).folder)
    .toBe(ideas);

  // To the Trash, put back (it opens), then deleted forever after a Confirm.
  await ours
    .getByRole("button", { name: "More for Check plan", exact: true })
    .click();
  await page.getByRole("menuitem", { name: "Move to Trash" }).click();
  const trash = list.getByRole("button", { name: "Trash", exact: true });
  await trash.click();
  await list
    .getByRole("button", { name: "More for Check plan", exact: true })
    .click();
  await page.getByRole("menuitem", { name: "Put back" }).click();
  await expect(page).toHaveURL(new RegExp(`/pads/${plan.id}$`, "u"));
  await list
    .getByRole("button", { name: "More for Check plan", exact: true })
    .click();
  await page.getByRole("menuitem", { name: "Move to Trash" }).click();
  await list
    .getByRole("button", { name: "More for Check plan", exact: true })
    .click();
  await page.getByRole("menuitem", { name: "Delete forever" }).click();
  await expect(dialog).toContainText("It can't be put back.");
  await dialog.getByRole("button", { name: "Delete" }).click();
  await expect(list.getByText("Check plan")).toHaveCount(0);
});

// Last, as it ends this page's pairing: this browser removed from Devices, and the page asks for a code again.
// Notifications (lib/notify.ts): Chrome's, from the open page. Told only while the user is away from it, one per task,
// replaced by its next; a click opens the task; read there, its reply settles to read (`seen`). Chrome's own
// notification is stood in for, so nothing reaches the screen.
test("notifications: told while away, a click opens the task, read settles Replied", async () => {
  await page.context().grantPermissions(["notifications"]);
  await page.addInitScript(() => {
    const w = window as any;
    w.notes = [];
    w.away = false;
    Document.prototype.hasFocus = () => !w.away;
    w.Notification = class {
      static permission = "granted";
      static requestPermission = async () => "granted";
      onclick: (() => void) | null = null;
      onclose: (() => void) | null = null;
      closed = false;
      title: string;
      options: { body: string; tag: string };
      constructor(title: string, options: { body: string; tag: string }) {
        this.title = title;
        this.options = options;
        w.notes.push(this);
      }
      close() {
        this.closed = true;
      }
    };
  });
  await page.goto("/");
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  await expect(tasks).toBeVisible();

  // Settings › Notifications: on once Chrome allows them, and off for this browser alone.
  await page.goto("/settings/notifications");
  const toggle = page.getByRole("switch", { name: "Show notifications" });
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");

  await page.goto("/");
  await start("Tell me when you're done");
  const [, id] = page.url().split("/t/");
  await expect(
    page.getByRole("main").getByText("Fake reply to: Tell me when you're done")
  ).toBeVisible();
  // Looking at it as it replied: no notification, and the reply is read.
  const icon = tasks.locator(
    `a[href="/t/${id}"] [title="Replied"] > :first-child`
  );
  await expect(icon).toHaveClass(TEXT_FAINT);
  expect(await page.evaluate(() => (window as any).notes.length)).toBe(0);

  // Away: the next reply is told, with the task's name and its words.
  const message = page.getByLabel("Message");
  await message.fill("And once more");
  await page.evaluate(() => {
    (window as any).away = true;
    return (window as any).away;
  });
  await message.press("Enter");
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as any).notes.map((n: any) => [
          n.options.tag,
          n.title,
          n.options.body,
        ])
      )
    )
    .toEqual([
      [id, "Tell me when you're done", "Replied: Fake reply to: And once more"],
    ]);
  // Unread while away. The tab's title counts the tasks that need the user (the mock's own among them): a reply isn't one.
  await expect(icon).toHaveClass(TEXT_INK);
  const needing = Number((await page.title()).match(ZERO)?.[1] ?? 0);

  // A click opens the task from elsewhere, and back at it, its reply is read.
  await tasks.getByRole("link", { name: "New task" }).click();
  await page.evaluate(() => {
    (window as any).away = false;
    return (window as any).away;
  });
  await page.evaluate(() => (window as any).notes[0].onclick());
  await expect(page).toHaveURL(new RegExp(`/t/${id}$`, "u"));
  expect(await page.evaluate(() => (window as any).notes[0].closed)).toBe(true);
  await page.mouse.move(400, 300);
  await expect(icon).toHaveClass(TEXT_FAINT);

  const tags = () =>
    page.evaluate(() => (window as any).notes.map((n: any) => n.options.tag));
  // A note only tells: nothing.
  await page.evaluate(() => {
    (window as any).away = true;
    return (window as any).away;
  });
  await note(id, "Looking into it");
  await page.waitForTimeout(500);
  expect(await tags()).toEqual([id]);

  // A task's ask while away: told once, as its task (never again as an ask of its own); the title counts it;
  // answered, it's closed.
  await message.fill("Please ask me first");
  await message.press("Enter");
  await expect.poll(tags).toEqual([id, id]);
  expect(
    await page.evaluate(() => (window as any).notes[1].options.body)
  ).not.toMatch(REPLIED);
  await expect(page).toHaveTitle(`(${needing + 1}) Zero`);
  await page.evaluate(() => {
    (window as any).away = false;
    return (window as any).away;
  });
  await page
    .getByRole("region", { name: "Ask" })
    .getByRole("button", { name: YES })
    .click();
  await expect(page).toHaveTitle(needing ? `(${needing}) Zero` : "Zero");
  await expect
    .poll(() => page.evaluate(() => (window as any).notes[1].closed))
    .toBe(true);

  // An ask no task asked (a terminal's `zero ask`): told as its agent's, opening the Inbox; answered there, closed.
  await page.evaluate(() => {
    (window as any).away = true;
    return (window as any).away;
  });
  const terminal = {
    name: "terminal-notify",
    host: "mac",
    cwd: "",
    runtime: "zero",
  };
  await create(id, {
    kind: "choice",
    title: "Deploy the docs now?",
    options: ["Deploy", "Not yet"],
    agent: terminal,
  });
  await expect.poll(async () => (await tags()).at(-1)).toMatch(ASK_ID);
  expect(
    await page.evaluate(() => [
      (window as any).notes.at(-1).title,
      (window as any).notes.at(-1).options.body,
    ])
  ).toEqual(["terminal-notify", "Deploy the docs now?"]);
  await page.evaluate(() => {
    (window as any).away = false;
    return (window as any).away;
  });
  await page.evaluate(() => (window as any).notes.at(-1).onclick());
  await expect(page).toHaveURL(INBOX_PATH);
  const inbox = page.getByRole("region", { name: "Waiting on you" });
  await openAsk(inbox, "Deploy the docs now?");
  await inbox.getByRole("button", { name: "Not yet", exact: true }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).notes.at(-1).closed))
    .toBe(true);
});

// The task's menu, as the Mac's (task-menu.tsx): renamed, its status set, paused and resumed, its agent restarted, put
// under another lead and let go, asked where it is, introduced to another task, copied, and saved for later.
test("the task's menu: rename, status, pause, a lead, a status update, copy, save for later", async () => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await start("Menu me");
  const [, id] = page.url().split("/t/");
  const main = page.getByRole("main");
  await expect(main.getByText("Fake reply to: Menu me")).toBeVisible();
  const more = page.getByRole("button", { name: "More" });
  const item = (name: string) =>
    page.getByRole("menuitem", { name, exact: true });
  const title = page.locator("header h1");

  // Renamed: the page's name. A ticket given while the page was open stays with it. (The checks read the page and
  // its menu, not the sidebar, which an earlier check may leave as icons or on another workspace.)
  await op({ op: "label", session: id, label: "Menu me", ticket: "WEB-77" });
  await more.click();
  await item("Rename task").click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill("Renamed from the menu");
  await shot(page, "task-menu-rename");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog).toBeHidden();
  await expect(title).toHaveAttribute("title", "Renamed from the menu");
  expect(
    (
      (await op({ op: "recent", session: id })) as {
        conversation: { ticket?: string };
      }
    ).conversation.ticket
  ).toBe("WEB-77");
  // Shown at once while zerod is slow; refused, back to the name zerod has, saying why.
  await op({ op: "mockSlow", ms: 1500, fail: ["label"] });
  await more.click();
  await item("Rename task").click();
  await dialog.getByLabel("Name").fill("Refused name");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog).toBeHidden();
  await expect(title).toHaveAttribute("title", "Refused name");
  await expect(
    page.getByRole("dialog", { name: "Something went wrong" })
  ).toContainText("Zero couldn't rename it: The mock refused label");
  await expect(title).toHaveAttribute("title", "Renamed from the menu");
  await op({ op: "mockSlow" });
  await page
    .getByRole("dialog", { name: "Something went wrong" })
    .getByRole("button", { name: "OK" })
    .click();

  // The user's word on where it stands, ticked in the menu once it holds.
  await more.click();
  await item("Status").click();
  await item("Waiting").click();
  await more.click();
  await item("Status").hover();
  await expect(item("Waiting")).toHaveAttribute("data-current", "true");
  await shot(page, "task-menu-status");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");

  // Paused, then Resume in Pause's place; idle, Restart agent asks nothing.
  await more.click();
  await item("Pause").click();
  await more.click();
  await expect(item("Resume")).toBeVisible();
  await expect(item("Restart agent")).toHaveCount(0);
  await item("Resume").click();
  await more.click();
  await expect(item("Pause")).toBeVisible();
  await item("Restart agent").click();
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Under another lead: its name before the task's, and Detach from lead in Move under's place.
  await more.click();
  await item("Move under").click();
  const lead = page
    .getByRole("menu")
    .filter({ hasNot: item("Rename task") })
    .getByRole("menuitem")
    .first();
  const leadName = must(await lead.textContent(), "The lead's name").trim();
  await lead.click();
  await expect(title).toHaveAttribute(
    "title",
    `${leadName} › Renamed from the menu`
  );
  await more.click();
  await expect(item("Save for later")).toHaveCount(0);
  await item("Detach from lead").click();
  await expect(title).toHaveAttribute("title", "Renamed from the menu");

  // Asked where it is: Zero's words go to the agent, a line of the conversation.
  await more.click();
  await item("Ask for a status update").click();
  await expect(main.getByText(ZERO_THE_USER_ASKED)).toBeVisible();

  // Work with another: picked from the other tasks, both told.
  await more.click();
  await item("Work with").click();
  await expect(
    dialog.getByRole("heading", { name: "Work with another task" })
  ).toBeVisible();
  await expect(
    dialog.getByRole("button", { name: "Work together" })
  ).toBeDisabled();
  await dialog.getByRole("option").first().click();
  await dialog.getByRole("button", { name: "Work together" }).click();
  await expect(dialog).toBeHidden();

  // Copied: its id, and its link on this page.
  await more.click();
  await item("Copy").click();
  await item("Copy ID").click();
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe(id);
  await more.click();
  await item("Copy").click();
  await item("Copy link").click();
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe(new URL(`/t/${id}`, page.url()).href);

  // Saved for later: out of the list, home, and in Later.
  await more.click();
  await item("Save for later").click();
  await expect(page).toHaveURL(TRAILING_SLASH);
  await expect(
    page
      .getByRole("navigation", { name: "Tasks" })
      .locator(`a[href="/t/${id}"]`)
  ).toHaveCount(0);
  await page.goto("/later");
  await expect(
    page.getByRole("main").getByText("Renamed from the menu").first()
  ).toBeVisible();
});

// A message's actions, as the Mac's (message-menu.tsx): Copy, Quote in reply into the box, and Save to a scratchpad in
// Saved, named by its first line; under an answer and under the user's own message.
test("a message's actions: copy, quote in reply, save to a scratchpad", async () => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await start("Keep these words");
  const main = page.getByRole("main");
  const answer = main
    .locator("[data-answer]")
    .filter({ hasText: "Fake reply to: Keep these words" });
  await expect(answer).toBeVisible();
  await answer.hover();
  await answer.getByRole("button", { name: "Copy message" }).click();
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe("Fake reply to: Keep these words");

  const box = page.getByLabel("Message");
  await answer.getByRole("button", { name: "Message actions" }).click();
  await page.getByRole("menuitem", { name: "Quote in reply" }).click();
  await expect(box).toHaveValue("> Fake reply to: Keep these words\n\n");
  await expect(box).toBeFocused();
  await box.fill("");

  const mine = main
    .locator("[data-user]")
    .filter({ hasText: "Keep these words" })
    .first();
  await mine.hover();
  await mine.getByRole("button", { name: "Message actions" }).click();
  await page.getByRole("menuitem", { name: "Save to a scratchpad" }).click();
  await expect(mine.getByRole("status")).toHaveText(
    "Saved to Scratchpads › Saved"
  );
  const { pads } = (await op({ op: "pad", tool: "list", args: {} })) as {
    pads: { title: string; folder: string }[];
  };
  expect(
    pads.some(
      (p) => p.folder === "Saved" && p.title.startsWith("Keep these words")
    )
  ).toBe(true);
});

// A message held behind a running command (ConversationView's DeliveryMark): for how long, behind what; Stop it ends
// the command, the model reads the message and the turn goes on. The mock's alone: the fake agent's CLI says nothing of
// delivery.
test("a message held behind a running command, and Stop it", async () => {
  test.skip(!!process.env.ZERO_URL, "zerod's fake agent reports no delivery");
  await start("Run a long command");
  const main = page.getByRole("main");
  const box = page.getByLabel("Message");
  await box.fill("Look at the logs instead");
  await box.press(
    process.platform === "darwin" ? "Meta+Enter" : "Control+Enter"
  );
  const mine = main.locator("[data-user]", {
    hasText: "Look at the logs instead",
  });
  await expect(mine).toContainText(WAITING_FOR_A_MOMENT);
  await mine.getByRole("button", { name: "Stop it" }).click();
  await expect(mine.getByRole("button", { name: "Stop it" })).toHaveCount(0);
  await expect(mine).not.toContainText("Waiting");
  await expect(
    main.getByText("Fake reply to: Look at the logs instead")
  ).toBeVisible();
});

test("Move to project: its files go with it, asked first", async () => {
  test.skip(
    !!process.env.ZERO_URL,
    "the mock's release-notes task is in a folder of its own"
  );
  await page.goto("/t/s-notes");
  const more = page.getByRole("button", { name: "More" });
  await more.click();
  await page.getByRole("menuitem", { name: "Move to project" }).click();
  await page.getByRole("menuitem", { name: "acme-web" }).click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByRole("heading", { name: "Move to “acme-web”?" })
  ).toBeVisible();
  await expect(dialog).toContainText(ITS_FILE_GOES_FILES);
  await dialog.getByRole("button", { name: "Move" }).click();
  await expect(dialog).toHaveCount(0);
  await more.click();
  await expect(page.getByRole("menuitem", { name: "Archive" })).toBeVisible();
  await expect(
    page.getByRole("menuitem", { name: "Move to project" })
  ).toHaveCount(0);
  await page.keyboard.press("Escape");
});

test("the Tasks menu: sort by name, pause and resume all, what settled tasks left running", async () => {
  test.skip(
    !!process.env.ZERO_URL,
    "the mock's done task has things left running"
  );
  await page.goto("/");
  const menu = page.getByRole("button", {
    name: "Sort, pause or unarchive tasks",
  });
  const item = (name: string) =>
    page.getByRole("menuitem", { name, exact: true });
  const list = page.getByRole("list", { name: "Tasks" });
  interface Row {
    device?: string;
    own?: string;
    session: string;
    state: string;
    task: string;
    workspace?: string;
  }
  const shown = async () =>
    ((await op({ op: "board" })) as Row[]).filter(
      (r) => !r.device && (r.workspace ?? "zero") === "zero"
    );

  // By name: the first row is the first name.
  await menu.click();
  await item("Name").click();
  const [first] = (await shown())
    .map((r) => r.task)
    .sort((a, b) => a.localeCompare(b));
  await expect(list.getByRole("link").first()).toContainText(first);

  // Pause all of them, then resume them.
  await menu.click();
  await item("Pause all tasks").click();
  await expect
    .poll(async () => (await shown()).every((r) => r.own === "paused"))
    .toBe(true);
  await menu.click();
  await expect(item("Pause all tasks")).toHaveCount(0);
  await item("Resume paused tasks").click();
  await expect
    .poll(async () => (await shown()).some((r) => r.own === "paused"))
    .toBe(false);

  // What settled tasks left running: Stop one, then Stop all of the task's.
  await menu.click();
  await item("Left running").click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByRole("heading", { name: "2 left running · 404 MB" })
  ).toBeVisible();
  const readme = dialog.getByRole("region", { name: "Tidy the README" });
  await readme
    .getByRole("listitem")
    .filter({ hasText: "http.server" })
    .getByRole("button", { name: "Stop" })
    .click();
  await expect(
    dialog.getByRole("heading", { name: "1 left running · 380 MB" })
  ).toBeVisible();
  await readme.getByRole("button", { name: "Stop all" }).click();
  await expect(
    dialog.getByRole("heading", { name: "Nothing left running" })
  ).toBeVisible();
  await dialog.getByRole("button", { name: "Done" }).click();
  await menu.click();
  await expect(item("Left running")).toHaveCount(0);

  // Back to by state, as the other checks expect; the archive from the same menu.
  await item("State").click();
  await menu.click();
  await item("Archived tasks").click();
  await expect(page).toHaveURL(ARCHIVED);
});

test("the conversation's rail: a tick per message, a card, a jump to one not loaded", async () => {
  await page.goto("/t/s-long");
  await expect(page.getByText("Tidy the imports, round 36.")).toBeVisible();
  const rail = page.locator("[data-rail]");
  await expect(rail.locator("span.bg-ink")).toHaveCount(36);
  // The first tick: round 1's card, its answer without Markdown; a click there loads its page and goes to it.
  const box = must(await rail.boundingBox(), "The rail's box");
  const first = must(
    await rail.locator("span.bg-ink").first().boundingBox(),
    "The first tick's box"
  );
  await page.mouse.move(box.x + 20, first.y + 1);
  await expect(
    page.getByText(
      "Done for round 1: rename the settings keys. Two files changed, and the tests pass."
    )
  ).toBeVisible();
  await page.mouse.click(box.x + 20, first.y + 1);
  await expect(page.locator("#l0u")).toBeInViewport();
});

test("continue in the terminal: the bar in the composer's place, then back", async () => {
  await page.goto("/t/s-dark");
  await page.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Continue in Terminal" }).click();
  await expect(
    page.getByText(
      "Claude Code is open in Terminal. Exit it there to carry on here."
    )
  ).toBeVisible();
  await expect(page.getByLabel("Message")).toHaveCount(0);
  await page.getByRole("button", { name: "Back to Zero" }).click();
  await expect(page.getByLabel("Message")).toBeVisible();
});

// An agent's proposed MCP server: added from the page on zerod's machine; through the relay, read-only, with why.
test("an MCP server an agent proposes is approved only on this machine", async () => {
  await op({ op: "mockMcpAsk" });
  await page.goto("/inbox");
  const inbox = page.getByRole("region", { name: "Waiting on you" });
  const title = "Add the MCP server Sentry?";
  await openAsk(inbox, title);
  const card = inbox
    .locator("li")
    .filter({ has: page.getByRole("heading", { name: title }) });
  await expect(card).toContainText("npx -y @sentry/mcp-server");
  await expect(card.getByRole("button", { name: "Add it" })).toBeVisible();
  await page.evaluate(() => localStorage.setItem("zero.checks.relayed", "1"));
  await page.reload();
  await openAsk(inbox, title);
  await expect(card).toContainText(
    "Answer this in Zero on the machine itself: an MCP server is added only there."
  );
  await expect(card.getByRole("button", { name: "Add it" })).toHaveCount(0);
  await page.evaluate(() => localStorage.removeItem("zero.checks.relayed"));
  await page.reload();
  await openAsk(inbox, title);
  await card.getByRole("button", { name: "Add it" }).click();
  await expect(inbox.getByRole("heading", { name: title })).toHaveCount(0);
});

// Settings › Browsers: the paired extension and whether it's connected, zerod's extension to download, the dialogs
// switch, a site blocked and unblocked.
test("Settings › Browsers: the extension, dialogs, a site blocked and unblocked", async () => {
  test.skip(
    !!process.env.ZERO_URL,
    "the mock seeds a paired extension and a blocked site"
  );
  await page.goto("/settings/browsers");
  const browsers = page.getByRole("list", { name: "Agents' browsers" });
  await expect(
    browsers.locator("li").filter({ hasText: "Chrome on this Mac" })
  ).toContainText("Connected · Zero 0.4.0");
  // zerod's own extension, a file to load unpacked, with the ID to expect.
  const chrome = page.getByRole("list", { name: "Zero for Chrome" });
  await expect(chrome).toContainText("Version 0.6.3");
  await expect(chrome).toContainText("jodbblimebolpomichflhefciboopife");
  const download = page.waitForEvent("download");
  await chrome.getByRole("button", { name: "Download" }).click();
  expect((await download).suggestedFilename()).toBe("zero-chrome-0.6.3.zip");
  const dialogs = page.getByRole("switch", {
    name: "Replace pages' dialogs in agents' tabs",
  });
  await expect(dialogs).toHaveAttribute("aria-checked", "false");
  await dialogs.click();
  await expect(dialogs).toHaveAttribute("aria-checked", "true");
  // Kept, typed as the user likes: trimmed and lower-cased.
  const sites = page.getByRole("list", { name: "Blocked sites" });
  await page.getByLabel("Add a site").fill(" News.Example ");
  await page.getByLabel("Add a site").press("Enter");
  await expect(
    sites.locator("li").filter({ hasText: NEWS_EXAMPLE })
  ).toHaveCount(1);
  await page.reload();
  await expect(dialogs).toHaveAttribute("aria-checked", "true");
  await expect(
    sites.locator("li").filter({ hasText: NEWS_EXAMPLE })
  ).toHaveCount(1);
  // And back, as the mock had it.
  await sites.getByRole("button", { name: "Unblock news.example" }).click();
  await expect(
    sites.locator("li").filter({ hasText: "news.example" })
  ).toHaveCount(0);
  await dialogs.click();
  await expect(dialogs).toHaveAttribute("aria-checked", "false");
});

// A task's browser (zerod's paired extensions, three in the mock, one asleep): the order made in Settings (each
// row's menu), New task's choice of the connected ones, and on the task page the one it uses, refused while its
// default sleeps, another picked, and an asleep one picked.
test("a task's browser: the order, New task's choice", async () => {
  test.skip(
    !!process.env.ZERO_URL,
    "the mock pairs three extensions, one asleep"
  );
  await page.goto("/settings/browsers");
  const browsers = page.getByRole("list", { name: "Agents' browsers" });
  const first = browsers.locator("li").first();
  await expect(first).toContainText(CHROME_ON_THIS_MAC);
  const menu = async (name: string, item: string) => {
    await browsers.getByRole("button", { name: `More for ${name}` }).click();
    await page.getByRole("menuitem", { name: item }).click();
  };
  await menu("Chrome on M1", "Make default");
  await expect(first).toContainText(CHROME_ON_M1);

  // Moved down a place, the first connected one is the default again.
  await page.goto("/settings/browsers");
  await menu("Chrome on M1", "Move down");
  await expect(first).toContainText(CHROME_ON_THIS_MAC);
  // New task: the default, another picked and started with (start's `browser`).
  await page.goto("/new");
  const chip = page.getByRole("combobox", { name: "Browser" });
  await expect(chip).toHaveText("Chrome on this Mac");
  await chip.click();
  await page.getByRole("option", { name: "Chrome on build box" }).click();
  await page.getByLabel("First message").fill("Open the dashboard");
  await page.getByLabel("First message").press("Enter");
  await expect(page).toHaveURL(SESSION_TASK_PATH);
});

// The task page's browser strip (job 5): while a browser drives the task (the mock's switch: Chrome on this Mac drives
// the lead), Take over, Hand back and Stop, each said to the browser (browserControl), the strip saying where it stands.
// Stop and Hand back show with an ask open too: they are the user's brake.
test("a task's browser strip: take over, hand back, stop", async () => {
  test.skip(!!process.env.ZERO_URL, "the mock's switch drives a task");
  await op({ op: "mockDrive", session: "s-lead", browser: "ext-1" });
  await page.goto("/t/s-lead");
  const strip = page.getByRole("region", { name: "Browser" });
  await expect(strip).toContainText("Chrome on this Mac");
  await strip.getByRole("button", { name: "Take over" }).click();
  await expect(strip).toContainText("You have the tab");
  await page.clock.fastForward("00:04");
  await expect(strip).toContainText("You have the tab");
  await expect(strip.getByRole("button", { name: "Stop" })).toBeVisible();
  await strip.getByRole("button", { name: "Hand back" }).click();
  await expect(strip).toContainText("Chrome on this Mac");
  await strip.getByRole("button", { name: "Stop" }).click();
  await expect(strip.getByRole("heading")).toHaveText("Stopped");
  await strip.getByRole("button", { name: "Hand back" }).click();
  await expect(strip).toContainText("Chrome on this Mac");
  // No browser drives it: no strip.
  await op({ op: "mockDrive", session: "s-lead" });
  await page.clock.fastForward("00:04");
  await expect(strip).toHaveCount(0);
});

test("Settings › Devices: this browser removed", async () => {
  await page.goto("/settings/devices");
  const rows = page.locator('ul[aria-label="Phones and browsers"] li');
  await expect(rows.first()).toContainText("This browser");
  await rows.first().getByRole("button", { name: MORE_FOR }).click();
  await page.getByRole("menuitem", { name: "Remove" }).click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Remove" })
    .click();
  await expect(page.getByLabel("Pairing code")).toBeVisible({
    timeout: 15_000,
  });
});
