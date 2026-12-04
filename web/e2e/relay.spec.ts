// The page through a relay on this machine (relay.sh): zerod's pair link opened here, so every op goes through
// the relay. What the page keeps for zerod's own machine is off, its reason on hover; zerod refuses the same ops
// through the relay (standalone.rs the_pages_relay_gates_have_zerods_refusal_behind_each).
import { readFileSync } from "node:fs";
import { connect } from "node:net";
import {
  type BrowserContext,
  expect,
  type Locator,
  type Page,
  test,
} from "@playwright/test";
import { must } from "../src/lib/must";

const PHONE = /\/phone\//u;
const MORE_FOR = /^More for /u;

test.skip(!process.env.ZERO_PAIR_LINK, "only through a relay (relay.sh)");
// One browser for the file: the pair link works once.
test.describe.configure({ mode: "serial" });
let context: BrowserContext;
let page: Page;
test.beforeAll(async ({ browser }) => {
  context = await browser.newContext();
  page = await context.newPage();
});
test.afterAll(() => context?.close());

// relay.sh's pair link, the one this browser pairs by first.
const pairLink = () => must(process.env.ZERO_PAIR_LINK, "ZERO_PAIR_LINK");
const link = () => `/#${pairLink().split("?")[1]}`;

// The relay pairing this browser keeps (remote-link.ts): its public key, and the code while it pairs.
const kept = (tab: Page) =>
  tab.evaluate(
    () =>
      new Promise<{ publicKey: string; code: string | null } | null>(
        (resolve) => {
          const open = indexedDB.open("zero", 1);
          open.onsuccess = () => {
            const got = open.result
              .transaction("keys")
              .objectStore("keys")
              .get("relay");
            got.onsuccess = () =>
              resolve(
                got.result
                  ? {
                      publicKey: got.result.publicKey,
                      code: got.result.code ?? null,
                    }
                  : null
              );
          };
        }
      )
  );

// Paired, and answered: the page's own ops come back through the relay.
async function answered(tab: Page) {
  await tab.goto("/settings/devices");
  await expect(tab.locator("[aria-busy=true]")).toHaveCount(0, {
    timeout: 20_000,
  });
  await expect(tab.getByRole("button", { name: "Add device" })).toBeVisible();
  await expect(tab.getByText("didn't take that pair link")).toHaveCount(0);
}

// One request on zerod's own socket, its one-line answer.
const talk = (request: unknown) =>
  new Promise<string>((resolve, reject) => {
    const socket = connect(must(process.env.ZERO_SOCKET, "ZERO_SOCKET"));
    let got = "";
    socket.on("data", (chunk) => {
      got += chunk;
      if (got.endsWith("\n")) {
        resolve(got);
        socket.end();
      }
    });
    socket.on("error", reject);
    socket.write(`${JSON.stringify(request)}\n`);
  });

