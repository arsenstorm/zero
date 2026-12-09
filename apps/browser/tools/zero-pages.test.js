// Zero's browser tools never open, read or act on Zero's own consoles (DIRECTION.md: the user's own ops stay theirs).
// The extension's own tools.js (Chrome, Firefox and Zero Browser all run it), against a stand-in for chrome.*: a tab of
// the task's on a console is refused before anything reaches the page, however it got there.
// Run: bun test apps/browser/tools

import { beforeEach, expect, test } from "bun:test";

const CONSOLE = "http://127.0.0.1:47300/t/abc";
const task = {
  session: "s1",
  name: "Zero",
  zero: ["console.withzero.dev", "127.0.0.1:47300", "localhost:47300"],
  blocked: [],
};
const tab = { id: 7, title: "Page", status: "complete", url: "" };
let touched = []; // what reached the page or the tab: the debugger, scripts, navigation
let redirect = null; // where navigating the tab lands, when the site sends it on
let kept = {}; // the extension's own floor, in its storage (floor.js)
let order = []; // the page's indicator answering, and the mouse events sent to the tab, in turn
let session = {}; // the extension's session storage: Stop and Take over (control.js)
let lookOnly = false; // zerod's last word on Look only, kept in local storage (look.js)
let groupTab = null; // a tab in task s1's own group, when a test gives it one

const fake = (path, own) =>
  new Proxy(function () {}, {
    get: (_, key) =>
      key === "then"
        ? undefined
        : (own[`${path}.${String(key)}`] ??
          fake(`${path}.${String(key)}`, own)),
    apply: () => {
      if (
        /^chrome\.(debugger|scripting|tabs\.update|tabs\.goBack|tabs\.captureVisibleTab)/.test(
          path
        )
      )
        touched.push(path);
      return Promise.resolve(undefined);
    },
  });

globalThis.chrome = fake("chrome", {
  "chrome.storage.local.get": async () => ({
    shared: { 7: "s1" },
    floor: kept,
    lookOnly,
    ...(groupTab ? { groups: { s1: [5] }, titles: { s1: "Zero" } } : {}),
  }),
  "chrome.tabGroups.get": async (id) =>
    groupTab && id === 5
      ? { id: 5, title: "Zero", windowId: 1 }
      : Promise.reject(new Error("no group")),
  "chrome.runtime.getURL": (path) =>
    `chrome-extension://zero-extension-id/${path}`,
  "chrome.tabs.get": async (id) =>
    id === tab.id
      ? { ...tab }
      : groupTab && id === groupTab.id
        ? { ...groupTab }
        : Promise.reject(new Error("no tab")),
  "chrome.tabs.query": async ({ groupId } = {}) =>
    groupTab && groupId === 5 ? [{ ...groupTab }] : [],
  "chrome.storage.session.get": async (key) => ({ [key]: session[key] }),
  "chrome.storage.session.set": async (values) =>
    Object.assign(session, structuredClone(values)),
  "chrome.tabs.sendMessage": (_, message) =>
    new Promise((answered) =>
      setTimeout(() => answered(order.push(`indicator ${message.type}`)), 5)
    ),
  "chrome.debugger.sendCommand": async (_, method, params) => {
    touched.push("chrome.debugger.sendCommand");
    if (method === "Input.dispatchMouseEvent") order.push(params.type);
    if (method === "Page.getLayoutMetrics")
      return {
        cssVisualViewport: {
          clientWidth: 390,
          clientHeight: 844,
          pageX: 0,
          pageY: 0,
        },
      };
  },
  "chrome.tabs.update": async (id, { url }) => {
    touched.push(`chrome.tabs.update ${url}`);
    tab.url = url === "about:blank" ? url : (redirect ?? url);
  },
});
const { run } = await import("../../chrome/tools.js");
const { guarded, OFF } = await import("../../chrome/floor.js");
// As the worker runs a call: the floor first, then the tool.
const call = async (tool, args, task) => run(tool, args, await guarded(task));

const refused = (promise) =>
  promise.then(
    () => "",
    (error) => error.message
  );

beforeEach(() => {
  session = {};
  touched = [];
  redirect = null;
  kept = {};
  lookOnly = false;
  groupTab = null;
  tab.url = CONSOLE;
});

