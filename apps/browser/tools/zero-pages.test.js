// Zero's browser tools never open, read or act on Zero's own consoles (DIRECTION.md: the user's own ops stay theirs).
// The extension's own tools.js (Chrome, Firefox and Zero Browser all run it), against a stand-in for chrome.*: a tab of
// the task's on a console is refused before anything reaches the page, however it got there.
// Run: bun test apps/browser/tools

import { beforeEach, expect, test } from "bun:test";

const CONSOLE = "http://127.0.0.1:47300/t/abc";
const task = { session: "s1", name: "Zero", zero: ["console.withzero.dev", "127.0.0.1:47300", "localhost:47300"], blocked: [] };
const tab = { id: 7, title: "Page", status: "complete", url: "" };
let touched = []; // what reached the page or the tab: the debugger, scripts, navigation
let redirect = null; // where navigating the tab lands, when the site sends it on

const fake = (path, own) =>
  new Proxy(function () {}, {
    get: (_, key) => (key === "then" ? undefined : (own[`${path}.${String(key)}`] ?? fake(`${path}.${String(key)}`, own))),
    apply: () => {
      if (/^chrome\.(debugger|scripting|tabs\.update|tabs\.goBack|tabs\.captureVisibleTab)/.test(path)) touched.push(path);
      return Promise.resolve(undefined);
    },
  });

globalThis.chrome = fake("chrome", {
  "chrome.storage.local.get": async () => ({ shared: { 7: "s1" } }),
  "chrome.tabs.get": async (id) => (id === tab.id ? { ...tab } : Promise.reject(new Error("no tab"))),
  "chrome.tabs.query": async () => [],
  "chrome.tabs.update": async (id, { url }) => {
    touched.push(`chrome.tabs.update ${url}`);
    tab.url = url === "about:blank" ? url : (redirect ?? url);
  },
});
const { run } = await import("../../chrome/tools.js");

const refused = (promise) =>
  promise.then(
    () => "",
    (error) => error.message,
  );

beforeEach(() => {
  touched = [];
  redirect = null;
  tab.url = CONSOLE;
});

const onTheTab = [
  ["browser_read", { tabId: 7 }],
  ["browser_text", { tabId: 7 }],
  ["browser_find", { tabId: 7, query: "Approve" }],
  ["browser_computer", { tabId: 7, action: "screenshot" }],
  ["browser_computer", { tabId: 7, action: "left_click", coordinate: [10, 10] }],
  ["browser_computer", { tabId: 7, action: "type", text: "yes" }],
  ["browser_computer", { tabId: 7, action: "key", text: "Enter" }],
  ["browser_form", { tabId: 7, ref: "ref_1", value: "x" }],
  ["browser_js", { tabId: 7, text: "localStorage" }],
  ["browser_console", { tabId: 7 }],
  ["browser_network", { tabId: 7 }],
  ["browser_dialog", { tabId: 7, accept: true }],
];

test("a tab on a Zero console is refused to every tool that reads or acts on it", async () => {
  for (const [tool, args] of onTheTab) {
    expect(await refused(run(tool, args, task)), tool).toContain("127.0.0.1:47300 is a Zero console");
  }
  expect(touched).toEqual([]);
});

test("localhost's form and the hosted consoles are refused too", async () => {
  for (const url of ["http://localhost:47300/", "https://console.withzero.dev/", "https://local.console.withzero.dev/x"]) {
    tab.url = url;
    expect(await refused(run("browser_read", { tabId: 7 }, task)), url).toContain("is a Zero console");
  }
  expect(touched).toEqual([]);
});

test("a tab that went to a console after it was opened is refused from then on", async () => {
  tab.url = "https://example.com/";
  expect(await refused(run("browser_js", { tabId: 7, text: "1" }, task))).not.toContain("Zero console");
  tab.url = "http://localhost:47300/"; // the page sent itself there
  touched = [];
  expect(await refused(run("browser_js", { tabId: 7, text: "1" }, task))).toContain("localhost:47300 is a Zero console");
  expect(touched).toEqual([]);
});

test("navigating to a console is refused before the tab moves; landing on one leaves it blank", async () => {
  tab.url = "https://example.com/";
  for (const url of ["http://127.0.0.1:47300/", "localhost:47300", "https://console.withzero.dev"]) {
    const said = await refused(run("browser_navigate", { tabId: 7, url }, task));
    expect(said, url).toContain("is a Zero console");
  }
  expect(touched.filter((t) => t.startsWith("chrome.tabs.update"))).toEqual([]);
  redirect = CONSOLE;
  expect(await refused(run("browser_navigate", { tabId: 7, url: "https://example.com/go" }, task))).toContain(
    "It went to 127.0.0.1:47300, a Zero console",
  );
  expect(tab.url).toBe("about:blank");
});

test("a batch stops at a step on a console", async () => {
  const result = await run("browser_batch", { actions: [{ name: "browser_read", input: { tabId: 7 } }] }, task);
  expect(result.isError).toBe(true);
  expect(result.content[0].text).toContain("is a Zero console");
});

test("the control: another port of 127.0.0.1 gets past the check", async () => {
  tab.url = "http://127.0.0.1:3000/";
  for (const [tool, args] of onTheTab) {
    expect(await refused(run(tool, args, task)), tool).not.toContain("Zero console");
  }
  expect(touched.length).toBeGreaterThan(0);
});