// Paired by a pair link, a browser stays paired whatever ends its link: the relay dropping it (zerod restarting),
// a reload, a second tab, and the used link opened again. It comes back by its key, never the used code.
test("paired by a link, the page comes back paired, with no code", async () => {
  await page.goto(link());
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible();
  await expect.poll(() => kept(page).then((k) => k?.code)).toBeNull();
  const key = must(await kept(page), "The kept pairing").publicKey;

  // The link that paired dropped under the page, before any reload: zerod stops (the relay closes this browser's link: "The Mac went away") and is
  // started again, as its LaunchAgent does.
  const {
    result: { pid },
  } = JSON.parse(await talk({ id: 1, op: "hello" })) as {
    result: { pid: number };
  };
  process.kill(pid, "SIGTERM");
  await expect(page.getByText("Reconnecting…")).toBeVisible();
  const now = () =>
    talk({ id: 2, op: "hello" }).then(
      (said) => (JSON.parse(said) as { result: { pid: number } }).result.pid,
      () => pid
    );
  await expect.poll(now, { timeout: 30_000 }).not.toBe(pid);
  // Back by itself, the tab untouched (no reload): connected again, the same key.
  await expect(page.getByText("Reconnecting…")).toHaveCount(0, {
    timeout: 30_000,
  });
  await expect(
    page.getByRole("heading", { name: "Pair this browser with Zero" })
  ).toHaveCount(0);
  expect(await kept(page)).toEqual({ publicKey: key, code: null });
  await answered(page);
  expect(await kept(page)).toEqual({ publicKey: key, code: null });

  await page.reload();
  await answered(page);
  const second = await context.newPage();
  await answered(second);
  await second.close();

  // The used link opened again: the pairing kept, not a new key with a used code.
  await page.goto(link());
  await expect(page.getByRole("navigation", { name: "Tasks" })).toBeVisible();
  await answered(page);
  expect(await kept(page)).toEqual({ publicKey: key, code: null });

  // A link this zerod refuses (another key, a code it never made): the pairing that worked comes back.
  const other = new URLSearchParams(pairLink().split("?")[1]);
  other.set(
    "key",
    btoa(String.fromCharCode(...Array.from({ length: 32 }, (_, n) => n + 1)))
  );
  other.set("code", "000000");
  await page.goto(`/#${other}`);
  await expect.poll(() => kept(page)).toEqual({ publicKey: key, code: null });
  await answered(page);

  // A new link from the same zerod (it printed one as it started again): taken, a new key paired by it.
  const fresh = links()[links().length - 1];
  expect(fresh).not.toBe(process.env.ZERO_PAIR_LINK);
  await page.goto(`/#${fresh.split("?")[1]}`);
  await expect.poll(() => kept(page).then((k) => k?.code)).toBeNull();
  expect(must(await kept(page), "The new pairing").publicKey).not.toBe(key);
  await answered(page);
});

const off = async (control: Locator, why: string) => {
  await expect(control).toHaveAttribute("title", why);
  expect(
    (await control.getAttribute("aria-disabled")) === "true" ||
      (await control.isDisabled())
  ).toBe(true);
};

// The pair links zerod printed, one as it started each time.
const links = () =>
  readFileSync(must(process.env.ZERO_LOG, "ZERO_LOG"), "utf8").match(
    /zero:\/\/pair\?\S+/gu
  ) ?? [];

// zerod stopped and started again: the link it prints then.
async function nextLink() {
  const seen = links().length;
  const {
    result: { pid },
  } = JSON.parse(await talk({ id: 1, op: "hello" })) as {
    result: { pid: number };
  };
  process.kill(pid, "SIGTERM");
  await expect
    .poll(() => links().length, { timeout: 30_000 })
    .toBeGreaterThan(seen);
  return links()[links().length - 1];
}

// The link ends after zerod took the code but before its answer reached the page: the page tries once more by its key
// alone, and is paired. (The link in the tab, not a SharedWorker, so the check can cut its socket.)
test("a link cut after zerod took the code pairs by the key", async ({
  browser,
}) => {
  const fresh = await nextLink();
  const other = await browser.newContext();
  await other.addInitScript(() =>
    Object.defineProperty(window, "SharedWorker", { value: undefined })
  );
  const tab = await other.newPage();
  let cut = false;
  await tab.routeWebSocket(PHONE, (ws) => {
    const server = ws.connectToServer();
    let frames = 0;
    ws.onMessage((message) => server.send(message));
    ws.onClose(() => server.close());
    server.onClose(() => ws.close());
    // zerod's handshake frame, the relay's empty one, then its first line: by then it has taken the code.
    server.onMessage((message) => {
      frames += 1;
      const line =
        frames > 1 &&
        (typeof message === "string" ? message.length : message.byteLength) > 0;
      if (!cut && line) {
        cut = true;
        return ws.close();
      }
      ws.send(message);
    });
  });
  await tab.goto(`/#${fresh.split("?")[1]}`);
  await expect.poll(() => cut).toBe(true);
  await expect
    .poll(() => kept(tab).then((k) => (k ? k.code : "forgotten")), {
      timeout: 20_000,
    })
    .toBeNull();
  await answered(tab);
  await other.close();

  // A used code in a browser that never paired: still refused, after the one more try.
  const stranger = await browser.newContext();
  const strangerPage = await stranger.newPage();
  await strangerPage.goto(link());
  await expect(
    strangerPage.getByRole("heading", { name: "Pair this browser with Zero" })
  ).toBeVisible({ timeout: 20_000 });
  expect(await kept(strangerPage)).toBeNull();
  await stranger.close();
});