const onTheTab = [
  ["browser_read", { tabId: 7 }],
  ["browser_text", { tabId: 7 }],
  ["browser_find", { tabId: 7, query: "Approve" }],
  ["browser_computer", { tabId: 7, action: "screenshot" }],
  [
    "browser_computer",
    { tabId: 7, action: "left_click", coordinate: [10, 10] },
  ],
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
    expect(await refused(run(tool, args, task)), tool).toContain(
      "127.0.0.1:47300 is a Zero console"
    );
  }
  expect(touched).toEqual([]);
});

test("localhost's form and the hosted consoles are refused too", async () => {
  for (const url of [
    "http://localhost:47300/",
    "https://console.withzero.dev/",
  ]) {
    tab.url = url;
    expect(
      await refused(run("browser_read", { tabId: 7 }, task)),
      url
    ).toContain("is a Zero console");
  }
  expect(touched).toEqual([]);
});

test("a tab that went to a console after it was opened is refused from then on", async () => {
  tab.url = "https://example.com/";
  expect(
    await refused(run("browser_js", { tabId: 7, text: "1" }, task))
  ).not.toContain("Zero console");
  tab.url = "http://localhost:47300/"; // the page sent itself there
  touched = [];
  expect(
    await refused(run("browser_js", { tabId: 7, text: "1" }, task))
  ).toContain("localhost:47300 is a Zero console");
  expect(touched).toEqual([]);
});

test("navigating to a console is refused before the tab moves; landing on one leaves it blank", async () => {
  tab.url = "https://example.com/";
  for (const url of [
    "http://127.0.0.1:47300/",
    "localhost:47300",
    "https://console.withzero.dev",
  ]) {
    const said = await refused(
      run("browser_navigate", { tabId: 7, url }, task)
    );
    expect(said, url).toContain("is a Zero console");
  }
  expect(touched.filter((t) => t.startsWith("chrome.tabs.update"))).toEqual([]);
  redirect = CONSOLE;
  expect(
    await refused(
      run("browser_navigate", { tabId: 7, url: "https://example.com/go" }, task)
    )
  ).toContain("It went to 127.0.0.1:47300, a Zero console");
  expect(tab.url).toBe("about:blank");
});

test("a batch stops at a step on a console", async () => {
  const result = await run(
    "browser_batch",
    { actions: [{ name: "browser_read", input: { tabId: 7 } }] },
    task
  );
  expect(result.isError).toBe(true);
  expect(result.content[0].text).toContain("is a Zero console");
});

test("the control: another port of 127.0.0.1 gets past the check", async () => {
  tab.url = "http://127.0.0.1:3000/";
  for (const [tool, args] of onTheTab) {
    expect(await refused(run(tool, args, task)), tool).not.toContain(
      "Zero console"
    );
  }
  expect(touched.length).toBeGreaterThan(0);
});

// The extension's own floor (build-dev/web/remote-browser.md, item 4): what zerod sends can only add to it.
const bare = { session: "s1", name: "Zero", zero: [], blocked: [] };

test("agents turned off in this Chrome: every call is refused with words, and nothing reaches a tab", async () => {
  tab.url = "https://example.com/";
  kept = { agents: false };
  for (const [tool, args] of [
    ["browser_read", { tabId: 7 }],
    ["browser_tabs", {}],
    ["browser_navigate", { tabId: 7, url: "https://example.com/b" }],
  ]) {
    expect(await refused(call(tool, args, task)), tool).toBe(OFF);
  }
  expect(touched).toEqual([]);
});

test("on until a time: on before it, off after it", async () => {
  tab.url = "https://example.com/";
  kept = { agents: Date.now() + 60_000 };
  expect(
    await refused(call("browser_js", { tabId: 7, text: "1" }, task))
  ).not.toBe(OFF);
  kept = { agents: Date.now() - 1 };
  expect(await refused(call("browser_js", { tabId: 7, text: "1" }, task))).toBe(
    OFF
  );
});

test("the extension's own blocked sites hold whatever zerod sends, and add to zerod's", async () => {
  kept = { blocked: ["bank.example"] };
  tab.url = "https://www.bank.example/accounts";
  expect(await refused(call("browser_read", { tabId: 7 }, bare))).toContain(
    "blocked"
  );
  expect(
    await refused(
      call("browser_navigate", { tabId: 7, url: "https://bank.example/" }, bare)
    )
  ).toContain("blocked");
  tab.url = "https://shop.example/";
  expect(
    await refused(
      call("browser_read", { tabId: 7 }, { ...bare, blocked: ["shop.example"] })
    )
  ).toContain("blocked");
  expect(touched).toEqual([]);
});

