import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { keys } from "./keys";
import { must } from "./must";
import {
  href,
  matches,
  rank,
  rowHref,
  search,
  settingsIndex,
  shortcutGroups,
} from "./settings-index";

const entry = (id: string) =>
  must(
    settingsIndex.find((e) => e.id === id),
    `The settings entry ${id}`
  );

test("a word typed finds a title first, then a section, page or keyword, then a line", () => {
  expect(rank(entry("terminalApp"), "term")).toBe(0);
  expect(rank(entry("terminalApp"), "iterm")).toBe(1);
  expect(rank(entry("terminalApp"), "output")).toBe(2);
  expect(rank(entry("terminalApp"), "nothing")).toBeNull();
  expect(rank(entry("theme"), "dark")).toBe(1);
});

test("results come by page, the best page first", () => {
  const found = search("notif");
  expect(found[0].page).toBe("/settings/notifications");
  expect(found[0].entries[0].title).toBe("When a task needs you");
  expect(search("bold").map((p) => p.page)).toEqual(["/settings/shortcuts"]);
  expect(search("")).toEqual([]);
});

test("an entry lands on its row's anchor", () => {
  expect(href(entry("terminalApp"))).toBe("/settings/general#terminal-app");
  expect(href(entry("accounts"))).toBe("/settings/agents#accounts");
  expect(href(entry("githubConnection"))).toBe(
    "/settings/apps#github-connection"
  );
});

// The index can't name a row the pages don't show: each title is either taken from it (setting="id", setting("id"),
// a list keyed by id) or written in a page's code.
test("every entry's row is on a page", () => {
  const dir = join(import.meta.dir, "..");
  const code = ["components", "routes"]
    .flatMap((d) =>
      readdirSync(join(dir, d))
        .filter((f) => f.endsWith(".tsx"))
        .map((f) => readFileSync(join(dir, d, f), "utf8"))
    )
    .join("\n");
  const missing = settingsIndex
    .filter((e) => e.page !== "/settings/shortcuts")
    .filter(
      (e) =>
        ![
          `setting="${e.id}"`,
          `setting("${e.id}")`,
          // A list of rows keyed by id (notification-settings.tsx's kinds).
          `["${e.id}",`,
          `"${e.title}"`,
        ].some((said) => code.includes(said))
    );
  expect(missing.map((e) => e.id)).toEqual([]);
});

test("Shortcuts lists every key in the table", () => {
  const listed = new Set(shortcutGroups.flatMap(([, list]) => list));
  // closePane's pane (FilesPanel) is unmounted until the diff comes back: list it again then.
  const unlisted = ["closePane"];
  expect(
    Object.entries(keys)
      .filter(([name, s]) => !(listed.has(s) || unlisted.includes(name)))
      .map(([name]) => name)
  ).toEqual([]);
});

test("a link by a setting's id opens its page at its row; an unknown id opens none", () => {
  expect(rowHref("agentBrowsers")).toBe("/settings/browsers#chrome-for-agents");
  expect(rowHref("terminalApp")).toBe("/settings/general#terminal-app");
  expect(rowHref("accounts")).toBe("/settings/agents#accounts");
  // An id that split keeps landing: links already sent name it.
  expect(rowHref("notifications")).toBe(
    "/settings/notifications#when-a-task-needs-you"
  );
  expect(rowHref("key-everywhere-go-to-a-task-or-page")).toBe(
    "/settings/shortcuts#go-to-a-task-or-page"
  );
  expect(rowHref("noSuchSetting")).toBeNull();
});

test("a word typed keeps what it starts a word of", () => {
  expect(matches("chro", ["Agents' Chromes"])).toBe(true);
  expect(matches("chrome m4", ["Chrome M4", "Agents' Chromes"])).toBe(true);
  expect(matches("firefox", ["Agents' Chromes", "chrome"])).toBe(false);
  expect(matches("  ", ["anything"])).toBe(false);
});