test("through the relay, what is done on zerod's machine is off, and says why", async () => {
  await answered(page);
  // Add device opens, and says where a device and the extension are added: no link is made through the relay.
  await page.getByRole("button", { name: "Add device" }).click();
  await expect(page.getByRole("alert")).toContainText(
    "Through the relay, this page adds no device"
  );
  await expect(
    page.getByRole("region", { name: "Add a browser extension" })
  ).toContainText("zero.localhost");
  await page.getByRole("button", { name: "Done" }).click();
  // Another browser (paired earlier in this run): neither removed nor renamed from here.
  const rows = page.locator('ul[aria-label="In this network"] li');
  await expect(rows).not.toHaveCount(1);
  await rows.nth(1).getByRole("button", { name: MORE_FOR }).click();
  await off(
    page.getByRole("menuitem", { name: "Remove" }),
    "Remove other devices in Zero on the machine itself: through the relay, only this browser"
  );
  await off(
    page.getByRole("menuitem", { name: "Rename" }),
    "Rename other devices in Zero on the machine itself: through the relay, only this browser"
  );
  await page.keyboard.press("Escape");

  await page.goto("/settings/mcp");
  await off(
    page.getByRole("button", { name: "Add server" }),
    "Add or edit a server in Zero on the machine itself: its values aren't typed through the relay"
  );

  await page.goto("/settings/accounts");
  await page.getByRole("button", { name: "Add account" }).first().click();
  await off(
    page.getByRole("menuitem", { name: "Sign in with Claude" }),
    "Sign in with Claude in Zero on the machine itself, or use a long-lived token"
  );
  await off(
    page.getByRole("menuitem", { name: "Anthropic API key" }),
    "Type a key in Zero on the machine itself: a key isn't sent through the relay"
  );
  await expect(
    page.getByRole("menuitem", { name: "Use a long-lived token…" })
  ).not.toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");

  await page.goto("/settings/slack");
  await off(
    page.getByRole("button", { name: "Connect" }),
    "Paste a token in Zero on the machine itself: a token isn't sent through the relay"
  );
});

// Scratchpads through the relay: nothing is off. A pad zerod's agent made opens, and a write by revision lands.
test("through the relay, a pad opens and is written", async () => {
  const pad = async (id: number, tool: string, args: Record<string, unknown>) =>
    (
      JSON.parse(await talk({ id, op: "pad", tool, args })) as {
        result: { id: string; content: string };
      }
    ).result;
  const title = `Relay ${Date.now().toString(36)}`;
  const made = await pad(3, "create", {
    title,
    content: `# ${title}\n\nRead through the relay.\n`,
  });
  await page.goto(`/pads/${made.id}`);
  const article = page.getByRole("main").locator("article");
  await expect(article.getByText("Read through the relay.")).toBeVisible({
    timeout: 20_000,
  });
  await article.getByRole("button", { name: "Edit" }).click();
  const area = article.getByLabel("Markdown");
  await area.fill(`${await area.inputValue()}Written through it.\n`);
  await expect
    .poll(async () => (await pad(4, "read", { pad: made.id })).content)
    .toBe(`# ${title}\n\nRead through the relay.\nWritten through it.\n`);
  await pad(5, "delete", { pad: made.id });
});