test("the hosted console and the extension's own pages are refused though zerod names no console", async () => {
  for (const url of [
    "https://console.withzero.dev/t/abc",
    "chrome-extension://zero-extension-id/popup.html",
  ]) {
    tab.url = url;
    expect(
      await refused(call("browser_read", { tabId: 7 }, bare)),
      url
    ).toContain("is a Zero console");
  }
  expect(touched).toEqual([]);
});

test("the control: with the floor on and empty, a plain site gets past it", async () => {
  tab.url = "https://example.com/";
  const said = await refused(call("browser_js", { tabId: 7, text: "1" }, bare));
  expect(said).not.toBe(OFF);
  expect(said).not.toContain("blocked");
  expect(said).not.toContain("Zero console");
});

// The indicator's pill sits over the page's bottom (a phone-width composer): an agent's click there must reach the page,
// so the indicator hears of the click, and stands aside, before the click is sent.
test("an agent's click waits for the indicator to stand aside", async () => {
  tab.url = "https://example.com/";
  order = [];
  await refused(
    call(
      "browser_computer",
      { tabId: 7, action: "left_click", coordinate: [195, 820] },
      bare
    )
  );
  const said = order.indexOf("indicator zero-click");
  expect(said, order.join(", ")).toBeGreaterThanOrEqual(0);
  expect(said).toBeLessThan(order.indexOf("mousePressed"));
});

// Job 5: Stop and Take over hold in this browser, whatever Zero says, and nothing reaches the page meanwhile.
const { setStopped, setHeld, STOPPED } = await import(
  "../../chrome/control.js"
);

test("a task the user stopped here is refused every tool, and nothing reaches a tab", async () => {
  tab.url = "https://example.com/";
  await setStopped("s1", true);
  for (const [tool, args] of [
    ...onTheTab,
    ["browser_tabs", {}],
    ["browser_navigate", { tabId: 7, url: "https://example.com/b" }],
  ])
    expect(await refused(call(tool, args, task)), tool).toBe(STOPPED);
  expect(touched).toEqual([]);
  await setStopped("s1", false);
  expect(
    await refused(call("browser_js", { tabId: 7, text: "1" }, task))
  ).not.toBe(STOPPED);
});

test("a tab the user took over is refused to its task until they hand it back", async () => {
  tab.url = "https://example.com/";
  await setHeld(7, { session: "s1", at: Date.now() });
  for (const [tool, args] of [
    ...onTheTab,
    ["browser_navigate", { tabId: 7, url: "https://example.com/b" }],
    ["browser_tab_close", { tabId: 7 }],
  ])
    expect(await refused(call(tool, args, task)), tool).toContain(
      "The user took over tab 7"
    );
  expect(touched).toEqual([]);
  await setHeld(7, null);
  expect(
    await refused(call("browser_js", { tabId: 7, text: "1" }, task))
  ).not.toContain("took over");
});

test("a task's open tabs are counted for zerod's strip: a tab given it counts, Zero's own group doesn't", async () => {
  const { openCounts } = await import("../../chrome/tabs.js");
  expect(await openCounts()).toEqual({ s1: 1 });
});

// Look only (Zero's Settings › Browsers): the extension's own check, under zerod's (browser.rs refuses these first).
const looking = {
  session: "s1",
  group: "s1",
  name: "Zero",
  zero: [],
  blocked: [],
};

test("Look only: what acts is refused before it reaches a tab; what looks goes through", async () => {
  tab.url = "https://example.com/";
  const task = { ...looking, lookOnly: true };
  for (const [tool, args] of [
    ["browser_navigate", { tabId: 7, url: "https://example.com/b" }],
    ["navigate", { tabId: 7, url: "back" }],
    [
      "browser_computer",
      { tabId: 7, action: "left_click", coordinate: [1, 1] },
    ],
    ["browser_computer", { tabId: 7, action: "type", text: "x" }],
    ["browser_form", { tabId: 7, ref: "ref_1", value: "x" }],
    ["browser_js", { tabId: 7, text: "1" }],
    ["browser_dialog", { tabId: 7, accept: true }],
    ["browser_tab_new", {}],
    ["browser_tabs", { createIfEmpty: true }],
    [
      "browser_batch",
      {
        actions: [
          { name: "browser_read", input: { tabId: 7 } },
          {
            name: "navigate",
            input: { tabId: 7, url: "https://example.com/c" },
          },
        ],
      },
    ],
  ])
    expect(await refused(run(tool, args, task)), tool).toContain("Look only");
  expect(touched).toEqual([]);
  for (const [tool, args] of [
    ["browser_read", { tabId: 7 }],
    ["browser_computer", { tabId: 7, action: "screenshot" }],
  ])
    expect(await refused(run(tool, args, task)), tool).not.toContain(
      "Look only"
    );
});

test("Look only as zerod said it last holds though the call doesn't say it", async () => {
  tab.url = "https://example.com/";
  lookOnly = true;
  expect(
    await refused(
      call(
        "browser_navigate",
        { tabId: 7, url: "https://example.com/b" },
        looking
      )
    )
  ).toContain("Look only");
  expect(touched).toEqual([]);
});

test("the user's grant for a task stands over the kept switch, for that call alone", async () => {
  tab.url = "https://example.com/";
  lookOnly = true;
  const args = { tabId: 7, url: "https://example.com/b" };
  expect(
    await refused(call("browser_navigate", args, { ...looking, granted: true }))
  ).not.toContain("Look only");
  expect(await refused(call("browser_navigate", args, looking))).toContain(
    "Look only"
  );
  expect(
    await refused(
      call(
        "browser_js",
        { tabId: 7, text: "document.cookie" },
        { ...looking, granted: true }
      )
    )
  ).toContain("Look only");
  for (const url of [
    "javascript:alert(1)",
    "data:text/html,x",
    "file:///etc/hosts",
  ])
    expect(
      await refused(
        call(
          "browser_navigate",
          { tabId: 7, url },
          { ...looking, granted: true }
        )
      ),
      url
    ).toContain("Look only");
});

test("Look only: a task has only the tabs the user gave it, none of its own group", async () => {
  tab.url = "https://example.com/";
  groupTab = {
    id: 8,
    title: "Mine",
    status: "complete",
    url: "https://example.com/",
    groupId: 5,
  };
  const listed = async (task) =>
    (await run("browser_tabs", {}, task)).content[0].text;
  expect(await listed(looking)).toContain("8");
  const only = await listed({ ...looking, lookOnly: true });
  expect(only).toContain("7");
  expect(only).not.toContain("Tab 8");
  expect(
    await refused(
      run("browser_read", { tabId: 8 }, { ...looking, lookOnly: true })
    )
  ).toContain("isn't this task's");
});

test("the control: without Look only the same calls aren't refused for it", async () => {
  tab.url = "https://example.com/";
  expect(
    await refused(
      run(
        "browser_navigate",
        { tabId: 7, url: "https://example.com/b" },
        looking
      )
    )
  ).not.toContain("Look only");
});

test("Look only turned on while a batch runs: it stops at its next step", async () => {
  tab.url = "https://example.com/";
  setTimeout(() => (lookOnly = true), 50);
  const result = await run(
    "browser_batch",
    {
      actions: [
        {
          name: "browser_computer",
          input: { tabId: 7, action: "wait", duration: 0.2 },
        },
        { name: "navigate", input: { tabId: 7, url: "https://example.com/b" } },
      ],
    },
    looking
  );
  expect(result.isError).toBe(true);
  expect(result.content.at(-1).text).toContain("Look only");
  expect(touched.filter((t) => t.startsWith("chrome.tabs.update"))).toEqual([]);
});

test("Look only turned on while a batch runs: a later step reads none of the task's own tabs", async () => {
  tab.url = "https://example.com/";
  groupTab = {
    id: 8,
    title: "Mine",
    status: "complete",
    url: "https://example.com/",
    groupId: 5,
  };
  setTimeout(() => (lookOnly = true), 50);
  const result = await run(
    "browser_batch",
    {
      actions: [
        {
          name: "browser_computer",
          input: { tabId: 7, action: "wait", duration: 0.2 },
        },
        { name: "browser_text", input: { tabId: 8 } },
      ],
    },
    looking
  );
  expect(result.isError).toBe(true);
  expect(result.content.at(-1).text).toContain("isn't this task's");
});
